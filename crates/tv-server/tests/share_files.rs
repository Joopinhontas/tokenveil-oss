//! Files masked for an AI that is used elsewhere, through the routes. This
//! program is also the reader it starts, so it has no test harness.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
#[allow(dead_code)]
#[path = "../../tv-docs/tests/hostile/office.rs"]
mod office;

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use base64::prelude::{Engine as _, BASE64_STANDARD};
use common::{App, Client};
use office::{paragraph, word_part, Office};
use serde_json::{json, Value};
use tv_core::{DetectOptions, Engine, EngineError, EntityType, Span};
use tv_server::{run_worker, Worker};

const READ: &str = "read-document";
#[cfg(target_os = "linux")]
const LOOSE: &str = "read-without-landlock";
const MASK: &str = "/api/mapping-share/file";
const RESTORE: &str = "/api/mapping-share/restore-file";

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some(READ) => return run_worker(),
        #[cfg(target_os = "linux")]
        Some(LOOSE) => {
            forget_landlock();
            return run_worker();
        }
        _ => {}
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    macro_rules! run {
        ($($test:ident),*) => {$(
            runtime.block_on($test());
            println!("test {} ... ok", stringify!($test));
        )*};
    }
    run!(
        no_name_is_left_in_any_part_of_a_copy,
        a_text_and_a_file_share_their_tokens,
        the_history_shows_the_file_and_the_disk_does_not,
        what_the_ai_changed_is_said,
        a_code_opens_a_file_for_whoever_holds_it,
        a_copy_that_cannot_be_safe_is_refused,
        a_pdf_gives_its_masked_text
    );
    #[cfg(target_os = "linux")]
    run!(copies_need_a_confined_reader);
    ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
fn forget_landlock() {
    let filter = seccompiler::SeccompFilter::new(
        [(libc::SYS_landlock_create_ruleset, Vec::new())].into(),
        seccompiler::SeccompAction::Allow,
        seccompiler::SeccompAction::Errno(libc::ENOSYS as u32),
        std::env::consts::ARCH.try_into().unwrap(),
    );
    let program: seccompiler::BpfProgram = filter.unwrap().try_into().unwrap();
    seccompiler::apply_filter(&program).unwrap();
}

fn app() -> App {
    App::with_reader(Worker::this_program(READ).unwrap())
}

fn samples() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tv-docs/tests/files/office")
}

fn decoded(answer: &Value) -> Vec<u8> {
    BASE64_STANDARD
        .decode(answer["file"].as_str().unwrap())
        .unwrap()
}

/// Finds the names of the manifest, however their words are joined.
struct Names(Vec<String>);

impl Engine for Names {
    fn version(&self) -> &str {
        "names"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        let mut spans = Vec::new();
        for name in &self.0 {
            spans.extend(
                text.match_indices(name.as_str())
                    .map(|(start, found)| Span {
                        start,
                        end: start + found.len(),
                        entity: EntityType::new("PERSON").unwrap(),
                        score: 1.0,
                    }),
            );
        }
        Ok(spans)
    }
}

/// What a part of an archive says: its bytes as text, without its tags, and
/// both without the escapes of XML and of addresses.
fn readings(bytes: &[u8]) -> [String; 4] {
    let raw = if bytes.starts_with(&[0xff, 0xfe]) {
        let units = bytes[2..].as_chunks().0.iter();
        String::from_utf16_lossy(&Vec::from_iter(units.map(|unit| u16::from_le_bytes(*unit))))
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let mut bare = String::new();
    let mut inside = false;
    for c in raw.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => bare.push(c),
            _ => {}
        }
    }
    let clear = |text: &str| {
        let mut out = Vec::new();
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let reference = rest.strip_prefix("&#").and_then(|r| r.split_once(';'));
            let number = reference.and_then(|(number, _)| match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            });
            let byte = rest.strip_prefix('%').and_then(|r| r.get(..2));
            let byte = byte.and_then(|hex| u8::from_str_radix(hex, 16).ok());
            if let (Some(number), Some((_, after))) = (number, reference) {
                let c = char::from_u32(number).unwrap_or(' ');
                out.extend(c.to_string().bytes());
                rest = after;
            } else if let Some(byte) = byte {
                out.push(byte);
                rest = &rest[3..];
            } else {
                out.extend(rest[..c.len_utf8()].bytes());
                rest = &rest[c.len_utf8()..];
            }
        }
        String::from_utf8_lossy(&out).replace("&amp;", "&")
    };
    [clear(&raw), clear(&bare), raw, bare]
}

