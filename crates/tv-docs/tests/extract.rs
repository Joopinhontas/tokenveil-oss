//! Reading of the files that `files/make.py` writes, then of hostile ones.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Cursor, Read, Write};
use std::path::Path;

use tv_docs::{extract, DocError, Document, ExtractOptions, Limits, Note};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

fn file(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
    std::fs::read(path.join(name)).unwrap()
}

fn read(name: &str, bytes: &[u8]) -> Result<Document, DocError> {
    extract(name, bytes, &ExtractOptions::default())
}

fn text(name: &str) -> String {
    read(name, &file(name)).unwrap().text()
}

#[test]
fn word_gives_the_body_then_what_surrounds_it() {
    let document = read("contract.docx", &file("contract.docx")).unwrap();
    assert_eq!(
        document.text(),
        "Contract with Zoé Lebrun\n\
         Signed by Zoé Lebrun on Monday.\n\
         Write to the contact\n\
         First point\n\
         Name | Phone\n\
         Max Morel | 01 99 00 12 34\n\
         Inner cell\n\
         Kept\n\
         Last page\n\
         Header of Zoé Lebrun\n\
         Second header\n\
         Footer of Max Morel\n\
         Call Ada Petit first"
    );
}

#[test]
fn what_is_not_read_is_said() {
    let notes = |name: &str, bytes: &[u8]| read(name, bytes).unwrap().notes;
    let here = |name: &str| notes(name, &file(name));
    let pages = Vec::new;
    let pictures = Note::PicturesNotRead { pages: pages() };
    let links = Note::LinksNotRead { pages: pages() };
    let files = Note::FilesNotRead { pages: pages() };
    let word = [pictures.clone(), links.clone(), Note::DeletionsNotRead];
    assert_eq!(here("contract.docx"), word);
    assert_eq!(here("notes.md"), []);
    let others = [links.clone(), Note::FormulasNotRead, Note::PartsNotRead];
    assert_eq!(here("clients.xlsx"), others);
    // The figures of a chart come with a workbook.
    let others = [pictures, links, files.clone()];
    assert_eq!(here("meeting.pptx"), others);
    assert_eq!(here("report.pdf"), [Note::LinksNotRead { pages: vec![1] }]);

    let replace = |name: &str, part: &str, from: &str, to: &str| {
        let file = rewritten(name, |at, bytes| {
            if at != part {
                return bytes;
            }
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.contains(from), "{from} in {part}");
            text.replacen(from, to, 1).into_bytes()
        });
        notes(name, &file)
    };
    let sheet = "xl/worksheets/sheet1.xml";
    let end = "</sheetData>";
    let formula = replace(
        "clients.xlsx",
        sheet,
        end,
        "<row><c><f>A1</f></c></row></sheetData>",
    );
    assert!(formula.contains(&Note::FormulasNotRead), "{formula:?}");
    let header = "</sheetData><headerFooter><oddHeader>Zoé Lebrun</oddHeader></headerFooter>";
    let header = replace("clients.xlsx", sheet, end, header);
    assert!(header.contains(&Note::PartsNotRead), "{header:?}");
    let kind = "relationships/hyperlink\"";
    let embedded = replace(
        "contract.docx",
        "word/_rels/document.xml.rels",
        kind,
        "relationships/attachedTemplate\"",
    );
    assert!(embedded.contains(&files), "{embedded:?}");
}

#[test]
fn excel_gives_every_sheet_hidden_ones_included() {
    assert_eq!(
        text("clients.xlsx"),
        "--- Clients ---\n\
         Name | IBAN | Since | Total\n\
         Zoé Lebrun | FR76 3000 6000 0112 3456 7890 189 | 2026-01-05 | 1250.5\n\
         Max Morel | 33612345678\n\
         Merged note\n\
         Prefers Ada Petit\n\
         Sales chart\n\
         --- Hidden list ---\n\
         Hidden Ada Petit\n\
         --- Very hidden ---\n\
         Very hidden Luc Roux"
    );
}

#[test]
fn powerpoint_gives_slides_notes_and_tables() {
    assert_eq!(
        text("meeting.pptx"),
        "Slide 1\n\
         Meeting with Zoé Lebrun\n\
         First bullet\n\
         Second bullet\n\
         Linked text\n\
         Inside a group\n\
         Tell Max Morel\n\
         Slide 2\n\
         Figures\n\
         Name | City\n\
         Ada Petit | Lyon\n\
         Visits, North, South\n\
         Slide 3\n\
         On a hidden slide"
    );
}

#[test]
fn pdf_gives_text_or_says_why_not() {
    let report = text("report.pdf");
    assert!(report.starts_with("Header of Zoé Lebrun\nPage 1\nReport for Max Morel\n"));
    assert_eq!(report.matches("the effective office file.").count(), 12);
    assert!(
        report.ends_with("Name\tPhone\nAda Petit 01 99 00 12 34"),
        "{report}"
    );

    let refused = |name: &str| read(name, &file(name)).unwrap_err();
    assert_eq!(refused("locked.pdf"), DocError::Protected);
    // Either way, a picture never passes for an empty page.
    let scan = refused("scan.pdf");
    assert!(
        matches!(scan, DocError::OcrMissing { .. } | DocError::Empty),
        "{scan:?}"
    );
}

