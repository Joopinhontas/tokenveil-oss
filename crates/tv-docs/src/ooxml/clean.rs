//! Removes from a part what cannot be searched, before anything is read.

use std::collections::{BTreeSet, HashSet};

use crate::xml::{Attr, Element, Node, Ns};
use crate::Removed;

/// What happens to an element after a look at its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fate {
    Keep,
    Drop,
    /// Makes no sense without its parent: both go, up to an element that can
    /// go alone.
    DropParent,
}

/// Elements that can be removed as a whole when a required part of them is.
const REMOVABLE: [&str; 5] = ["object", "graphicFrame", "pict", "cfRule", "dataValidation"];
/// Lists that are invalid when empty.
const LISTS: [&str; 9] = [
    "conditionalFormatting",
    "controls",
    "dataValidations",
    "definedNames",
    "externalReferences",
    "hyperlinks",
    "oleObjects",
    "pivotCaches",
    "tableParts",
];

/// Applies `fate` to every child, then says what becomes of the parent.
pub(crate) fn prune_children(
    parent: &mut Element,
    mut fate: impl FnMut(&mut Element) -> Fate,
) -> Fate {
    let mut climbs = false;
    let mut dropped = false;
    parent.children.retain_mut(|node| {
        let Node::Element(child) = node else {
            return true;
        };
        match fate(child) {
            Fate::Keep => true,
            Fate::Drop => {
                dropped = true;
                false
            }
            Fate::DropParent => {
                climbs = true;
                false
            }
        }
    });
    if climbs {
        return if REMOVABLE.contains(&parent.local()) {
            Fate::Drop
        } else {
            Fate::DropParent
        };
    }
    if dropped && LISTS.contains(&parent.local()) {
        let left = parent.elements().count();
        if left == 0 {
            return Fate::Drop;
        }
        if parent.attr("count").is_some() {
            parent.set_attr("count", &left.to_string());
        }
    }
    Fate::Keep
}

/// `links` holds the relationships that were kept for this part.
pub(crate) fn clean(root: &mut Element, links: &HashSet<&str>, removed: &mut BTreeSet<Removed>) {
    clean_element(root, links, removed);
}

fn clean_element(
    element: &mut Element,
    links: &HashSet<&str>,
    removed: &mut BTreeSet<Removed>,
) -> Fate {
    if let Some(what) = unsearchable(element) {
        removed.extend(what);
        return Fate::Drop;
    }
    if element.local() == "OLEObject" || element.local() == "oleObj" {
        removed.insert(Removed::EmbeddedFiles);
        return Fate::DropParent;
    }
    if !keep_links(element, links) {
        return Fate::Drop;
    }
    element.attrs.retain(|attr| !is_private(attr));
    if element.ns == Ns::Drawing
        && matches!(
            element.local(),
            "theme" | "clrScheme" | "fontScheme" | "fmtScheme"
        )
    {
        // Often the one of the company. Nothing refers to it.
        element.set_attr("name", "Office");
    }
    for attr in &mut element.attrs {
        if attr.local() == "userId" || attr.local() == "providerId" {
            // Account of a comment's author.
            attr.value = "None".to_owned();
        }
    }
    if matches!(element.local(), "instrText" | "fldSimple") {
        decode_field(element);
    }
    prune_children(element, |child| clean_element(child, links, removed))
}

/// Elements whose content is opaque, private to Office, or useless without a
/// part that was left out. The inner option is what to tell the user.
fn unsearchable(element: &Element) -> Option<Option<Removed>> {
    let name = element.local();
    if name == "extLst" {
        return Some((!element.children.is_empty()).then_some(Removed::Extensions));
    }
    Some(match (element.ns, name) {
        (Ns::Word, "altChunk" | "control" | "subDoc") => Some(Removed::EmbeddedFiles),
        (Ns::Word, "attachedTemplate" | "mailMerge") => Some(Removed::LinkedFiles),
        (Ns::Word, "dataBinding" | "docVars" | "fldData" | "attachedSchema") => {
            Some(Removed::CustomData)
        }
        (Ns::Word, "delInstrText") => Some(Removed::DeletedText),
        // Names of the people allowed to edit, and session numbers.
        (Ns::Word, "permStart" | "permEnd" | "rsids" | "saveThroughXslt") => None,
        (Ns::Word, "embedRegular" | "embedBold" | "embedItalic" | "embedBoldItalic") => None,
        (Ns::Sheet, "oleObjects" | "controls") => Some(Removed::EmbeddedFiles),
        (Ns::Sheet, "externalReferences") => Some(Removed::LinkedFiles),
        (Ns::Sheet, "pivotCaches") => Some(Removed::PivotTables),
        (Ns::Sheet, "customSheetViews" | "customWorkbookViews" | "scenarios") => {
            Some(Removed::Extensions)
        }
        (Ns::Sheet, "fileSharing" | "fileRecoveryPr" | "phoneticPr" | "rPh") => None,
        (Ns::Sheet, "smartTags" | "smartTagPr" | "smartTagTypes" | "webPublishing") => None,
        (Ns::Sheet, "webPublishItems" | "webPublishObjects" | "xmlColumnPr") => None,
        (Ns::Sheet, "legacyDrawingHF" | "picture") => Some(Removed::Pictures),
        (Ns::Slide, "controls" | "custDataLst" | "smartTags") => Some(Removed::CustomData),
        (Ns::Slide, "embeddedFontLst") => None,
        // Names that somebody chose, and that only the office suite shows.
        (Ns::Slide, "custShowLst") | (Ns::Sheet, "protectedRanges") => Some(Removed::Extensions),
        (Ns::Drawing, "custClrLst") => None,
        (_, "absPath" | "revisionPtr") => None,
        (_, "audioFile" | "videoFile" | "wavAudioFile" | "quickTimeFile" | "audioCd" | "snd") => {
            Some(Removed::Pictures)
        }
        _ => return None,
    })
}

/// Drops references to relationships that were left out. Returns whether the
/// element still makes sense.
fn keep_links(element: &mut Element, links: &HashSet<&str>) -> bool {
    let is_broken = |attr: &Attr| {
        attr.ns == Ns::Relation && !attr.value.is_empty() && !links.contains(attr.value.as_str())
    };
    if !element.attrs.iter().any(is_broken) {
        return true;
    }
    let survives = match element.local() {
        "blip" => element
            .relation("embed")
            .is_some_and(|id| links.contains(id)),
        // Word keeps its visible text inside the link.
        "hyperlink" => element.ns == Ns::Word || element.attr("location").is_some(),
        _ => false,
    };
    element.attrs.retain(|attr| !is_broken(attr));
    survives
}

/// Attributes that point to parts left out, or that describe who edited.
fn is_private(attr: &Attr) -> bool {
    matches!(
        attr.local(),
        "gfxdata"
            | "tableType"
            | "connectionId"
            | "queryTableFieldId"
            | "macro"
            | "entryMacro"
            | "exitMacro"
    ) && attr.ns != Ns::Xmlns
}

/// An address in a field code hides characters behind `%40`.
fn decode_field(element: &mut Element) {
    for node in &mut element.children {
        if let Node::Text(text) = node {
            *text = percent_decode(text);
        }
    }
    if let Some(code) = element.attr("instr").map(percent_decode) {
        element.set_attr("instr", &code);
    }
}

/// `text` without percent escapes, or as it is when they are not UTF-8.
pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escape = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escape {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// Escapes what an address cannot hold, without touching what it can.
pub(crate) fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_graphic() && !matches!(byte, b'<' | b'>' | b'"' | b'`' | b'{' | b'}') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
