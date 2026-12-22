//! Hostile Office files: small on disk, costly or misleading once opened.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const OOXML: &str = "http://schemas.openxmlformats.org";
const OPEN: &str = "application/vnd.openxmlformats-officedocument";

/// Parts of an archive, in order.
#[derive(Clone)]
pub struct Office(Vec<(String, Vec<u8>)>);

impl Office {
    fn new(main: &str, kind: &str) -> Self {
        let mut file = Self(Vec::new());
        let types = format!(
            "<Types xmlns=\"{OOXML}/package/2006/content-types\">\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Override PartName=\"/{main}\" ContentType=\"{OPEN}.{kind}.main+xml\"/></Types>"
        );
        file.put("[Content_Types].xml", types);
        file.put(
            "_rels/.rels",
            relations(&relation("m", "officeDocument", main)),
        );
        file
    }

    /// A Word file with this body.
    pub fn word(body: &str) -> Self {
        let mut file = Self::new("word/document.xml", "wordprocessingml.document");
        file.put("word/document.xml", word_part("document", body));
        file
    }

    /// An Excel file with these rows, and one sheet.
    pub fn excel(rows: &str) -> Self {
        let mut file = Self::new("xl/workbook.xml", "spreadsheetml.sheet");
        file.put(
            "xl/workbook.xml",
            format!(
                "<workbook xmlns=\"{OOXML}/spreadsheetml/2006/main\" \
                 xmlns:r=\"{OOXML}/officeDocument/2006/relationships\">\
                 <sheets><sheet name=\"S\" r:id=\"s\"/></sheets></workbook>"
            ),
        );
        file.put(
            "xl/_rels/workbook.xml.rels",
            relations(
                &(relation("s", "worksheet", "s.xml") + &relation("t", "sharedStrings", "t.xml")),
            ),
        );
        file.put(
            "xl/s.xml",
            sheet_part("worksheet", &format!("<sheetData>{rows}</sheetData>")),
        );
        file.put("xl/t.xml", sheet_part("sst", ""));
        file
    }

    /// A PowerPoint file where one slide is shown `times` times.
    pub fn slides(slide: &str, times: usize) -> Self {
        let mut file = Self::new("ppt/p.xml", "presentationml.presentation");
        let head = format!(
            "xmlns=\"{OOXML}/presentationml/2006/main\" xmlns:a=\"{OOXML}/drawingml/2006/main\" \
             xmlns:r=\"{OOXML}/officeDocument/2006/relationships\""
        );
        let ids = "<sldId r:id=\"s\"/>".repeat(times);
        file.put(
            "ppt/p.xml",
            format!("<presentation {head}><sldIdLst>{ids}</sldIdLst></presentation>"),
        );
        file.put(
            "ppt/_rels/p.xml.rels",
            relations(&relation("s", "slide", "s.xml")),
        );
        file.put("ppt/s.xml", format!("<sld {head}>{slide}</sld>"));
        file
    }

    /// Adds a part, or replaces the one of this name.
    pub fn put(&mut self, name: &str, content: impl Into<Vec<u8>>) -> &mut Self {
        let content = content.into();
        match self.0.iter_mut().find(|(known, _)| known == name) {
            Some((_, old)) => *old = content,
            None => self.0.push((name.to_owned(), content)),
        }
        self
    }

