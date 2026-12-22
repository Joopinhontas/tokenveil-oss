//! Offers every text of a part to an editor: paragraphs, cells, formulas, and
//! the attributes that hold words.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::cells::{self, Styles};
use super::clean::{prune_children, Fate};
use super::formula;
use crate::rewrite::{joined, Editor, Piece, Search};
use crate::xml::{self, Attr, Element, Node, Ns};
use crate::Removed;

/// What the parts of one document share while it is edited.
#[derive(Default)]
pub(crate) struct Shared {
    /// Every sheet, with its new name.
    pub sheets: HashMap<String, String>,
    /// Tables, columns and ranges whose name changed or went: formulas that
    /// use them go.
    pub renamed: Vec<String>,
    /// Bookmarks whose name held a value, with their new name.
    pub bookmarks: HashMap<String, String>,
    pub styles: Styles,
    pub removed: HashSet<Removed>,
    /// Shared formulas whose definition was dropped in the current sheet.
    lost_formulas: HashSet<String>,
}

pub(crate) fn visit(root: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) {
    shared.lost_formulas.clear();
    if editor.is_restoring() && root.ns == Ns::Word && disarm_fields(root) {
        shared.removed.insert(Removed::LinkedFiles);
    }
    element(root, shared, editor);
    if !shared.lost_formulas.is_empty() {
        drop_lost_formulas(root, &shared.lost_formulas);
    }
}

fn element(e: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) -> Fate {
    attributes(e, shared, editor);
    let local = e.name.clone();
    match (e.ns, xml::local(&local)) {
        (Ns::Word | Ns::Drawing, "p") => {
            paragraph(e, shared, editor);
            return Fate::Keep;
        }
        (Ns::Sheet, "si" | "is" | "text") => {
            let mut pieces = Vec::new();
            gather(e, false, true, &mut pieces);
            editor.edit(Search::Detect, &mut pieces);
            // The font of each run.
            for run in e.elements_mut() {
                nested_attributes(run, shared, editor);
            }
            return Fate::Keep;
        }
        (Ns::Sheet, "c") => {
            cell(e, shared, editor);
            return Fate::Keep;
        }
        (Ns::Sheet, "definedName") => {
            let name = e.attr("name").unwrap_or_default().to_owned();
            if shared.renamed.contains(&name) || !keep_formula(e, shared, editor) {
                shared.removed.insert(Removed::Formulas);
                return Fate::Drop;
            }
            for attr in &mut e.attrs {
                if matches!(
                    attr.local(),
                    "comment" | "description" | "help" | "statusBar"
                ) {
                    editor.edit_one(Search::Detect, &mut attr.value);
                }
            }
            return Fate::Keep;
        }
        (Ns::Sheet, "calculatedColumnFormula" | "totalsRowFormula") => {
            if !keep_formula(e, shared, editor) {
                shared.removed.insert(Removed::Formulas);
                return Fate::Drop;
            }
            return Fate::Keep;
        }
        (Ns::Sheet, "formula" | "formula1" | "formula2") => {
            if !keep_formula(e, shared, editor) {
                shared.removed.insert(Removed::Formulas);
                return Fate::DropParent;
            }
            return Fate::Keep;
        }
        (Ns::Chart, "f") => {
            if !keep_formula(e, shared, editor) {
                shared.removed.insert(Removed::Formulas);
                e.set_text("#REF!");
            }
            return Fate::Keep;
        }
        (
            Ns::Sheet,
            "oddHeader" | "oddFooter" | "evenHeader" | "evenFooter" | "firstHeader" | "firstFooter",
        ) => {
            page_header(e, editor);
            return Fate::Keep;
        }
        _ => {}
    }
    if e.is(Ns::Word, "style") && e.attr("customStyle").is_some() {
        // Somebody chose this name, which nothing refers to.
        if let Some(name) = e.child("name").and_then(|name| name.attr("val")) {
            // Read here, and replaced with the rest of its attributes.
            editor.is_sensitive(Search::Detect, name);
        }
    }
    own_text(e, editor);
    children(e, shared, editor)
}

fn children(e: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) -> Fate {
    prune_children(e, |child| element(child, shared, editor))
}

