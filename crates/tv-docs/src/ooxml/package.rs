//! The container of an Office file: a zip of parts linked by relationships.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::limits::Deadline;
use crate::xml::{self, Attr, Element, Node, Ns};
use crate::{Damage, DocError, Excess, Limits, Removed};

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CONTENT_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const PLACEHOLDER: &str = "media/placeholder.png";

/// Parts that are rewritten, by the last word of their relationship type.
/// Everything else is left out of a masked copy.
const REWRITTEN: [&str; 39] = [
    "authors",
    "chart",
    "chartColorStyle",
    "chartStyle",
    "chartUserShapes",
    "chartsheet",
    "commentAuthors",
    "comments",
    "commentsExtended",
    "diagramColors",
    "diagramData",
    "diagramLayout",
    "diagramQuickStyle",
    "drawing",
    "endnotes",
    "fontTable",
    "footer",
    "footnotes",
    "handoutMaster",
    "header",
    "notesMaster",
    "notesSlide",
    "numbering",
    "officeDocument",
    "person",
    "presProps",
    "settings",
    "sharedStrings",
    "slide",
    "slideLayout",
    "slideMaster",
    "styles",
    "table",
    "tableStyles",
    "theme",
    "threadedComment",
    "viewProps",
    "vmlDrawing",
    "worksheet",
];

pub(crate) fn is_rewritten(kind: &str) -> bool {
    REWRITTEN.contains(&kind)
}

#[derive(Debug, Clone)]
pub(crate) enum Target {
    /// Name of a part, without its leading slash.
    Part(String),
    /// An address outside the file.
    External(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Relation {
    pub id: String,
    /// The full relationship type, an address.
    pub uri: String,
    pub target: Target,
}

impl Relation {
    /// Last word of the type, the same in strict and transitional files.
    pub fn kind(&self) -> &str {
        self.uri.rsplit('/').next().unwrap_or_default()
    }

    /// The part it leads to, if it stays in the file.
    pub fn part(&self) -> Option<&str> {
        match &self.target {
            Target::Part(name) => Some(name),
            Target::External(_) => None,
        }
    }
}

pub(crate) enum Body {
    Xml(Element),
    Raw(Vec<u8>),
}

pub(crate) struct Part {
    /// Last word of the relationship type that leads here.
    pub kind: String,
    pub content_type: String,
    pub body: Body,
    pub relations: Vec<Relation>,
}

impl Part {
    pub fn xml(&self) -> Option<&Element> {
        match &self.body {
            Body::Xml(root) => Some(root),
            Body::Raw(_) => None,
        }
    }

    /// The parts that relationships lead to, by identifier.
    pub fn targets(&self) -> HashMap<&str, &str> {
        let relations = self.relations.iter();
        relations
            .filter_map(|r| Some((r.id.as_str(), r.part()?)))
            .collect()
    }

    /// The first part linked with this kind of relationship.
    pub fn linked(&self, kind: &str) -> Option<&str> {
        self.relations
            .iter()
            .filter(|r| r.kind() == kind)
            .find_map(Relation::part)
    }
}

pub(crate) struct Package {
    pub parts: BTreeMap<String, Part>,
    pub main: String,
    relations: Vec<Relation>,
}

/// What to keep when reading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Keep {
    /// Only what can be searched and rewritten.
    Searchable,
    Everything,
}

/// Unpacks the archive. Sizes are counted while reading: the ones written in
/// the archive can lie.
fn unpack(bytes: &[u8], limits: &Limits) -> Result<BTreeMap<String, Vec<u8>>, DocError> {
    const OLD_OR_ENCRYPTED: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0];
    if bytes.starts_with(OLD_OR_ENCRYPTED) {
        return Err(DocError::Protected);
    }
    let broken = |_| DocError::Damaged(Damage::Archive);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(broken)?;
    if archive.len() > limits.entries {
        return Err(DocError::Limit(Excess::Parts));
    }
    if archive.has_duplicate_names() {
        return Err(DocError::Damaged(Damage::PartTwice));
    }
    let mut left = limits.unpacked_bytes;
    let mut names = HashSet::new();
    let mut parts = BTreeMap::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(broken)?;
        if entry.encrypted() {
            return Err(DocError::Protected);
        }
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(broken)?.into_owned();
        drop(entry);
        let clean = resolve("", &name).filter(|clean| *clean == name);
        let name = clean.ok_or(DocError::Damaged(Damage::PartName))?;
        // Names differ by more than their case in a valid file.
        if !names.insert(name.to_lowercase()) {
            return Err(DocError::Damaged(Damage::PartTwice));
        }
        let mut content = Vec::new();
        let read = archive
            .by_index(index)
            .map_err(broken)?
            .take(left + 1)
            .read_to_end(&mut content)
            .map_err(|_| DocError::Damaged(Damage::PartUnreadable))?;
        left = left
            .checked_sub(read as u64)
            .ok_or(DocError::Limit(Excess::Unpacked))?;
        parts.insert(name, content);
    }
    Ok(parts)
}