/// The name of every part, and what is in it.
fn parts(name: &str, bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    if !bytes.starts_with(b"PK") {
        return vec![(name.to_owned(), bytes.to_vec())];
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut entry = archive.by_index(index).unwrap();
            let mut content = Vec::new();
            entry.read_to_end(&mut content).unwrap();
            (entry.name().unwrap().into_owned(), content)
        })
        .collect()
}

async fn no_name_is_left_in_any_part_of_a_copy() {
    let manifest = std::fs::read(samples().join("manifest.json")).unwrap();
    let manifest: BTreeMap<String, BTreeMap<String, String>> =
        serde_json::from_slice(&manifest).unwrap();
    let joined = |joint: &str| -> Vec<String> {
        let values = manifest.values().flat_map(BTreeMap::values);
        values.map(|value| value.replace(' ', joint)).collect()
    };
    let engine = Names([" ", "\u{a0}", ".", "-"].map(joined).concat());
    let app = App::adjusted(|options| {
        options.engine = Arc::new(engine);
        options.reader = Some(Worker::this_program(READ).unwrap());
    });
    let mut alice = app.admin().await;
    let (mut files, mut looked) = (0, 0);
    let mut wrong = Vec::new();
    for (name, values) in &manifest {
        let file = std::fs::read(samples().join(name)).unwrap();
        let answer = alice.upload(MASK, name, &file).await.ok();
        if name.ends_with(".pdf") {
            assert_eq!(answer["file"], Value::Null);
            continue;
        }
        files += 1;
        let copy = decoded(&answer);
        for (part, content) in parts(name, &copy) {
            let readings = readings(&content);
            for value in values.values() {
                for joint in [" ", "\u{a0}", ".", "-", "_", ""] {
                    looked += 1;
                    let value = value.replace(' ', joint);
                    if part.contains(&value) || readings.iter().any(|text| text.contains(&value)) {
                        wrong.push(format!("{name}: {value} is still in {part}"));
                    }
                }
            }
        }
        // There and back.
        let code = answer["share_code"].as_str().unwrap();
        let extension = name.rsplit('.').next().unwrap();
        let sent_back = format!("sent-back.{extension}");
        let back = alice
            .upload_with(RESTORE, &[("share_code", code)], &sent_back, &copy)
            .await
            .ok();
        assert_eq!(
            (&back["missing"], &back["unknown"], &back["name"]),
            (&json!([]), &json!([]), &json!(name)),
        );
        let text = |bytes: &[u8]| {
            let options = tv_docs::ExtractOptions::default();
            tv_docs::extract(name, bytes, &options).unwrap().text()
        };
        if text(&decoded(&back)) != text(&file) {
            wrong.push(format!("{name}: does not come back"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    println!("{files} copies, {looked} searches in their parts");
    assert!(files == 13 && looked > 1_000);
}

async fn a_text_and_a_file_share_their_tokens() {
    let app = app();
    let mut admin = app.admin().await;
    let file = Office::word(&(paragraph("Max Morel") + &paragraph("Zoé Lebrun"))).zip();
    let text = json!({ "content": "Zoé Lebrun", "title": "t" });
    let first = admin.post("/api/mapping-share", text).await.ok();
    assert_eq!(first["anonymized"], "<PERSON_1>");
    let code = first["share_code"].as_str().unwrap();
    let with = [("share_code", code)];
    let copy = admin.upload_with(MASK, &with, "a.docx", &file).await.ok();
    assert_eq!(copy["share_code"], first["share_code"]);
    assert_eq!(copy["anonymized"], "<PERSON_2>\n<PERSON_1>");
    assert_eq!(copy["detected"]["PERSON"], 2);
    let next = json!({ "content": "Max Morel, Zoé Lebrun", "share_code": code });
    let next = admin.post("/api/mapping-share", next).await.ok();
    assert_eq!(next["anonymized"], "<PERSON_2>, <PERSON_1>");
    assert_eq!(
        (&next["title"], &next["share_code"]),
        (&json!("t"), &first["share_code"])
    );
    assert_eq!(
        admin
            .get("/api/mapping-share")
            .await
            .ok()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Nobody else goes on with it, nor anybody once it ended.
    let mut bruno = app.user(&mut admin, "bruno").await;
    let more = json!({ "content": "x", "share_code": code });
    let revoke = format!("/api/mapping-share/{code}/revoke");
    for ended in [false, true] {
        if ended {
            admin.post(&revoke, json!({})).await.ok();
        }
        let client = if ended { &mut admin } else { &mut bruno };
        client
            .upload_with(MASK, &with, "a.docx", &file)
            .await
            .refused(404);
        client
            .post("/api/mapping-share", more.clone())
            .await
            .refused(404);
    }
    admin
        .upload_with(RESTORE, &with, "a.docx", &file)
        .await
        .refused(404);
}

async fn the_history_shows_the_file_and_the_disk_does_not() {
    let app = app();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let name = "Dossier Zoé Lebrun.docx";
    let file = Office::word(&paragraph("Hello Zoé Lebrun")).zip();
    let fields = [
        ("title", " t "),
        ("expires_in_hours", "none"),
        ("export_allowed", "true"),
    ];
    let copy = alice.upload_with(MASK, &fields, name, &file).await;
    assert!(!copy.text().contains("Lebrun"), "{}", copy.text());
    let copy = copy.ok();

    let list = alice.get("/api/mapping-share").await.ok();
    let one = &list[0];
    assert_eq!(
        (&one["files"], &one["title"]),
        (&json!([name]), &json!("t"))
    );
    assert_eq!(one["anonymized_preview"], "Hello <PERSON_1>");
    assert_eq!(
        (&one["expires_at"], &one["export_allowed"]),
        (&Value::Null, &json!(true))
    );
    assert_eq!(admin.get("/api/mapping-share").await.ok(), json!([]));
    let log = admin.get("/api/admin/audit-log?event=all").await.text();
    assert!(!log.contains("Dossier") && !log.contains("Lebrun"), "{log}");

    for entry in walk(app.dir.path()) {
        let bytes = std::fs::read(&entry).unwrap();
        for word in ["Lebrun", "Dossier", "<PERSON_1>"] {
            let found = bytes
                .windows(word.len())
                .any(|part| part == word.as_bytes());
            assert!(!found, "{word} in {}", entry.display());
        }
    }
    // Once it ended, not even sealed.
    let code = copy["share_code"].as_str().unwrap();
    let revoke = format!("/api/mapping-share/{code}/revoke");
    alice.post(&revoke, json!({})).await.ok();
    let list = alice.get("/api/mapping-share").await.ok();
    assert_eq!(list[0]["files"], json!([]));
}

fn walk(folder: &Path) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path());
    entries
        .flat_map(|path| match path.is_dir() {
            true => walk(&path),
            false => vec![path],
        })
        .collect()
}

async fn what_the_ai_changed_is_said() {
    let app = app();
    let mut alice = app.admin().await;
    let names = ["Zoé Lebrun", "Max Morel", "alice.martin@example.com"];
    let file = Office::word(&names.map(paragraph).concat()).zip();
    let copy = alice.upload(MASK, "Contrat.docx", &file).await.ok();
    let code = copy["share_code"].as_str().unwrap();
    // The text of the same exchange is not expected in the file.
    let more = json!({ "content": "Perhaps", "share_code": code });
    alice.post("/api/mapping-share", more).await.ok();

    let changed = ["&lt;person_1&gt; signs", "PERSON_2 too", "&lt;PERSON_9&gt;"];
    let changed = Office::word(&changed.map(paragraph).concat()).zip();
    let fields = [("share_code", code)];
    let back = alice
        .upload_with(RESTORE, &fields, "reply.docx", &changed)
        .await
        .ok();
    let missing = json!([
        { "token": "<EMAIL_ADDRESS_1>", "value": "alice.martin@example.com" },
        { "token": "<PERSON_2>", "value": "Max Morel" },
    ]);
    assert_eq!(back["missing"], missing);
    assert_eq!(
        (&back["restored"], &back["unknown"]),
        (&json!(1), &json!(["<PERSON_9>"]))
    );
    assert_eq!(back["name"], "Contrat.docx");
    // Given back in another format, what is missing is still known.
    let other = alice
        .upload_with(RESTORE, &fields, "reply.txt", b"<PERSON_1>")
        .await
        .ok();
    assert_eq!(
        (&other["missing"], &other["name"]),
        (&missing, &json!("reply.txt"))
    );
    let parts = parts("", &decoded(&back));
    let document = parts.iter().find(|(name, _)| name == "word/document.xml");
    let document = String::from_utf8_lossy(&document.unwrap().1).into_owned();
    assert!(document.contains("Zoé Lebrun signs"), "{document}");
}

async fn a_code_opens_a_file_for_whoever_holds_it() {
    let app = app();
    let mut admin = app.admin().await;
    let mut bruno = app.user(&mut admin, "bruno").await;
    let copy = admin.upload(MASK, "a.csv", b"Max Morel;1").await.ok();
    assert_eq!(decoded(&copy), b"<PERSON_1>;1");
    let code = copy["share_code"].as_str().unwrap();
    let fields = [("share_code", code)];
    let back = bruno
        .upload_with(RESTORE, &fields, "b.csv", b"2;<PERSON_1>")
        .await
        .ok();
    assert_eq!(decoded(&back), b"2;Max Morel");
    let events = admin.get("/api/admin/audit-log?event=share.use").await.ok();
    assert_eq!(events[0]["username"], "bruno");
    let wrong = [("share_code", "TV-nothing")];
    bruno
        .upload_with(RESTORE, &wrong, "b.csv", b"x")
        .await
        .refused(404);
    bruno.upload(RESTORE, "b.csv", b"x").await.refused(404);
    app.visitor().upload(MASK, "b.csv", b"x").await.refused(401);
}

async fn a_copy_that_cannot_be_safe_is_refused() {
    let app = app();
    let mut alice = app.admin().await;
    let refused = |answer: common::Answer, status| {
        assert!(!answer.text().contains("Lebrun"), "{}", answer.text());
        let body = answer.json();
        (answer.refused(status), body["place"].clone())
    };
    let mut hidden = Office::word("");
    let setting = "<w:body w:madeFor=\"Zoé Lebrun\"/>";
    hidden.put("word/document.xml", word_part("document", setting));
    let answer = alice.upload(MASK, "a.docx", &hidden.zip()).await;
    assert_eq!(
        refused(answer, 400),
        ("copy_incomplete".into(), json!("text"))
    );
    for (name, bytes, status, code) in [
        ("a.xlsm", &b"x"[..], 400, "file_macros"),
        ("a.doc", b"x", 400, "file_protected"),
        ("a.exe", b"x", 400, "file_unsupported"),
        ("a.docx", b"Zo\xc3\xa9 Lebrun", 400, "file_damaged"),
        ("a.txt", b"MODEL-DOWN", 503, "detection_failed"),
    ] {
        let answer = alice.upload(MASK, name, bytes).await;
        assert_eq!(refused(answer, status).0, code, "{name}");
    }
    let long = vec![b'x'; 2 * 1024 * 1024 + 1];
    assert_eq!(
        alice.upload(MASK, "a.txt", &long).await.refused(400),
        "file_limit"
    );
    let large = vec![b'x'; 20 * 1024 * 1024 + 1];
    assert_eq!(
        alice.upload(MASK, "a.txt", &large).await.refused(413),
        "too_large"
    );
    let wrong = [("expires_in_hours", "soon")];
    alice
        .upload_with(MASK, &wrong, "a.txt", b"x")
        .await
        .refused(422);
    assert_eq!(
        alice.get("/api/mapping-share").await.ok(),
        json!([]),
        "nothing is kept"
    );

    let none = App::new();
    let mut admin = none.admin().await;
    for path in [MASK, RESTORE] {
        let mut answer = admin.upload(path, "a.docx", b"x").await;
        if path == RESTORE {
            let share = json!({ "content": "x" });
            let share = admin.post("/api/mapping-share", share).await.ok();
            let code = [("share_code", share["share_code"].as_str().unwrap())];
            answer = admin.upload_with(path, &code, "a.docx", b"x").await;
        }
        assert_eq!(answer.refused(503), "files_unavailable");
    }
}

async fn a_pdf_gives_its_masked_text() {
    let app = app();
    let mut alice = app.admin().await;
    let file = std::fs::read(samples().join("../report.pdf")).unwrap();
    let answer = alice.upload(MASK, "report.pdf", &file).await.ok();
    assert_eq!(answer["file"], Value::Null);
    let text = answer["anonymized"].as_str().unwrap();
    assert!(
        text.contains("Report for <PERSON_") && !text.contains("Morel"),
        "{text}"
    );
    assert!(answer["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["note"] == "links_not_read"));
    let code = answer["share_code"].as_str().unwrap();
    let fields = [("share_code", code)];
    let back = alice
        .upload_with(RESTORE, &fields, "report.pdf", &file)
        .await;
    assert_eq!(back.refused(400), "file_read_only");
    let list = alice.get("/api/mapping-share").await.ok();
    assert_eq!(list[0]["files"], json!(["report.pdf"]));
}

#[cfg(target_os = "linux")]
async fn copies_need_a_confined_reader() {
    let app = App::with_reader(Worker::this_program(LOOSE).unwrap());
    let mut admin = app.admin().await;
    let answer = admin.upload(MASK, "a.csv", b"Max Morel").await;
    assert_eq!(answer.refused(503), "files_not_isolated");
    let share = json!({ "content": "Max Morel" });
    let share = admin.post("/api/mapping-share", share).await.ok();
    let code = [("share_code", share["share_code"].as_str().unwrap())];
    let answer = Client::upload_with(&mut admin, RESTORE, &code, "a.csv", b"<PERSON_1>").await;
    assert_eq!(answer.refused(503), "files_not_isolated");
}