/// Text of an element this crate does not know. Short numbers are positions
/// and sizes.
fn own_text(e: &mut Element, editor: &mut dyn Editor) {
    let mut search = Search::Detect;
    if matches!(e.local(), "author") {
        search = Search::Person;
    }
    for node in &mut e.children {
        if let Node::Text(text) = node {
            if !is_plain_number(text) {
                editor.edit_one(search, text);
            }
        }
    }
}

fn is_plain_number(text: &str) -> bool {
    let text = text.trim();
    text.len() < crate::text::MIN_NUMBER_DIGITS
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b"+-.".contains(&b))
}

// Paragraphs

fn paragraph(p: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) {
    if !editor.is_restoring() {
        if let Some((text, deleted)) = before_changes(p) {
            if editor.touches(Search::Detect, &text, &deleted) {
                drop_deletions(p);
                shared.removed.insert(Removed::DeletedText);
            }
        }
    }
    let mut pieces = Vec::new();
    gather(p, false, editor.is_restoring(), &mut pieces);
    editor.edit(Search::Detect, &mut pieces);
    let mut codes = Vec::new();
    gather_codes(p, &mut codes);
    if !(editor.is_restoring() && fetches(&joined(&codes))) {
        editor.edit(Search::Detect, &mut codes);
    }
    for code in &mut codes {
        if let Piece::Text(code) = code {
            rename_in_code(code, &shared.bookmarks);
        }
    }
    prune_children(p, |child| inside(child, shared, editor));
}

/// Whether the instructions of a field bring something from another place. A
/// value put back in them would leave with the request.
fn fetches(codes: &str) -> bool {
    const FETCH: [&str; 8] = [
        "INCLUDEPICTURE",
        "INCLUDETEXT",
        "INCLUDE",
        "IMPORT",
        "DDEAUTO",
        "DDE",
        "DATABASE",
        "LINK",
    ];
    codes.lines().any(|code| {
        let mut words = code.split(|c: char| !c.is_ascii_alphanumeric());
        let name = words.find(|word| !word.is_empty()).unwrap_or_default();
        FETCH.contains(&name.to_ascii_uppercase().as_str())
    })
}

/// A piece of a field, in reading order over a whole part.
enum Mark<'a> {
    Begin,
    Separate,
    End,
    /// A field written as one element.
    Inner,
    Code(&'a mut String),
    /// A paragraph starts.
    Paragraph,
}

fn gather_marks<'a>(e: &'a mut Element, out: &mut Vec<Mark<'a>>) {
    for node in &mut e.children {
        let Node::Element(child) = node else { continue };
        match child.local() {
            "fldChar" => match child.attr("fldCharType") {
                Some("begin") => out.push(Mark::Begin),
                Some("separate") => out.push(Mark::Separate),
                Some("end") => out.push(Mark::End),
                _ => {}
            },
            "instrText" | "delInstrText" => {
                for node in &mut child.children {
                    if let Node::Text(text) = node {
                        out.push(Mark::Code(text));
                    }
                }
            }
            "p" => {
                out.push(Mark::Paragraph);
                gather_marks(child, out);
            }
            "fldSimple" => {
                out.push(Mark::Inner);
                gather_marks(child, out);
            }
            _ => gather_marks(child, out),
        }
    }
}

