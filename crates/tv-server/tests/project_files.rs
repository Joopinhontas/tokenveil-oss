//! Files given to a project. This program is also the reader it starts, so it
//! has no test harness.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
#[allow(dead_code)]
#[path = "../../tv-docs/tests/hostile/office.rs"]
mod office;

use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use common::{App, Client};
use serde_json::{json, Value};
use tv_server::{run_worker, Worker};

const READ: &str = "read-document";
const SLOW: &str = "read-slowly";
/// On a kernel without Landlock.
#[cfg(target_os = "linux")]
const LOOSE: &str = "read-without-landlock";
const TAKES: Duration = Duration::from_millis(1500);

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some(READ) => return run_worker(),
        #[cfg(target_os = "linux")]
        Some(LOOSE) => {
            forget_landlock();
            return run_worker();
        }
        Some(SLOW) => {
            std::thread::sleep(TAKES);
            return run_worker();
        }
        _ => {}
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(files_become_knowledge());
    println!("test files_become_knowledge ... ok");
    runtime.block_on(files_need_the_reader());
    println!("test files_need_the_reader ... ok");
    #[cfg(target_os = "linux")]
    {
        runtime.block_on(files_need_a_confined_reader());
        println!("test files_need_a_confined_reader ... ok");
    }
    runtime.block_on(hostile_files_are_refused());
    println!("test hostile_files_are_refused ... ok");
    runtime.block_on(one_user_does_not_take_every_reader());
    println!("test one_user_does_not_take_every_reader ... ok");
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

/// Refused by default, with what to do. Only the configuration says otherwise.
#[cfg(target_os = "linux")]
async fn files_need_a_confined_reader() {
    for allowed in [false, true] {
        let mut reader = Worker::this_program(LOOSE).unwrap();
        reader.unconfined = allowed;
        let app = App::with_reader(reader);
        let checks = app.state.health().await;
        let check = checks.iter().find(|check| check.id == "file_reader");
        let check = check.unwrap();
        assert!(check.detail.contains("TOKENVEIL_ALLOW_UNISOLATED_FILES"));
        assert!(check.detail.contains("Landlock"));
        let mut admin = app.admin().await;
        let mut alice = app.user(&mut admin, "alice").await;
        let (id, files) = project(&mut alice).await;
        let answer = alice.upload(&files, "notes.md", &file("notes.md")).await;
        if allowed {
            assert_eq!(check.code, "reader_reaches_data");
            assert_eq!(check.state, tv_server::CheckState::Warning);
            answer.ok();
        } else {
            assert_eq!(check.code, "reader_not_isolated");
            assert_eq!(check.state, tv_server::CheckState::Error);
            assert_eq!(answer.refused(503), "files_not_isolated");
            let items = format!("/api/projects/{id}/items");
            assert_eq!(alice.get(&items).await.ok(), json!([]));
        }
    }
}

fn file(name: &str) -> Vec<u8> {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tv-docs/tests/files");
    std::fs::read(files.join(name)).unwrap()
}

async fn project(user: &mut Client) -> (Value, String) {
    let id = user
        .post("/api/projects", json!({ "name": "x" }))
        .await
        .ok()["id"]
        .clone();
    let files = format!("/api/projects/{id}/files");
    (id, files)
}

async fn files_become_knowledge() {
    let app = App::with_reader(Worker::this_program(READ).unwrap());
    let mut admin = app.admin().await;
    let checks = app.state.health().await;
    let check = checks.iter().find(|check| check.id == "file_reader");
    #[cfg(target_os = "linux")]
    assert_eq!(check.unwrap().state, tv_server::CheckState::Ok, "{check:?}");
    let form = json!({
        "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
    });
    admin.post("/api/admin/connections", form).await.ok();
    let mut alice = app.user(&mut admin, "alice").await;
    let (id, files) = project(&mut alice).await;

    for (name, words) in [
        ("contract.docx", "Footer of Max Morel"),
        ("clients.xlsx", "Hidden Ada Petit"),
        ("meeting.pptx", "Tell Max Morel"),
        ("report.pdf", "Report for Max Morel"),
        ("notes.md", "alice.martin@example.com"),
        ("export.csv", "Max Morel;Lyon"),
    ] {
        let bytes = file(name);
        let item = alice
            .upload(&files, &format!("C:/tmp/{name}"), &bytes)
            .await
            .ok();
        assert_eq!(item["name"], name);
        assert_eq!(
            (&item["kind"], &item["size"]),
            (&json!("file"), &json!(bytes.len()))
        );
        let noted = |note: &str| {
            let notes = item["notes"].as_array().unwrap();
            notes.iter().any(|known| known["note"] == note)
        };
        let is_office = matches!(name, "contract.docx" | "meeting.pptx" | "clients.xlsx");
        let has_links = is_office || name == "report.pdf";
        assert_eq!(noted("links_not_read"), has_links, "{name}");
        let has_pictures = matches!(name, "contract.docx" | "meeting.pptx");
        assert_eq!(noted("pictures_not_read"), has_pictures, "{name}");
        let path = format!("/api/projects/{id}/items/{}", item["id"]);
        let content = alice.get(&path).await.ok()["content"].clone();
        assert!(content.as_str().unwrap().contains(words), "{name}");
    }
    let chat = json!({ "project_id": id });
    let chat = alice.post("/api/conversations", chat).await.ok()["id"].clone();
    let messages = format!("/api/conversations/{chat}/messages");
    let answer = alice
        .post(&messages, json!({ "content": "Max Morel?" }))
        .await
        .ok();
    assert_eq!(answer["knowledge"]["items"].as_array().unwrap().len(), 6);
    let system = app.ai.last().system;
    assert!(system.contains("Footer of <PERSON_2>") && system.contains("Document 6: export.csv"));
    for value in ["Lebrun", "Morel", "alice.martin"] {
        assert!(!system.contains(value), "{value} went out");
    }

    for (name, bytes, status, code) in [
        ("locked.pdf", file("locked.pdf"), 400, "file_protected"),
        ("a.docx", file("report.pdf"), 400, "file_damaged"),
        ("a.exe", b"x".to_vec(), 400, "file_unsupported"),
        ("a.txt", b" ".to_vec(), 400, "file_empty"),
        ("a.xlsm", b"x".to_vec(), 400, "file_macros"),
        ("a.txt", vec![b'x'; 2 * 1024 * 1024 + 1], 413, "too_large"),
        ("a.txt", vec![b'x'; 20 * 1024 * 1024 + 1], 413, "too_large"),
        ("a.txt", vec![b'x'; 22 * 1024 * 1024], 413, "too_large"),
    ] {
        let refused = alice.upload(&files, name, &bytes).await;
        assert_eq!(refused.refused(status), code, "{name}");
    }
    alice.post(&files, json!({})).await.refused(422);

    let mut bob = app.user(&mut admin, "bob").await;
    for other in [&mut bob, &mut admin] {
        other.upload(&files, "notes.md", b"text").await.refused(404);
    }
}