/// Full name of `target` as written in a part of `folder`. `None` when it
/// leaves the package.
fn resolve(folder: &str, target: &str) -> Option<String> {
    let (mut path, rest) = match target.strip_prefix('/') {
        Some(rest) => (Vec::new(), rest),
        None => (
            folder.split('/').filter(|s| !s.is_empty()).collect(),
            target,
        ),
    };
    for segment in rest.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                path.pop()?;
            }
            name if name.contains(['\\', ':', '\0']) => return None,
            name => path.push(name),
        }
    }
    (!path.is_empty()).then(|| path.join("/"))
}

fn folder(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn relations_name(name: &str) -> String {
    match name.rsplit_once('/') {
        Some((folder, file)) => format!("{folder}/_rels/{file}.rels"),
        None => format!("_rels/{name}.rels"),
    }
}

/// Content types by part name and by extension, both in lower case.
struct ContentTypes {
    parts: BTreeMap<String, String>,
    extensions: BTreeMap<String, String>,
}

impl ContentTypes {
    fn of(&self, name: &str) -> &str {
        let name = name.to_lowercase();
        let extension = name.rsplit('.').next().unwrap_or_default();
        self.parts
            .get(&name)
            .or_else(|| self.extensions.get(extension))
            .map_or("application/octet-stream", String::as_str)
    }
}

struct Reader<'l> {
    files: BTreeMap<String, Vec<u8>>,
    types: ContentTypes,
    limits: &'l Limits,
    nodes: usize,
    removed: BTreeSet<Removed>,
}

impl Reader<'_> {
    fn parse(&mut self, name: &str) -> Result<Option<Element>, DocError> {
        let Some(bytes) = self.files.get(name) else {
            return Ok(None);
        };
        xml::parse(bytes, self.limits, &mut self.nodes).map(Some)
    }

    fn relations(&mut self, part: &str) -> Result<Vec<Relation>, DocError> {
        let Some(root) = self.parse(&relations_name(part))? else {
            return Ok(Vec::new());
        };
        let mut found: Vec<Relation> = Vec::new();
        let mut known = HashSet::new();
        for relation in root.elements().filter(|e| e.local() == "Relationship") {
            let attr = |name| relation.attr(name).unwrap_or_default();
            let external = attr("TargetMode").eq_ignore_ascii_case("external");
            let target = if external {
                Target::External(attr("Target").to_owned())
            } else {
                let path = attr("Target").split('#').next().unwrap_or_default();
                match resolve(folder(part), path) {
                    Some(name) => Target::Part(name),
                    // A link to a place in the same document.
                    None if path.is_empty() => continue,
                    None => return Err(DocError::Damaged(Damage::LinkOutside)),
                }
            };
            if !known.insert(attr("Id").to_owned()) {
                return Err(DocError::Damaged(Damage::RelationTwice));
            }
            found.push(Relation {
                id: attr("Id").to_owned(),
                uri: attr("Type").to_owned(),
                target,
            });
        }
        Ok(found)
    }

    /// Drops the links whose target cannot be searched.
    fn filter(&mut self, relations: &mut Vec<Relation>) {
        relations.retain(|relation| {
            let kind = relation.kind();
            let kept = match relation.target {
                Target::External(_) => kind == "hyperlink",
                Target::Part(_) => is_rewritten(kind) || kind == "image",
            };
            if !kept {
                self.removed.extend(Removed::of_relation(relation));
            }
            kept
        });
    }
}