/// Empties, in a file that comes back, the instructions of each field that
/// fetches and does not hold its whole address in one paragraph: one that goes
/// on in the next paragraph, or that takes a part of its instructions from
/// another field. Read paragraph by paragraph, the address looks like a text
/// and gets its values back; given by `REF` or `STYLEREF`, it is a text of the
/// page, which must get them back. The office suite would then send them with
/// its request when it opens the file. A field without instructions does
/// nothing. Returns whether there was one.
fn disarm_fields(root: &mut Element) -> bool {
    struct Field {
        start: usize,
        /// Its own instructions so far, without those of the fields inside.
        code: String,
        in_code: bool,
        /// Whether a field or the start of a paragraph cuts its instructions.
        cut: bool,
        /// Whether another field comes before its name, and may give it.
        unnamed: bool,
    }
    impl Field {
        fn must_go(&self) -> bool {
            self.cut && (self.unnamed || fetches(&self.code))
        }
    }

    let mut marks = Vec::new();
    gather_marks(root, &mut marks);
    let mut open: Vec<Field> = Vec::new();
    let mut emptied: Vec<Range<usize>> = Vec::new();
    for (at, mark) in marks.iter().enumerate() {
        match mark {
            Mark::Begin | Mark::Inner => {
                if let Some(outer) = open.last_mut().filter(|outer| outer.in_code) {
                    outer.cut = true;
                    outer.unnamed |= outer.code.trim().is_empty();
                }
                if matches!(mark, Mark::Begin) {
                    open.push(Field {
                        start: at,
                        code: String::new(),
                        in_code: true,
                        cut: false,
                        unnamed: false,
                    });
                }
            }
            Mark::Paragraph => {
                for field in open.iter_mut().filter(|field| field.in_code) {
                    field.cut = true;
                    field.code.push(' ');
                }
            }
            Mark::Code(code) => {
                if let Some(field) = open.last_mut().filter(|field| field.in_code) {
                    field.code.push_str(code.as_str());
                }
            }
            Mark::Separate => {
                if let Some(field) = open.last_mut() {
                    field.in_code = false;
                }
            }
            Mark::End => {
                if let Some(field) = open.pop() {
                    if field.must_go() {
                        emptied.push(field.start..at);
                    }
                }
            }
        }
    }
    // A field that never ends is one all the same.
    let end = marks.len();
    emptied.extend(
        open.iter()
            .filter(|field| field.must_go())
            .map(|field| field.start..end),
    );
    for range in &emptied {
        for mark in &mut marks[range.clone()] {
            if let Mark::Code(code) = mark {
                code.clear();
            }
        }
    }
    !emptied.is_empty()
}

/// Visits what a paragraph holds besides its own text: attributes, text boxes,
/// charts and notes.
fn inside(e: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) -> Fate {
    if is_text(e) || matches!(e.local(), "instrText") {
        return Fate::Keep;
    }
    if e.local() == "p" || e.local() == "txbxContent" || e.local() == "txBody" {
        return element(e, shared, editor);
    }
    attributes(e, shared, editor);
    own_text(e, editor);
    prune_children(e, |child| inside(child, shared, editor))
}

/// A leaf that holds text people read.
fn is_text(e: &Element) -> bool {
    matches!(e.local(), "t" | "delText")
}

fn gap(e: &Element) -> Option<char> {
    match e.local() {
        "tab" | "ptab" => Some('\t'),
        "br" | "cr" => Some('\n'),
        "noBreakHyphen" => Some('-'),
        _ => None,
    }
}

/// The fragments of a paragraph or of a rich text, in reading order. Deleted
/// text is left out unless `all`.
fn gather<'a>(e: &'a mut Element, deleted: bool, all: bool, out: &mut Vec<Piece<'a>>) {
    // Alternatives and pronunciation guides repeat the text.
    let apart = matches!(e.local(), "Choice" | "Fallback" | "rt" | "rPh");
    if apart {
        out.push(Piece::Gap('\n'));
    }
    let direct = e.local() == "t" || (e.local() == "delText" && all);
    for node in &mut e.children {
        match node {
            Node::Text(text) if direct && (!deleted || all) => out.push(Piece::Text(text)),
            Node::Text(_) => {}
            Node::Element(child) => {
                if let Some(c) = gap(child) {
                    out.push(Piece::Gap(c));
                } else if !starts_a_text(child) {
                    let deleted = deleted || is_deletion(child);
                    gather(child, deleted, all, out);
                }
            }
        }
    }
    if apart {
        out.push(Piece::Gap('\n'));
    }
}

/// Text boxes and drawings have paragraphs of their own.
fn starts_a_text(e: &Element) -> bool {
    matches!(
        e.local(),
        "p" | "txbxContent" | "txBody" | "drawing" | "pict" | "object"
    )
}

fn is_deletion(e: &Element) -> bool {
    e.ns == Ns::Word && matches!(e.local(), "del" | "moveFrom")
}

