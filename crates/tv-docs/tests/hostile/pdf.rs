//! Hostile PDF files, written by hand.

use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// Objects numbered from 1. The first one is the catalogue.
fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut file = b"%PDF-1.7\n".to_vec();
    let mut places = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        places.push(file.len());
        file.extend(format!("{} 0 obj\n", index + 1).bytes());
        file.extend(object);
        file.extend(b"\nendobj\n");
    }
    let start = file.len();
    file.extend(format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1).bytes());
    for place in places {
        file.extend(format!("{place:010} 00000 n \n").bytes());
    }
    let size = objects.len() + 1;
    file.extend(format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF").bytes());
    file
}

fn stream(dict: &str, content: &[u8]) -> Vec<u8> {
    let mut object = format!("<<{dict}/Length {}>>\nstream\n", content.len()).into_bytes();
    object.extend(content);
    object.extend(b"\nendstream");
    object
}

/// One page with this box, content and further objects from number 5.
fn page(media: &str, resources: &str, content: Vec<u8>, more: &[Vec<u8>]) -> Vec<u8> {
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[{media}]/Contents 4 0 R/Resources<<{resources}>>>>"
        )
        .into_bytes(),
        content,
    ];
    objects.extend_from_slice(more);
    pdf(&objects)
}

/// Compressed as in a PDF, with the help of an archive.
fn deflated(content: &[u8]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("a", SimpleFileOptions::default()).unwrap();
    zip.write_all(content).unwrap();
    let archive = zip.finish().unwrap().into_inner();
    let mut archive = ZipArchive::new(Cursor::new(archive)).unwrap();
    let mut packed = vec![0x78, 0x9c];
    let mut entry = archive.by_index_raw(0).unwrap();
    entry.read_to_end(&mut packed).unwrap();
    packed
}

const A4: &str = "0 0 595 842";
const FONT: &str = "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>";

pub fn refused() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let nothing = || stream("", b"");
    let text = |text: &str| stream("", format!("BT /F 9 Tf 50 50 Td ({text}) Tj ET").as_bytes());
    let whole = page(A4, FONT, text("Zoe Lebrun"), &[]);
    let raw = |list: &[&str]| -> Vec<u8> {
        pdf(&list
            .iter()
            .map(|o| o.as_bytes().to_vec())
            .collect::<Vec<_>>())
    };
    vec![
        ("pages in a loop", "a.pdf", raw(&[
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[2 0 R 3 0 R]/Count 9/Parent 3 0 R>>",
            "<</Type/Pages/Kids[2 0 R 2 0 R]/Count 9/Parent 2 0 R>>",
        ])),
        ("too many pages", "a.pdf", raw(&[
            "<</Type/Catalog/Pages 2 0 R>>",
            &format!("<</Type/Pages/Kids[{}]/Count 5000>>", "3 0 R ".repeat(5000)),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]>>",
        ])),
        ("a reference to itself", "a.pdf", raw(&["1 0 R", "2 0 R"])),
        ("a form that draws itself", "a.pdf", page(A4, "/XObject<</X 5 0 R>>", stream("", b"/X Do"), &[
            stream(
                "/Type/XObject/Subtype/Form/BBox[0 0 9 9]/Resources<</XObject<</X 5 0 R>>>>",
                b"/X Do /X Do /X Do",
            ),
        ])),
        ("an endless page", "a.pdf", page("-1e38 -1e38 1e38 1e38", FONT, text("a"), &[])),
        ("a page without surface", "a.pdf", page("0 0 0 0", FONT, nothing(), &[])),
        ("deep arrays", "a.pdf", page(A4, FONT, stream("", &b"[".repeat(5_000_000)), &[])),
        ("deep arrays in an object", "a.pdf", page(A4, &format!("/X {}", "[".repeat(3_000_000)), nothing(), &[])),
        ("a packed stream", "a.pdf", page(A4, FONT, stream(
            "/Filter[/FlateDecode/RunLengthDecode]",
            // Two bytes for 128, 20 million times.
            &deflated(&[129, b' '].repeat(20_000_000)),
        ), &[])),
        ("cut in the middle", "a.pdf", whole[..whole.len() / 2].to_vec()),
        ("an index that points to itself", "a.pdf",
            b"%PDF-1.7\nxref\n0 1\n0000000000 65535 f \ntrailer\n<</Size 1/Prev 9/Root 1 0 R>>\nstartxref\n9\n%%EOF".to_vec()),
        ("a PDF as a Word file", "a.docx", whole),
    ]
}

/// Files that are heavy to read without being wrong.
pub fn heavy() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    vec![("many comments", "a.pdf", {
        let notes: String = (0..100_000)
            .map(|i| format!("<</Contents(note {i})>>"))
            .collect();
        pdf(&[
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            format!("<</Type/Page/Parent 2 0 R/MediaBox[{A4}]/Annots[{notes}]>>").into_bytes(),
        ])
    })]
}

/// A file that nothing but the clock can stop.
pub fn endless() -> (&'static str, &'static str, Vec<u8>) {
    ("forms that multiply", "a.pdf", {
        let forms: Vec<Vec<u8>> = (6..46).map(|next| stream(
            &format!("/Type/XObject/Subtype/Form/BBox[0 0 9 9]/Resources<</XObject<</X {next} 0 R>>>>"),
            &b"/X Do ".repeat(20),
        )).collect();
        page(A4, "/XObject<</X 5 0 R>>", stream("", b"/X Do"), &forms)
    })
}
