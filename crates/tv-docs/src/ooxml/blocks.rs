//! The readable content of an Office file, in reading order.

use std::collections::{HashMap, HashSet};

use super::cells::{self, Styles};
use super::package::{Package, Part};
use crate::limits::Deadline;
use crate::xml::{Element, Ns};
use crate::{Block, DocError};

pub(super) fn read(package: &Package, deadline: Deadline) -> Result<Vec<Block>, DocError> {
    let (Some(main), Some(root)) = (package.main(), package.xml(&package.main)) else {
        return Ok(Vec::new());
    };
    match root.ns {
        Ns::Word => word(package, main, root, deadline),
        Ns::Sheet => workbook(package, main, root, deadline),
        _ => slides(package, main, root, deadline),
    }
}

/// Parts linked from `part` with one of these kinds, in the order of `kinds`.
fn linked<'p>(package: &'p Package, part: &'p Part, kinds: &[&str]) -> Vec<&'p Element> {
    kinds
        .iter()
        .flat_map(|kind| {
            part.relations
                .iter()
                .filter(move |r| r.kind() == *kind)
                .filter_map(|r| package.xml(r.part()?))
        })
        .collect()
}

// Word

fn word(
    package: &Package,
    main: &Part,
    root: &Element,
    deadline: Deadline,
) -> Result<Vec<Block>, DocError> {
    let levels = heading_levels(linked(package, main, &["styles"]).first().copied());
    let mut blocks = Vec::new();
    flow(root, &levels, &mut blocks);
    deadline.check()?;
    let others = [
        "header",
        "footer",
        "footnotes",
        "endnotes",
        "comments",
        "chart",
        "diagramData",
    ];
    let mut known = HashSet::new();
    for part in linked(package, main, &others) {
        let start = blocks.len();
        flow(part, &levels, &mut blocks);
        if part.ns == Ns::Chart {
            chart(part, &mut blocks);
        }
        // The same header is often stored for each section.
        if !known.insert(blocks[start..].to_vec()) {
            blocks.truncate(start);
        }
        deadline.check()?;
    }
    Ok(blocks)
}

/// Heading level of each paragraph style.
fn heading_levels(styles: Option<&Element>) -> HashMap<String, u8> {
    styles
        .into_iter()
        .flat_map(Element::elements)
        .filter(|e| e.local() == "style")
        .filter_map(|style| {
            let name = style.child("name")?.attr("val")?.to_lowercase();
            let level = match name.strip_prefix("heading ") {
                Some(number) => number.parse().ok()?,
                None if name == "title" => 1,
                None => return None,
            };
            Some((style.attr("styleId")?.to_owned(), level))
        })
        .collect()
}

fn flow(e: &Element, levels: &HashMap<String, u8>, blocks: &mut Vec<Block>) {
    for child in e.elements() {
        match (child.ns, child.local()) {
            (Ns::Word | Ns::Drawing, "p") => {
                let style = child
                    .child("pPr")
                    .and_then(|p| p.child("pStyle"))
                    .and_then(|s| s.attr("val"));
                let text = paragraph(child);
                if !text.trim().is_empty() {
                    let text = text.trim_end().to_owned();
                    blocks.push(match style.and_then(|s| levels.get(s)) {
                        Some(level) => Block::Heading {
                            level: (*level).clamp(1, 6),
                            text,
                        },
                        None => Block::Paragraph { text },
                    });
                }
                boxes(child, levels, blocks);
            }
            (Ns::Word | Ns::Drawing, "tbl") => {
                let rows = rows(child);
                if !rows.is_empty() {
                    blocks.push(Block::Table { name: None, rows });
                }
            }
            (_, "del" | "moveFrom" | "Fallback") => {}
            _ => flow(child, levels, blocks),
        }
    }
}

/// Text boxes anchored in a paragraph.
fn boxes(e: &Element, levels: &HashMap<String, u8>, blocks: &mut Vec<Block>) {
    for child in e.elements() {
        match child.local() {
            "txbxContent" | "txBody" => flow(child, levels, blocks),
            "Fallback" => {}
            _ => boxes(child, levels, blocks),
        }
    }
}

/// Text of a paragraph as it stands once tracked changes are accepted.
fn paragraph(p: &Element) -> String {
    fn walk(e: &Element, text: &mut String) {
        for child in e.elements() {
            match child.local() {
                "t" => text.push_str(&child.text()),
                "tab" | "ptab" => text.push('\t'),
                "br" | "cr" => text.push('\n'),
                "noBreakHyphen" => text.push('-'),
                "del" | "moveFrom" | "txbxContent" | "txBody" | "pPr" | "rt" | "Fallback" => {}
                _ => walk(child, text),
            }
        }
    }
    let mut text = String::new();
    walk(p, &mut text);
    text
}

/// All the paragraphs under `e`, one by line.
fn lines(e: &Element) -> String {
    fn walk(e: &Element, lines: &mut Vec<String>) {
        for child in e.elements() {
            match child.local() {
                "p" => {
                    let text = paragraph(child);
                    if !text.trim().is_empty() {
                        lines.push(text.trim().to_owned());
                    }
                }
                "del" | "Fallback" => {}
                _ => walk(child, lines),
            }
        }
    }
    let mut lines = Vec::new();
    walk(e, &mut lines);
    lines.join("\n")
}