/// The paragraph as it was before tracked changes, with the ranges that were
/// deleted since. `None` without deletions.
fn before_changes(p: &Element) -> Option<(String, Vec<Range<usize>>)> {
    fn walk(e: &Element, deleted: bool, text: &mut String, ranges: &mut Vec<Range<usize>>) {
        for child in e.elements() {
            if let Some(c) = gap(child) {
                text.push(c);
            } else if is_text(child) {
                let start = text.len();
                text.push_str(&child.text());
                if deleted || child.local() == "delText" {
                    ranges.push(start..text.len());
                }
            } else if !starts_a_text(child)
                && !(child.ns == Ns::Word && matches!(child.local(), "ins" | "moveTo"))
            {
                walk(child, deleted || is_deletion(child), text, ranges);
            }
        }
    }
    let (mut text, mut ranges) = (String::new(), Vec::new());
    walk(p, false, &mut text, &mut ranges);
    (!ranges.is_empty()).then_some((text, ranges))
}

fn drop_deletions(e: &mut Element) {
    e.retain(|child| !is_deletion(child) && child.local() != "delText");
    for child in e.elements_mut() {
        if !starts_a_text(child) {
            drop_deletions(child);
        }
    }
}

/// The instructions of the fields of a paragraph, such as the address of a
/// link.
fn gather_codes<'a>(e: &'a mut Element, out: &mut Vec<Piece<'a>>) {
    for node in &mut e.children {
        let Node::Element(child) = node else { continue };
        match child.local() {
            "instrText" => {
                for node in &mut child.children {
                    if let Node::Text(text) = node {
                        out.push(Piece::Text(text));
                    }
                }
            }
            "fldChar" => out.push(Piece::Gap('\n')),
            _ if starts_a_text(child) => {}
            _ => gather_codes(child, out),
        }
    }
}

// Attributes

fn attributes(e: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) {
    if e.ns == Ns::Sheet && matches!(e.local(), "sheet" | "table" | "definedName") {
        // Handled with the workbook and the tables.
        return;
    }
    if e.is(Ns::Sheet, "tableColumn") {
        let before = e.attr("name").unwrap_or_default().to_owned();
        for attr in &mut e.attrs {
            if matches!(attr.local(), "name" | "totalsRowLabel")
                && editor.edit_one(Search::Detect, &mut attr.value)
                && attr.local() == "name"
            {
                shared.renamed.push(before.clone());
            }
        }
        return;
    }
    for index in 0..e.attrs.len() {
        let Some(search) = search(e, &e.attrs[index]) else {
            continue;
        };
        let is_bookmark = e.ns == Ns::Word
            && match e.attrs[index].local() {
                "anchor" => true,
                "name" => e.local() == "bookmarkStart",
                _ => false,
            };
        let attr = &mut e.attrs[index];
        if is_bookmark {
            if let Some(new) = shared.bookmarks.get(&attr.value) {
                attr.value.clone_from(new);
                continue;
            }
        }
        if attr.local() == "formatCode" {
            number_format(&mut attr.value, editor);
            continue;
        }
        if attr.local() == "location" {
            if !formula::edit(&mut attr.value, &shared.sheets, &shared.renamed, editor) {
                attr.value = "A1".to_owned();
            }
            continue;
        }
        if attr.local() == "instr" && editor.is_restoring() && fetches(&attr.value) {
            continue;
        }
        if search == Search::Font && editor.is_restoring() {
            // Neutral since the masked copy: nothing to put back.
            continue;
        }
        editor.edit_one(search, &mut attr.value);
        if attr.local() == "instr" {
            rename_in_code(&mut attr.value, &shared.bookmarks);
        }
    }
}

/// The attributes of `e` and of everything inside it.
fn nested_attributes(e: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) {
    attributes(e, shared, editor);
    for child in e.elements_mut() {
        nested_attributes(child, shared, editor);
    }
}

/// Whether a name that somebody gave to a place of the file holds a value.
/// The engine reads it as words: no space is allowed in such a name.
fn is_telling(name: &str, editor: &mut dyn Editor) -> bool {
    editor.is_sensitive(Search::Known, name) || editor.is_sensitive(Search::Detect, &words(name))
}

/// `Suivi_JeanMartin` as `Suivi Jean Martin`.
fn words(name: &str) -> String {
    let mut words = String::with_capacity(name.len() + 8);
    let mut after_small = false;
    for c in name.chars() {
        if matches!(c, '_' | '.' | '-') {
            words.push(' ');
        } else {
            if after_small && c.is_uppercase() {
                words.push(' ');
            }
            words.push(c);
        }
        after_small = c.is_lowercase();
    }
    words
}