async fn files_need_the_reader() {
    let app = App::new();
    let mut admin = app.admin().await;
    let (id, files) = project(&mut admin).await;
    for name in ["report.pdf", "notes.md"] {
        let refused = admin.upload(&files, name, &file(name)).await;
        assert_eq!(refused.refused(503), "files_unavailable");
    }
    let items = admin.get(&format!("/api/projects/{id}/items")).await.ok();
    assert_eq!(items, json!([]));
}

/// The reader is tested in tv-docs. Here: what the user is told, and what is
/// left to the server once the file is read.
async fn hostile_files_are_refused() {
    use office::{paragraph, Office};
    let app = App::with_reader(Worker::this_program(READ).unwrap());
    let mut admin = app.admin().await;
    let (id, files) = project(&mut admin).await;
    let plain = || Office::word(&paragraph("Zoé Lebrun"));
    let bomb = plain().put("word/x.xml", vec![b' '; 201 << 20]).zip();
    let outside = plain().put("../Zoé Lebrun.xml", "<a/>").zip();
    let broken = Office::word("<w:p>Zoé Lebrun</w:t>").zip();
    for (bytes, code) in [
        (&bomb, "file_limit"),
        (&outside, "file_damaged"),
        (&broken, "file_damaged"),
        (&bomb[..1000].to_vec(), "file_damaged"),
    ] {
        let answer = admin.upload(&files, "Zoé Lebrun.docx", bytes).await;
        assert!(!answer.text().contains("Lebrun"), "{}", answer.text());
        assert_eq!(answer.refused(400), code);
    }
    let items = admin.get(&format!("/api/projects/{id}/items")).await.ok();
    assert_eq!(items, json!([]));

    // Harmless for the reader: the size shows when the lines are written.
    let cell = "<c><v>1</v></c>";
    let wide = format!("<row>{cell}</row>").repeat(100_000);
    let wide = Office::excel(&format!("{wide}<row>{}</row>", cell.repeat(100_000))).zip();
    let start = Instant::now();
    admin.upload(&files, "wide.xlsx", &wide).await.ok();
    assert!(
        start.elapsed() < Duration::from_secs(30),
        "{:?}",
        start.elapsed()
    );
}

async fn one_user_does_not_take_every_reader() {
    let app = App::with_reader(Worker::this_program(SLOW).unwrap());
    let mut admin = app.admin().await;
    let (_, files) = project(&mut admin).await;
    // Hanging up does not start one more reader each time.
    for _ in 0..5 {
        let upload = admin.upload(&files, "notes.md", b"text");
        let gone = tokio::time::timeout(TAKES / 10, upload).await;
        assert!(gone.is_err(), "too fast to say anything");
    }
    #[cfg(target_os = "linux")]
    assert_eq!(running(SLOW), 1);

    let mut bob = app.user(&mut admin, "bob").await;
    let (_, his) = project(&mut bob).await;
    let mut many = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let (mut admin, files) = (admin.clone(), files.clone());
        many.spawn(async move { admin.upload(&files, "notes.md", b"text").await.ok() });
    }
    tokio::time::sleep(TAKES / 10).await;
    let start = Instant::now();
    bob.get("/api/projects").await.ok();
    assert!(start.elapsed() < TAKES / 2, "other requests do not wait");
    bob.upload(&his, "notes.md", b"text").await.ok();
    assert!(start.elapsed() < TAKES * 2, "behind one file at most");
    many.join_all().await;
}

/// Processes of this program with this argument.
#[cfg(target_os = "linux")]
fn running(argument: &str) -> usize {
    let program = std::env::current_exe().unwrap();
    let wanted = format!("{}\0{argument}\0", program.display());
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| std::fs::read(entry.ok()?.path().join("cmdline")).ok())
        .filter(|line| line == wanted.as_bytes())
        .count()
}
