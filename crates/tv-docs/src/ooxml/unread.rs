//! What an Office file holds that [`super::blocks`] does not give.

use super::package::{Package, Part, Target};
use crate::limits::Deadline;
use crate::xml::{Element, Ns};
use crate::{DocError, Note, Removed};

/// In a fixed order, each note once.
pub(super) fn notes(package: &Package, deadline: Deadline) -> Result<Vec<Note>, DocError> {
    let mut found = Found::default();
    for part in package.parts.values() {
        deadline.check()?;
        found.relations(part);
        if let Some(root) = part.xml() {
            found.walk(root);
            found.missing |= lists_missing_parts(package, part, root);
            let under_slides = matches!(part.kind.as_str(), "slideMaster" | "slideLayout");
            found.missing |= under_slides && shows_text(root);
        }
    }
    let all = [
        (found.links, Note::LinksNotRead { pages: Vec::new() }),
        (found.files, Note::FilesNotRead { pages: Vec::new() }),
        (found.deletions, Note::DeletionsNotRead),
        (found.formulas, Note::FormulasNotRead),
        (found.missing, Note::PartsNotRead),
    ];
    let notes = all.into_iter().filter(|(is_found, _)| *is_found);
    Ok(notes.map(|(_, note)| note).collect())
}

#[derive(Default)]
struct Found {
    links: bool,
    files: bool,
    deletions: bool,
    formulas: bool,
    missing: bool,
}

impl Found {
    fn relations(&mut self, part: &Part) {
        for relation in &part.relations {
            let is_outside = matches!(relation.target, Target::External(_));
            match relation.kind() {
                "hyperlink" if is_outside => self.links = true,
                "audio" | "video" | "media" => self.files = true,
                _ => {
                    let lost = Removed::of_relation(relation);
                    let files = [Some(Removed::EmbeddedFiles), Some(Removed::LinkedFiles)];
                    self.files |= files.contains(&lost);
                }
            }
        }
    }

    fn walk(&mut self, e: &Element) {
        let is_link = |text: &str| text.to_ascii_uppercase().contains("HYPERLINK");
        match (e.ns, e.local()) {
            // A field: the address is in its code, only its result is read.
            (Ns::Word, "instrText") => self.links |= is_link(&e.text()),
            (Ns::Word, "fldSimple") => self.links |= e.attr("instr").is_some_and(is_link),
            (Ns::Word, "del" | "moveFrom") => self.deletions |= has_text(e),
            (Ns::Sheet, "c") => {
                if let Some(formula) = e.child("f") {
                    self.links |= is_link(&formula.text());
                    self.formulas |= e.child("v").is_none_or(|v| v.text().is_empty());
                }
            }
            // Printed above and below each page of a sheet.
            (Ns::Sheet, "headerFooter") => self.missing |= has_text(e),
            _ => {}
        }
        e.elements().for_each(|child| self.walk(child));
    }
}

fn has_text(e: &Element) -> bool {
    !e.text().trim().is_empty() || e.elements().any(has_text)
}

/// A text written on a master or on a layout is on every slide that uses it,
/// and is not read with them. What a placeholder holds there only says what to
/// type in it, and shows on no slide.
fn shows_text(e: &Element) -> bool {
    match e.local() {
        "sp" => {
            let about = e.child("nvSpPr").and_then(|about| about.child("nvPr"));
            let placeholder = about.is_some_and(|about| about.child("ph").is_some());
            !placeholder && e.child("txBody").is_some_and(has_text)
        }
        "graphicFrame" => has_text(e),
        _ => e.elements().any(shows_text),
    }
}

/// Sheets and slides that are listed but are not there, or are of a kind that
/// is not read.
fn lists_missing_parts(package: &Package, part: &Part, root: &Element) -> bool {
    let list = match root.ns {
        Ns::Sheet => root.child("sheets"),
        Ns::Slide => root.child("sldIdLst"),
        _ => None,
    };
    let targets = part.targets();
    let mut listed = list.into_iter().flat_map(Element::elements);
    listed.any(|e| {
        let name = e.relation("id").and_then(|id| targets.get(id));
        name.and_then(|name| package.xml(name)).is_none()
    })
}