/// Finds the bookmarks to rename: what refers to one may come before it.
pub(crate) fn rename_bookmarks(e: &Element, shared: &mut Shared, editor: &mut dyn Editor) {
    if e.is(Ns::Word, "bookmarkStart") {
        let name = e.attr("name").unwrap_or_default();
        // Those of Word itself start with a line: `_Toc1234`.
        let unseen = !name.starts_with('_') && !shared.bookmarks.contains_key(name);
        if unseen && is_telling(name, editor) {
            let new = format!("Bookmark_{}", shared.bookmarks.len() + 1);
            shared.bookmarks.insert(name.to_owned(), new);
        }
    }
    for child in e.elements() {
        rename_bookmarks(child, shared, editor);
    }
}

/// `REF`, `PAGEREF` and `HYPERLINK \\l` name a bookmark.
fn rename_in_code(code: &mut String, bookmarks: &HashMap<String, String>) {
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(code.len());
    let mut rest = code.as_str();
    while let Some(start) = rest.find(is_name) {
        let (before, word) = rest.split_at(start);
        let (word, after) = word.split_at(word.find(|c| !is_name(c)).unwrap_or(word.len()));
        out.push_str(before);
        out.push_str(bookmarks.get(word).map_or(word, String::as_str));
        rest = after;
    }
    out.push_str(rest);
    if out != *code {
        *code = out;
    }
}

/// Finds the names of ranges that hold a value: they go, with the formulas
/// that use them.
pub(crate) fn drop_names(workbook: &Element, shared: &mut Shared, editor: &mut dyn Editor) {
    let names = workbook.child("definedNames");
    for name in names.into_iter().flat_map(Element::elements) {
        let name = name.attr("name").unwrap_or_default();
        if !name.starts_with("_xlnm") && is_telling(name, editor) {
            shared.renamed.push(name.to_owned());
        }
    }
}

/// How an attribute is searched, `None` for the settings of Office.
pub(crate) fn search(e: &Element, attr: &Attr) -> Option<Search> {
    use Search::{Detect, Known, Person};
    if matches!(attr.ns, Ns::Xmlns | Ns::Relation | Ns::Xml) || attr.value.trim().is_empty() {
        return None;
    }
    let element = e.local();
    if is_font(e, attr) {
        return Some(Search::Font);
    }
    Some(match attr.local() {
        "descr" | "title" | "tooltip" | "alt" | "string" | "displayText" | "caption" | "prompt"
        | "promptTitle" | "error" | "errorTitle" | "display" | "instr" | "uniqueName"
        | "subject" | "label" => Detect,
        "author" | "initials" | "displayName" | "userName" => Person,
        "name" if element == "cmAuthor" => Person,
        "name" if e.ns != Ns::Word && element == "author" => Person,
        "name" if matches!(element, "docPr" | "cNvPr" | "tag" | "sheet" | "cSld") => Detect,
        // Names of typefaces, and the fixed list of built-in styles.
        "name" if matches!(element, "font" | "lsdException") => return None,
        // The other ones come with Excel.
        "name" if element == "cellStyle" && e.attr("builtinId").is_none() => Detect,
        "name" if matches!(element, "tableStyle" | "tableStyleInfo") && is_own(&attr.value) => {
            Detect
        }
        "name" | "styleId" | "anchor" | "location" | "codeName" | "formatCode" | "element"
        | "docLocation" | "styleName" | "tableStyle" | "userDrawn" => Known,
        "val" if e.ns == Ns::Word => match element {
            "alias" | "tag" | "tblCaption" | "tblDescription" | "docVar" | "default"
            | "statusText" | "helpText" | "lvlText" | "docPart" | "description" | "aliases" => {
                Detect
            }
            "name" | "pStyle" | "rStyle" | "tblStyle" | "basedOn" | "next" | "link"
            | "styleLink" | "numStyleLink" | "clickAndTypeStyle" | "defaultTableStyle" => Known,
            _ => return None,
        },
        "val" if matches!(element, "tag" | "smartTagPr" | "attr") => Detect,
        "value" if matches!(element, "listItem") => Detect,
        "lastValue" => Detect,
        _ => return None,
    })
}