fn rows(table: &Element) -> Vec<Vec<String>> {
    fn find<'e>(e: &'e Element, name: &str, found: &mut Vec<&'e Element>) {
        for child in e.elements() {
            match child.local() {
                local if local == name => found.push(child),
                // Rows and cells can sit in content controls.
                "tbl" | "p" => {}
                _ => find(child, name, found),
            }
        }
    }
    let mut rows = Vec::new();
    find(table, "tr", &mut rows);
    rows.iter()
        .map(|row| {
            let mut cells = Vec::new();
            find(row, "tc", &mut cells);
            cells.iter().map(|cell| lines(cell)).collect()
        })
        .filter(|row: &Vec<String>| row.iter().any(|cell| !cell.is_empty()))
        .collect()
}

/// Names and labels of a chart. Its numbers come from a table.
fn chart(e: &Element, blocks: &mut Vec<Block>) {
    fn walk(e: &Element, known: &mut HashSet<String>, labels: &mut Vec<String>) {
        for child in e.elements() {
            if child.local() == "strCache" {
                for point in child.elements().filter_map(|p| p.child("v")) {
                    let text = point.text();
                    if !text.trim().is_empty() && known.insert(text.clone()) {
                        labels.push(text);
                    }
                }
            } else {
                walk(child, known, labels);
            }
        }
    }
    let mut labels = Vec::new();
    walk(e, &mut HashSet::new(), &mut labels);
    if !labels.is_empty() {
        let text = labels.join(", ");
        blocks.push(Block::Paragraph { text });
    }
}

// Excel

fn workbook(
    package: &Package,
    main: &Part,
    root: &Element,
    deadline: Deadline,
) -> Result<Vec<Block>, DocError> {
    let styles = linked(package, main, &["styles"]);
    let styles = Styles::read(Some(root), styles.first().copied());
    let strings = linked(package, main, &["sharedStrings"]);
    let strings = cells::shared_strings(strings.first().copied());
    let mut blocks = Vec::new();
    let targets = main.targets();
    let sheets = root.child("sheets").into_iter().flat_map(Element::elements);
    for sheet in sheets {
        deadline.check()?;
        let part = sheet
            .relation("id")
            .and_then(|id| targets.get(id))
            .and_then(|name| package.parts.get(*name));
        let Some((part, root)) = part.and_then(|part| Some((part, part.xml()?))) else {
            continue;
        };
        let name = sheet.attr("name").unwrap_or_default().to_owned();
        let rows = grid(root, &strings, &styles);
        let mut notes = Vec::new();
        for comments in linked(package, part, &["comments", "threadedComment"]) {
            comment_texts(comments, &mut notes);
        }
        for drawing in part.relations.iter().filter(|r| r.kind() == "drawing") {
            let drawing = drawing.part().and_then(|d| package.parts.get(d));
            if let Some((drawing, shapes)) = drawing.and_then(|d| Some((d, d.xml()?))) {
                flow(shapes, &Default::default(), &mut notes);
                for part in linked(package, drawing, &["chart"]) {
                    flow(part, &Default::default(), &mut notes);
                    chart(part, &mut notes);
                }
            }
        }
        if rows.is_empty() && notes.is_empty() {
            continue;
        }
        let name = Some(name);
        blocks.push(Block::Table { name, rows });
        blocks.extend(notes);
    }
    Ok(blocks)
}

fn grid(sheet: &Element, strings: &[String], styles: &Styles) -> Vec<Vec<String>> {
    // Enough to read a table, and a guard against one cell at the far right
    // of every row.
    const MAX_EMPTY_CELLS: usize = 50;
    let rows = sheet
        .child("sheetData")
        .into_iter()
        .flat_map(Element::elements);
    rows.filter_map(|row| {
        let mut texts: Vec<String> = Vec::new();
        for cell in row.elements().filter(|c| c.local() == "c") {
            let text = cells::show(cell, strings, styles);
            if text.trim().is_empty() {
                continue;
            }
            let column = cell.attr("r").and_then(cells::column);
            let missing = column.map_or(0, |c| c.saturating_sub(texts.len()));
            texts.extend(std::iter::repeat_n(
                String::new(),
                missing.min(MAX_EMPTY_CELLS),
            ));
            texts.push(text.trim().to_owned());
        }
        (!texts.is_empty()).then_some(texts)
    })
    .collect()
}

fn comment_texts(e: &Element, blocks: &mut Vec<Block>) {
    for child in e.elements() {
        if child.local() == "text" {
            let text = match cells::rich_text(child) {
                rich if rich.is_empty() => child.text(),
                rich => rich,
            };
            if !text.trim().is_empty() {
                let text = text.trim().to_owned();
                blocks.push(Block::Paragraph { text });
            }
        } else {
            comment_texts(child, blocks);
        }
    }
}

// PowerPoint

fn slides(
    package: &Package,
    main: &Part,
    root: &Element,
    deadline: Deadline,
) -> Result<Vec<Block>, DocError> {
    let mut blocks = Vec::new();
    let ids = root
        .child("sldIdLst")
        .into_iter()
        .flat_map(Element::elements)
        .filter_map(|slide| slide.relation("id"));
    let targets = main.targets();
    for (index, id) in ids.enumerate() {
        deadline.check()?;
        let Some(slide) = targets.get(id).and_then(|name| package.parts.get(*name)) else {
            continue;
        };
        blocks.push(Block::Heading {
            level: 2,
            text: format!("Slide {}", index + 1),
        });
        for part in slide.xml().into_iter().chain(linked(
            package,
            slide,
            &["diagramData", "chart", "notesSlide", "comments"],
        )) {
            flow(part, &Default::default(), &mut blocks);
            if part.ns == Ns::Chart {
                chart(part, &mut blocks);
            }
            comment_texts(part, &mut blocks);
        }
    }
    Ok(blocks)
}
