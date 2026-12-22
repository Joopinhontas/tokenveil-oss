//! Word, Excel and PowerPoint files.

mod blocks;
mod cells;
mod clean;
mod formula;
pub(crate) mod package;
mod unread;
mod visit;

use std::collections::{BTreeSet, HashSet};

use self::package::{Body, Keep, Package, Target};
use self::visit::Shared;
use crate::copy::Other;
use crate::limits::Deadline;
use crate::rewrite::{Collector, Editor, Search};
use crate::xml::{Element, Node, Ns};
use crate::{Block, Damage, DocError, Format, Limits, Note, Place, Removed};

pub(crate) struct OfficeFile {
    package: Package,
    removed: BTreeSet<Removed>,
}

impl OfficeFile {
    pub fn read(
        bytes: &[u8],
        format: Format,
        keep: Keep,
        limits: &Limits,
        deadline: Deadline,
    ) -> Result<Self, DocError> {
        let (package, removed) = Package::read(bytes, keep, limits, deadline)?;
        let expected = match format {
            Format::Docx => Ns::Word,
            Format::Xlsx => Ns::Sheet,
            _ => Ns::Slide,
        };
        let main = package.main().and_then(|main| main.xml());
        if main.map(|root| root.ns) != Some(expected) {
            return Err(DocError::Damaged(Damage::OtherFormat));
        }
        Ok(Self { package, removed })
    }

    /// Takes out what cannot be searched.
    pub fn clean(&mut self) {
        for part in self.package.parts.values_mut() {
            let links: HashSet<&str> = part.relations.iter().map(|r| r.id.as_str()).collect();
            if let Body::Xml(root) = &mut part.body {
                clean::clean(root, &links, &mut self.removed);
            }
        }
    }

    /// Offers every text to `editor`, always in the same order.
    pub fn visit(&mut self, editor: &mut dyn Editor, deadline: Deadline) -> Result<(), DocError> {
        let main = self.package.main.clone();
        let styles = self.package.main().and_then(|p| p.linked("styles"));
        let mut shared = Shared::default();
        shared.styles = cells::Styles::read(
            self.package.xml(&main),
            styles.and_then(|name| self.package.xml(name)),
        );
        // Formulas need the new names of sheets and columns, and links those of
        // bookmarks.
        for part in self.package.parts.values_mut() {
            let Body::Xml(root) = &mut part.body else {
                continue;
            };
            match root.local() {
                "workbook" => {
                    visit::rename_sheets(root, &mut shared, editor);
                    visit::drop_names(root, &mut shared, editor);
                }
                "table" if root.ns == Ns::Sheet => {
                    visit::rename_table(root, &mut shared, editor);
                    visit::visit(root, &mut shared, editor);
                }
                _ if root.ns == Ns::Word => visit::rename_bookmarks(root, &mut shared, editor),
                _ => {}
            }
        }
        for part in self.package.parts.values_mut() {
            deadline.check()?;
            match &mut part.body {
                Body::Xml(root) if !root.is(Ns::Sheet, "table") => {
                    visit::visit(root, &mut shared, editor);
                }
                _ => {}
            }
            for relation in &mut part.relations {
                // An office suite opens the other ones by itself: a value
                // put back in the address would leave with the request.
                if editor.is_restoring() && relation.kind() != "hyperlink" {
                    continue;
                }
                if let Target::External(address) = &mut relation.target {
                    let mut decoded = clean::percent_decode(address);
                    if editor.edit_one(Search::Detect, &mut decoded) {
                        *address = clean::percent_encode(&decoded);
                    }
                }
            }
        }
        self.removed.extend(shared.removed);
        Ok(())
    }

    /// What [`Self::visit`] did not offer as a text of its own: attributes,
    /// the names and links of the parts, fragments of texts.
    pub fn others(
        &self,
        collector: &Collector,
        deadline: Deadline,
    ) -> Result<Vec<Other>, DocError> {
        let mut all = BTreeSet::new();
        for (name, part) in &self.package.parts {
            let mut texts = HashSet::new();
            texts.insert((name.as_str(), false));
            texts.extend(part.relations.iter().map(|r| (r.id.as_str(), false)));
            if let Body::Xml(root) = &part.body {
                strings(root, &mut texts);
            }
            let place = Place::of_part(&part.kind);
            let texts = texts.into_iter().filter(|(text, _)| !collector.has(text));
            all.extend(texts.map(|(text, is_part)| Other {
                place,
                text: text.to_owned(),
                is_part,
            }));
            deadline.check()?;
        }
        Ok(all.into_iter().collect())
    }

    pub fn write(&self) -> Result<Vec<u8>, DocError> {
        self.package.write()
    }

    pub fn removed(self) -> Vec<Removed> {
        self.removed.into_iter().collect()
    }

    /// What [`Self::blocks`] leaves out. For a file read with
    /// [`Keep::Everything`].
    pub fn unread(&self, deadline: Deadline) -> Result<Vec<Note>, DocError> {
        let mut notes = unread::notes(&self.package, deadline)?;
        let skipped = !self.removed.is_empty();
        if skipped && !notes.contains(&Note::PartsNotRead) {
            notes.push(Note::PartsNotRead);
        }
        Ok(notes)
    }

    pub fn has_pictures(&self) -> bool {
        self.package.parts.values().any(|part| part.kind == "image")
    }

    pub fn blocks(&self, deadline: Deadline) -> Result<Vec<Block>, DocError> {
        blocks::read(&self.package, deadline)
    }
}

/// Every text and attribute of a part, except the vocabulary of Office.
fn strings<'e>(e: &'e Element, out: &mut HashSet<(&'e str, bool)>) {
    let element = e.local();
    if element != "lsdException" {
        for attr in &e.attrs {
            let is_font = matches!(
                attr.local(),
                "typeface" | "ascii" | "hAnsi" | "cs" | "eastAsia"
            ) || matches!(element, "font" | "rFont" | "name" | "altName")
                && e.ns != Ns::Other;
            let search = visit::search(e, attr);
            if search == Some(Search::Font) {
                // Searched for known values only, and made neutral: a font
                // named like a person is no reason to stop the copy.
                continue;
            }
            if search.is_some() || !(is_font || is_vocabulary(&attr.value)) {
                // Its words were offered one by one.
                out.insert((&attr.value, attr.local() == "formatCode"));
            }
        }
    }
    if e.ns == Ns::Other {
        out.insert((element, false));
    }
    for node in &e.children {
        match node {
            Node::Element(child) => strings(child, out),
            Node::Text(text) => {
                if !is_vocabulary(text) {
                    out.insert((text, true));
                }
            }
        }
    }
}

/// Keywords, measures, colours, identifiers and namespace addresses.
fn is_vocabulary(value: &str) -> bool {
    const ADDRESSES: [&str; 5] = [
        "http://schemas.",
        "http://purl.oclc.org/ooxml/",
        "http://www.w3.org/",
        "urn:schemas-microsoft-com:",
        "http://descriptions.openxmlformats.org/",
    ];
    if ADDRESSES.iter().any(|prefix| value.starts_with(prefix)) {
        return true;
    }
    let is_keyword = value.starts_with(|c: char| c.is_ascii_lowercase())
        && value.bytes().all(|b| b.is_ascii_alphanumeric());
    let is_measure = value.len() < 9
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b"+-.,:% ".contains(&b));
    let is_guid = value.len() == 38 && value.starts_with('{') && value.ends_with('}');
    is_keyword || is_measure || is_guid
}