/// Whether `attr` names a typeface: Word (`rFonts`, the font table, `sym`),
/// Excel (`font`, `rFont`) and the drawings of all three (`latin`, `ea`, `cs`,
/// `sym`, `buFont` and the fonts of a theme).
fn is_font(e: &Element, attr: &Attr) -> bool {
    let (element, name) = (e.local(), attr.local());
    match e.ns {
        Ns::Word => match element {
            "rFonts" => matches!(name, "ascii" | "hAnsi" | "cs" | "eastAsia"),
            "font" => name == "name",
            "altName" => name == "val",
            "sym" => name == "font",
            _ => false,
        },
        Ns::Sheet => matches!(element, "name" | "rFont") && name == "val",
        Ns::Drawing | Ns::Chart | Ns::Slide => name == "typeface",
        _ => false,
    }
}

/// Whether somebody chose the name of this style for tables.
fn is_own(name: &str) -> bool {
    const OFFICE: [&str; 4] = ["TableStyle", "PivotStyle", "SlicerStyle", "TimeSlicerStyle"];
    !OFFICE.iter().any(|prefix| name.starts_with(prefix))
}

/// The words in a number format: `0 "for Jane"`.
fn number_format(code: &mut String, editor: &mut dyn Editor) {
    let mut parts: Vec<String> = code.split('"').map(str::to_owned).collect();
    let mut changed = false;
    for words in parts.iter_mut().skip(1).step_by(2) {
        changed |= editor.edit_one(Search::Detect, words);
    }
    if changed {
        *code = parts.join("\"");
    }
}

/// Gives a new name to the sheets whose name holds a value.
pub(crate) fn rename_sheets(workbook: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) {
    const MAX_CHARS: usize = 31;
    let Some(sheets) = workbook.child_mut("sheets") else {
        return;
    };
    let mut taken: HashSet<String> = sheets
        .elements()
        .filter_map(|s| s.attr("name"))
        .map(str::to_lowercase)
        .collect();
    for (index, sheet) in sheets.elements_mut().enumerate() {
        let old = sheet.attr("name").unwrap_or_default().to_owned();
        let mut new = old.clone();
        if editor.edit_one(Search::Detect, &mut new) {
            new = new.replace(['\\', '/', '?', '*', '[', ']', ':'], "_");
            let mut number = index + 1;
            while new.chars().count() > MAX_CHARS || taken.contains(&new.to_lowercase()) {
                new = format!("Sheet {number}");
                number += 1;
            }
            taken.insert(new.to_lowercase());
            sheet.set_attr("name", &new);
        }
        shared.sheets.insert(old, new);
    }
}

/// Gives a neutral name to the tables whose name holds a value.
pub(crate) fn rename_table(table: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) {
    let id = table.attr("id").unwrap_or("1").to_owned();
    for key in ["name", "displayName"] {
        let Some(old) = table.attr(key).map(str::to_owned) else {
            continue;
        };
        if is_telling(&old, editor) {
            table.set_attr(key, &format!("Table_{id}"));
            shared.renamed.push(old);
        }
    }
    if let Some(mut comment) = table.attr("comment").map(str::to_owned) {
        if editor.edit_one(Search::Detect, &mut comment) {
            table.set_attr("comment", &comment);
        }
    }
}

// Spreadsheets

fn keep_formula(e: &mut Element, shared: &Shared, editor: &mut dyn Editor) -> bool {
    let mut text = e.text();
    if text.is_empty() {
        return true;
    }
    if editor.is_restoring() && formula::fetches(&text) {
        return false;
    }
    let before = text.clone();
    let keep = formula::edit(&mut text, &shared.sheets, &shared.renamed, editor);
    if keep && text != before {
        e.set_text(&text);
    }
    keep
}

fn cell(c: &mut Element, shared: &mut Shared, editor: &mut dyn Editor) {
    if let Some(f) = c.child_mut("f") {
        if !keep_formula(f, shared, editor) {
            if f.attr("t") == Some("shared") {
                let id = f.attr("si").unwrap_or_default().to_owned();
                shared.lost_formulas.insert(id);
            }
            shared.removed.insert(Removed::Formulas);
            c.retain(|e| e.local() != "f");
        }
    }
    let kind = c.attr("t").unwrap_or("n").to_owned();
    match kind.as_str() {
        "s" | "b" if c.child("v").is_none_or(|v| is_plain_number(&v.text())) => {}
        "e" if c.child("v").is_none_or(|v| is_error(&v.text())) => {}
        "inlineStr" => {
            if let Some(text) = c.child_mut("is") {
                element(text, shared, editor);
            }
        }
        "n" => number(c, shared, editor),
        _ => {
            if let Some(v) = c.child_mut("v") {
                let mut text = v.text();
                if editor.edit_one(Search::Detect, &mut text) {
                    v.set_text(&text);
                    if kind == "d" {
                        c.set_attr("t", "str");
                    }
                }
            }
        }
    }
}