#[test]
fn plain_files_keep_their_text_whatever_their_encoding() {
    assert_eq!(text("notes.md").as_bytes(), file("notes.md"));
    assert_eq!(
        text("export.csv"),
        "Nom;Ville\r\n\"Lebrun, Zoé\";Évry\r\nMax Morel;Lyon\r\n"
    );
    let damaged = read("a.txt", b"a\0b").unwrap_err();
    assert!(matches!(damaged, DocError::Damaged(_)));
    assert_eq!(read("a.txt", b" \n").unwrap_err(), DocError::Empty);
}

/// The same Office file, with each part passed through `change`.
fn rewritten(name: &str, change: impl Fn(&str, Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let mut source = ZipArchive::new(Cursor::new(file(name))).unwrap();
    let mut copy = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..source.len() {
        let mut part = source.by_index(index).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        copy.start_file(name.as_str(), SimpleFileOptions::default())
            .unwrap();
        copy.write_all(&change(&name, bytes)).unwrap();
    }
    copy.finish().unwrap().into_inner()
}

#[test]
fn hostile_office_files_are_refused() {
    let bomb = rewritten("contract.docx", |name, bytes| match name {
        "word/styles.xml" => vec![b' '; 11 * 1024 * 1024],
        _ => bytes,
    });
    assert!(bomb.len() < 1024 * 1024);
    let options = ExtractOptions {
        limits: Limits {
            unpacked_bytes: 10 * 1024 * 1024,
            ..Limits::default()
        },
        ..ExtractOptions::default()
    };
    let refused = extract("bomb.docx", &bomb, &options).unwrap_err();
    assert!(matches!(refused, DocError::Limit(_)), "{refused:?}");

    let entity = rewritten("contract.docx", |name, bytes| match name {
        "word/document.xml" => {
            let text = String::from_utf8(bytes).unwrap();
            let doctype = "<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///etc/hostname\">]><w:document";
            text.replacen("<w:document", doctype, 1).into_bytes()
        }
        _ => bytes,
    });
    let refused = read("entity.docx", &entity).unwrap_err();
    assert!(matches!(refused, DocError::Damaged(_)), "{refused:?}");

    let deep = rewritten("contract.docx", |name, bytes| match name {
        "word/document.xml" => {
            let text = String::from_utf8(bytes).unwrap();
            let open = format!("<w:body>{}", "<w:sdt>".repeat(100_000));
            text.replacen("<w:body>", &open, 1).into_bytes()
        }
        _ => bytes,
    });
    let refused = read("deep.docx", &deep).unwrap_err();
    assert!(matches!(refused, DocError::Limit(_)), "{refused:?}");

    let macros = rewritten("contract.docx", |name, bytes| match name {
        "[Content_Types].xml" => {
            let text = String::from_utf8(bytes).unwrap();
            let plain = "officedocument.wordprocessingml.document.main+xml";
            assert!(text.contains(plain));
            let text = text.replace("vnd.openxmlformats-", "vnd.ms-word.document.macroEnabled.");
            text.into_bytes()
        }
        _ => bytes,
    });
    assert!(read("macros.docx", &macros).is_err());
}

#[test]
fn a_damaged_or_renamed_file_is_an_error_and_not_a_crash() {
    for name in [
        "contract.docx",
        "clients.xlsx",
        "meeting.pptx",
        "report.pdf",
    ] {
        let whole = file(name);
        for part in 1..8 {
            let cut = &whole[..whole.len() * part / 8];
            // A PDF can be read without its index, when nothing else is lost.
            if let Ok(read) = read(name, cut) {
                assert_eq!(read.text(), text(name), "{name} {part}/8");
            }
            let mut flipped = whole.clone();
            let at = whole.len() * part / 8;
            flipped[at..at + 16].fill(0xff);
            // Some bytes do not matter: only a crash is a failure.
            let _ = read(name, &flipped);
        }
    }
    for (name, real) in [
        ("a.xlsx", "contract.docx"),
        ("a.docx", "report.pdf"),
        ("a.pdf", "contract.docx"),
        ("a.txt", "contract.docx"),
    ] {
        assert!(read(name, &file(real)).is_err(), "{real} as {name}");
    }
    assert_eq!(read("a.docm", b"x").unwrap_err(), DocError::Macros);
    assert_eq!(read("a.exe", b"x").unwrap_err(), DocError::Unsupported);
    assert_eq!(
        read("noextension", b"x").unwrap_err(),
        DocError::Unsupported
    );
}

#[test]
fn limits_are_refusals() {
    let with = |limits| ExtractOptions {
        limits,
        ..ExtractOptions::default()
    };
    let small = with(Limits {
        file_bytes: 1000,
        ..Limits::default()
    });
    let refused = extract("report.pdf", &file("report.pdf"), &small).unwrap_err();
    assert!(matches!(refused, DocError::TooLarge { .. }));
    let short = with(Limits {
        text_bytes: 50,
        ..Limits::default()
    });
    let refused = extract("contract.docx", &file("contract.docx"), &short).unwrap_err();
    assert!(matches!(refused, DocError::Limit(_)));
}