    pub fn zip(&self) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in &self.0 {
            zip.start_file(name.as_str(), SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
}

pub fn word_part(root: &str, body: &str) -> String {
    format!(
        "<w:{root} xmlns:w=\"{OOXML}/wordprocessingml/2006/main\" \
         xmlns:r=\"{OOXML}/officeDocument/2006/relationships\">{body}</w:{root}>"
    )
}

pub fn sheet_part(root: &str, body: &str) -> String {
    format!("<{root} xmlns=\"{OOXML}/spreadsheetml/2006/main\">{body}</{root}>")
}

pub fn paragraph(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

pub fn relation(id: &str, kind: &str, target: &str) -> String {
    format!(
        "<Relationship Id=\"{id}\" Type=\"{OOXML}/officeDocument/2006/relationships/{kind}\" \
         Target=\"{target}\"/>"
    )
}

pub fn relations(list: &str) -> String {
    format!("<Relationships xmlns=\"{OOXML}/package/2006/relationships\">{list}</Relationships>")
}

/// Files that must all be refused.
pub fn refused() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    const MIB: usize = 1024 * 1024;
    let plain = Office::word(&paragraph("Zoé Lebrun"));
    let with = |name: &str, content: Vec<u8>| plain.clone().put(name, content).zip();
    let mut files = vec![
        (
            "bomb in one part",
            "a.docx",
            with("word/x.xml", vec![b' '; 201 * MIB]),
        ),
        (
            "bomb of text",
            "a.docx",
            Office::word(&paragraph(&"a ".repeat(60 * MIB))).zip(),
        ),
        ("text in many cells", "a.xlsx", {
            let cells = "<c t=\"s\"><v>0</v></c>".repeat(100);
            let mut file = Office::excel(&format!("<row>{cells}</row>").repeat(1000));
            let long = format!("<si><t>{}</t></si>", "a".repeat(MIB));
            file.put("xl/t.xml", sheet_part("sst", &long)).zip()
        }),
        ("the same slide again", "a.pptx", {
            let text = format!("<a:p><a:r><a:t>{}</a:t></a:r></a:p>", "a".repeat(MIB));
            Office::slides(&text, 100_000).zip()
        }),
        (
            "too many elements",
            "a.docx",
            Office::word(&"<w:p/>".repeat(6_100_000)).zip(),
        ),
        ("too many attributes", "a.docx", {
            let many: String = (0..500_000).map(|i| format!(" a{i}=\"\"")).collect();
            Office::word(&format!("<w:p{many}/>")).zip()
        }),
        ("too many namespaces", "a.docx", {
            let spaces = |from: usize| -> String {
                (from..from + 900)
                    .map(|i| format!(" xmlns:a{i}=\"u\""))
                    .collect()
            };
            let open: String = (0..150)
                .map(|i| format!("<x{}>", spaces(i * 900)))
                .collect();
            let close = "</x>".repeat(150);
            let body = format!("{open}{}{close}", "<b:p/>".repeat(1_000_000));
            Office::word(&body).zip()
        }),
    ];
    files.push(("too many parts", "a.docx", {
        let mut file = plain.clone();
        file.0
            .extend((0..5_000).map(|i| (format!("word/{i}.xml"), Vec::new())));
        file.zip()
    }));
    for name in [
        "../a.xml",
        "word/../../a.xml",
        "/etc/a.xml",
        "C:\\a.xml",
        "..\\a.xml",
        "word//a.xml",
    ] {
        files.push((
            "a name that leaves the file",
            "a.docx",
            with(name, b"<a/>".to_vec()),
        ));
    }
    let outside = relations(&relation("x", "header", "../../../etc/passwd"));
    files.push((
        "a link that leaves the file",
        "a.docx",
        with("word/_rels/document.xml.rels", outside.into()),
    ));
    for part in ["word/document.xml", "_rels/.rels", "[Content_Types].xml"] {
        let mut file = plain.clone();
        for (name, content) in &mut file.0 {
            if name == part {
                let head =
                    b"<!DOCTYPE a [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;\">]>";
                content.splice(0..0, head.iter().copied());
            }
        }
        files.push(("a document type", "a.docx", file.zip()));
    }
    let wide = "\u{feff}<!DOCTYPE a [<!ENTITY a \"b\">]><a/>".encode_utf16();
    let wide: Vec<u8> = wide.flat_map(u16::to_le_bytes).collect();
    files.push((
        "a document type in UTF-16",
        "a.docx",
        with("word/document.xml", wide),
    ));
    files.push((
        "an unknown entity",
        "a.docx",
        Office::word(&paragraph("&secret;")).zip(),
    ));
    files.push((
        "deep nesting",
        "a.docx",
        Office::word(&"<w:sdt>".repeat(1_000_000)).zip(),
    ));
    let whole = plain.zip();
    files.push((
        "cut in the middle",
        "a.docx",
        whole[..whole.len() / 2].to_vec(),
    ));
    files.push((
        "only the mark of an archive",
        "a.docx",
        b"PK\x05\x06".to_vec(),
    ));
    files.push(("a forged number of parts", "a.docx", {
        let mut end = vec![0xff; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[20..].fill(0);
        end
    }));
    files.push((
        "the old format, or encrypted",
        "a.xlsx",
        b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".repeat(64),
    ));
    files.push(("an encrypted part", "a.docx", {
        let mut file = whole.clone();
        for at in 0..file.len() - 10 {
            match &file[at..at + 4] {
                b"PK\x03\x04" => file[at + 6] |= 1,
                b"PK\x01\x02" => file[at + 8] |= 1,
                _ => {}
            }
        }
        file
    }));
    files.push(("another Office format", "a.xlsx", whole.clone()));
    files.push(("an Office file as a PDF", "a.pdf", whole.clone()));
    files.push(("an Office file as a text", "a.txt", whole));
    files
}

/// Files that are heavy to read without being wrong: an answer is enough.
pub fn heavy() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let wide = |wide: usize, long: usize| {
        let cell = "<c><v>1</v></c>";
        let row = format!("<row>{cell}</row>").repeat(long);
        Office::excel(&format!("{row}<row>{}</row>", cell.repeat(wide))).zip()
    };
    let labels: String = (0..150_000)
        .map(|i| format!("<c:pt><c:v>{i}</c:v></c:pt>"))
        .collect();
    let chart = format!(
        "<c:chartSpace xmlns:c=\"{OOXML}/drawingml/2006/chart\"><c:strCache>{labels}</c:strCache></c:chartSpace>"
    );
    let mut charted = Office::word(&paragraph("a"));
    charted.put(
        "word/_rels/document.xml.rels",
        relations(&relation("c", "chart", "c.xml")),
    );
    charted.put("word/c.xml", chart);
    let mut headed = Office::word(&paragraph("a").repeat(200_000));
    let body = word_part("hdr", &(paragraph("a").repeat(100) + &paragraph("b")));
    let mut links = String::new();
    for i in 0..2_000 {
        headed.put(&format!("word/h{i}.xml"), body.clone());
        links += &relation(&format!("h{i}"), "header", &format!("h{i}.xml"));
    }
    headed.put("word/_rels/document.xml.rels", relations(&links));
    let mut linked = Office::word(&paragraph("a"));
    let links: String = (0..300_000)
        .map(|i| relation(&format!("h{i}"), "header", "h.xml"))
        .collect();
    linked.put("word/_rels/document.xml.rels", relations(&links));
    linked.put("word/h.xml", word_part("hdr", &paragraph("b")));
    vec![
        ("one wide row under many", "a.xlsx", wide(150_000, 150_000)),
        ("many labels", "a.docx", charted.zip()),
        ("many headers", "a.docx", headed.zip()),
        ("many links", "a.docx", linked.zip()),
    ]
}