/// `#REF!`, `#N/A`, `#NAME?`
fn is_error(text: &str) -> bool {
    text.len() <= 16
        && text.starts_with('#')
        && text
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b"#/!?_0".contains(&b))
}

/// A date or a long number can be a birth date or a phone number. Once masked
/// the cell holds a text.
fn number(c: &mut Element, shared: &Shared, editor: &mut dyn Editor) {
    let Some(raw) = c.child("v").map(Element::text) else {
        return;
    };
    let style = c.attr("s").and_then(|s| s.parse().ok()).unwrap_or(0);
    let shown = cells::show_number(&raw, style, &shared.styles);
    let is_long =
        shown.bytes().filter(u8::is_ascii_digit).count() >= crate::text::MIN_NUMBER_DIGITS;
    if !is_long || editor.is_restoring() {
        return;
    }
    let mut text = shown;
    if !editor.edit_one(Search::Detect, &mut text) {
        return;
    }
    if c.child("f").is_some() {
        c.set_attr("t", "str");
        if let Some(v) = c.child_mut("v") {
            v.set_text(&text);
        }
        return;
    }
    let mut holder = c.sibling_named("is");
    let mut t = c.sibling_named("t");
    t.set_text(&text);
    holder.children.push(Node::Element(t));
    c.set_attr("t", "inlineStr");
    c.retain(|e| e.local() != "v");
    c.children.push(Node::Element(holder));
}

fn drop_lost_formulas(e: &mut Element, lost: &HashSet<String>) {
    if e.is(Ns::Sheet, "c") {
        e.retain(|f| f.local() != "f" || f.attr("si").is_none_or(|id| !lost.contains(id)));
        return;
    }
    for child in e.elements_mut() {
        drop_lost_formulas(child, lost);
    }
}

/// The header of a printed sheet mixes text with codes such as `&C` or
/// `&"Arial,Bold"`.
fn page_header(e: &mut Element, editor: &mut dyn Editor) {
    let text = e.text();
    // Codes and texts in turn, starting with a text.
    let mut parts = vec![String::new()];
    let mut rest = text.as_str();
    while let Some(at) = rest.find('&') {
        let length = code_length(&rest[at..]);
        if let Some(last) = parts.last_mut() {
            last.push_str(&rest[..at]);
        }
        parts.push(rest[at..at + length].to_owned());
        parts.push(String::new());
        rest = &rest[at + length..];
    }
    if let Some(last) = parts.last_mut() {
        last.push_str(rest);
    }
    let mut pieces = Vec::new();
    for (index, part) in parts.iter_mut().enumerate() {
        if index % 2 == 0 {
            pieces.push(Piece::Text(part));
        } else if matches!(part.as_str(), "&L" | "&C" | "&R") {
            pieces.push(Piece::Gap('\n'));
        }
    }
    if editor.edit(Search::Detect, &mut pieces) {
        let parts: Vec<String> = parts
            .iter()
            .enumerate()
            .map(|(index, part)| match index % 2 {
                // A restored value may hold an ampersand.
                0 => part.replace('&', "&&"),
                _ => part.clone(),
            })
            .collect();
        e.set_text(&parts.concat());
    }
}

/// Bytes taken by the code at the start of `text`, which starts with `&`.
fn code_length(text: &str) -> usize {
    let rest = &text[1..];
    match rest.chars().next() {
        None => 1,
        Some('"') => rest[1..].find('"').map_or(text.len(), |end| end + 3),
        Some('K') => {
            1 + rest
                .bytes()
                .take(7)
                .enumerate()
                .take_while(|(i, b)| *i == 0 || b.is_ascii_hexdigit())
                .count()
        }
        Some(c) if c.is_ascii_digit() => 1 + rest.bytes().take_while(u8::is_ascii_digit).count(),
        Some(c) => 1 + c.len_utf8(),
    }
}