impl Package {
    pub fn read(
        bytes: &[u8],
        keep: Keep,
        limits: &Limits,
        deadline: Deadline,
    ) -> Result<(Self, BTreeSet<Removed>), DocError> {
        let files = unpack(bytes, limits)?;
        let mut nodes = 0;
        let types = files
            .get("[Content_Types].xml")
            .ok_or(DocError::Damaged(Damage::NotOffice))?;
        let types = content_types(&xml::parse(types, limits, &mut nodes)?);
        let mut reader = Reader {
            files,
            types,
            limits,
            nodes,
            removed: BTreeSet::new(),
        };
        let mut relations = reader.relations("")?;
        if keep == Keep::Searchable {
            reader.filter(&mut relations);
            relations.retain(|r| r.kind() == "officeDocument");
        }
        let main = relations
            .iter()
            .find_map(|r| match &r.target {
                Target::Part(name) if r.kind() == "officeDocument" => Some(name.clone()),
                _ => None,
            })
            .ok_or(DocError::Damaged(Damage::MainMissing))?;
        if reader
            .types
            .of(&main)
            .to_lowercase()
            .contains("macroenabled")
        {
            return Err(DocError::Macros);
        }
        let mut package = Self {
            parts: BTreeMap::new(),
            main,
            relations,
        };
        package.follow(&mut reader, keep, deadline)?;
        Ok((package, reader.removed))
    }

    /// Reads every part that can be reached from the main one.
    fn follow(
        &mut self,
        reader: &mut Reader<'_>,
        keep: Keep,
        deadline: Deadline,
    ) -> Result<(), DocError> {
        let picture = format!("{}/{PLACEHOLDER}", folder(&self.main));
        let mut queue: VecDeque<Relation> = self.relations.clone().into();
        while let Some(relation) = queue.pop_front() {
            let Target::Part(name) = &relation.target else {
                continue;
            };
            if self.parts.contains_key(name) {
                continue;
            }
            deadline.check()?;
            let kind = relation.kind().to_owned();
            let content_type = reader.types.of(name).to_owned();
            if keep == Keep::Searchable && kind == "image" {
                // Only the placeholder is linked, see below.
                continue;
            }
            let readable = is_rewritten(&kind)
                && (content_type.ends_with("xml") || content_type.ends_with("vmlDrawing"));
            let body = if readable {
                match reader.parse(name) {
                    Ok(Some(root)) => Body::Xml(root),
                    // VML comes from before XML tools and is not always valid.
                    Ok(None) | Err(DocError::Damaged(_)) if kind == "vmlDrawing" => {
                        reader.removed.insert(Removed::Other);
                        continue;
                    }
                    Ok(None) => return Err(DocError::Damaged(Damage::PartMissing)),
                    Err(error) => return Err(error),
                }
            } else if keep == Keep::Searchable {
                reader.removed.insert(Removed::Other);
                continue;
            } else {
                match reader.files.get(name) {
                    Some(bytes) => Body::Raw(bytes.clone()),
                    None => continue,
                }
            };
            let mut relations = reader.relations(name)?;
            if keep == Keep::Searchable {
                reader.filter(&mut relations);
                for relation in relations.iter_mut().filter(|r| r.kind() == "image") {
                    relation.target = Target::Part(picture.clone());
                    reader.removed.insert(Removed::Pictures);
                }
            }
            queue.extend(relations.iter().cloned());
            self.parts.insert(
                name.clone(),
                Part {
                    kind,
                    content_type,
                    body,
                    relations,
                },
            );
        }
        let pictured = keep == Keep::Searchable && self.links_to(&picture);
        if pictured {
            self.parts.insert(
                picture,
                Part {
                    kind: "image".to_owned(),
                    content_type: "image/png".to_owned(),
                    body: Body::Raw(grey_pixel()?),
                    relations: Vec::new(),
                },
            );
        }
        // A link to a part that was not kept would damage the copy.
        let names: HashSet<String> = self.parts.keys().cloned().collect();
        let leads = |r: &Relation| match &r.target {
            Target::Part(name) => names.contains(name),
            Target::External(_) => true,
        };
        self.relations.retain(leads);
        for part in self.parts.values_mut() {
            part.relations.retain(leads);
        }
        Ok(())
    }

    fn links_to(&self, name: &str) -> bool {
        self.parts
            .values()
            .flat_map(|part| &part.relations)
            .any(|r| matches!(&r.target, Target::Part(target) if target == name))
    }

    pub fn main(&self) -> Option<&Part> {
        self.parts.get(&self.main)
    }

    pub fn xml(&self, name: &str) -> Option<&Element> {
        self.parts.get(name)?.xml()
    }

    /// Builds the archive again. Nothing of the old container survives: no
    /// comment, date, extra field or unlisted file.
    pub fn write(&self) -> Result<Vec<u8>, DocError> {
        let failed = |_| DocError::Damaged(Damage::Writing);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        let mut add = |name: &str, bytes: &[u8]| -> Result<(), DocError> {
            zip.start_file(name, options).map_err(failed)?;
            zip.write_all(bytes)
                .map_err(|_| DocError::Damaged(Damage::Writing))
        };
        add("[Content_Types].xml", &self.content_types())?;
        add("_rels/.rels", &relations(&self.relations))?;
        for (name, part) in &self.parts {
            match &part.body {
                Body::Xml(root) => add(name, &xml::write(root))?,
                Body::Raw(bytes) => add(name, bytes)?,
            }
            if !part.relations.is_empty() {
                add(&relations_name(name), &relations(&part.relations))?;
            }
        }
        Ok(zip.finish().map_err(failed)?.into_inner())
    }

    fn content_types(&self) -> Vec<u8> {
        let default = |extension: &str, mime: &str| {
            element(
                "Default",
                &[("Extension", extension), ("ContentType", mime)],
            )
        };
        let mut children = vec![
            default(
                "rels",
                "application/vnd.openxmlformats-package.relationships+xml",
            ),
            default("xml", "application/xml"),
        ];
        for (name, part) in &self.parts {
            children.push(element(
                "Override",
                &[
                    ("PartName", &format!("/{name}")),
                    ("ContentType", &part.content_type),
                ],
            ));
        }
        let mut root = element("Types", &[("xmlns", CONTENT_TYPES)]);
        root.children = children.into_iter().map(Node::Element).collect();
        xml::write(&root)
    }
}

fn element(name: &str, attrs: &[(&str, &str)]) -> Element {
    Element {
        name: name.into(),
        ns: Ns::None,
        attrs: attrs
            .iter()
            .map(|(name, value)| Attr {
                name: (*name).into(),
                ns: Ns::None,
                value: (*value).to_owned(),
            })
            .collect(),
        children: Vec::new(),
    }
}

fn relations(relations: &[Relation]) -> Vec<u8> {
    let mut root = element("Relationships", &[("xmlns", RELATIONSHIPS)]);
    for relation in relations {
        let (target, mode) = match &relation.target {
            Target::Part(name) => (format!("/{name}"), None),
            Target::External(address) => (address.clone(), Some("External")),
        };
        let mut attrs = vec![
            ("Id", relation.id.as_str()),
            ("Type", relation.uri.as_str()),
            ("Target", target.as_str()),
        ];
        attrs.extend(mode.map(|mode| ("TargetMode", mode)));
        root.children
            .push(Node::Element(element("Relationship", &attrs)));
    }
    xml::write(&root)
}

fn content_types(root: &Element) -> ContentTypes {
    let list = |element: &str, key: &str| {
        root.elements()
            .filter(|e| e.local() == element)
            .filter_map(|e| {
                let key = e.attr(key)?.trim_start_matches('/').to_lowercase();
                Some((key, e.attr("ContentType")?.to_owned()))
            })
            .collect()
    };
    ContentTypes {
        parts: list("Override", "PartName"),
        extensions: list("Default", "Extension"),
    }
}

/// What stands where a picture was.
fn grey_pixel() -> Result<Vec<u8>, DocError> {
    let mut out = Cursor::new(Vec::new());
    image::GrayImage::from_pixel(1, 1, image::Luma([200]))
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|_| DocError::Damaged(Damage::Writing))?;
    Ok(out.into_inner())
}
