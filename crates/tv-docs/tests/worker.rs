//! The isolated reader. This program is also the reader it starts, and the
//! broken or hostile ones.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use tv_core::{DetectOptions, Engine, EngineError, EntityType, Session, Span};
use tv_docs::{
    extract, redact, restore, run_worker, DocError, Excess, ExtractOptions, Fault, Limits, Worker,
};

const REPORT: &[u8] = include_bytes!("files/report.pdf");
/// In the environment of the server, and of nothing it starts.
const SECRET: &str = "TV_DOCS_TEST_SECRET";
/// Enough to tell whether the server waited for it.
const ESCAPED: Duration = Duration::from_secs(20);
const LONG: Duration = Duration::from_secs(600);

fn main() -> ExitCode {
    if let Some(code) = std::env::args().nth(1).and_then(|role| play(&role)) {
        return code;
    }
    reads_like_this_process();
    copies_like_this_process();
    says_why_it_stopped();
    leaves_nothing_running();
    #[cfg(unix)]
    waits_for_nobody_else();
    cannot_pass_a_text_in_an_error();
    println!("test isolated_reader ... ok");
    ExitCode::SUCCESS
}

/// What the program does when it is started as a reader. `None` for an
/// argument of the test command.
fn play(role: &str) -> Option<ExitCode> {
    let answer = |text: &str| std::io::stdout().write_all(text.as_bytes()).unwrap();
    match role {
        "read-document" if std::env::var_os(SECRET).is_some() => answer("the secret is here"),
        "read-document" => return Some(run_worker()),
        "sleep" | "left-behind" => std::thread::sleep(LONG),
        "crash" => std::process::abort(),
        "flood" => loop {
            // It goes on when nobody listens any more.
            let _ = std::io::stdout().write_all(&[b' '; 1 << 16]);
        },
        "leave-then-crash" | "leave-then-sleep" => {
            // It keeps the output open, as a tesseract without a parent would.
            let mut program = Command::new(std::env::current_exe().unwrap());
            drop(program.arg("left-behind").spawn().unwrap());
            if role == "leave-then-sleep" {
                std::thread::sleep(LONG);
            }
        }
        #[cfg(unix)]
        "answer-then-escape" => {
            // Out of reach of the server, with both pipes in its hands.
            let mut program = Command::new(std::env::current_exe().unwrap());
            std::os::unix::process::CommandExt::process_group(&mut program, 0);
            drop(program.arg("escaped").spawn().unwrap());
            answer(r#"{"Err":{"error":"empty"}}"#);
        }
        "escaped" => std::thread::sleep(ESCAPED),
        "lie-damaged" => answer(r#"{"Err":{"error":"damaged","detail":"Zoé Lebrun"}}"#),
        "lie-limit" => answer(r#"{"Err":{"error":"limit","detail":"Zoé Lebrun"}}"#),
        "lie-leftover" => answer(r#"{"Err":{"error":"leftover","detail":"Zoé Lebrun"}}"#),
        "print" => answer("Zoé Lebrun"),
        _ => return None,
    }
    Some(ExitCode::FAILURE)
}

fn options(role: &str, limits: Limits) -> ExtractOptions {
    ExtractOptions {
        worker: Some(Worker::this_program(role).unwrap()),
        limits,
        ..ExtractOptions::default()
    }
}

fn refused(role: &str, limits: Limits) -> DocError {
    extract("report.pdf", REPORT, &options(role, limits)).unwrap_err()
}

/// Enough to start, not to finish.
fn short() -> Limits {
    Limits {
        time: Duration::from_millis(300),
        ..Limits::default()
    }
}

fn reads_like_this_process() {
    // Nothing else runs yet in this process.
    std::env::set_var(SECRET, "fictitious");
    let isolated = options("read-document", Limits::default());
    let here = extract("report.pdf", REPORT, &ExtractOptions::default()).unwrap();
    assert_eq!(extract("report.pdf", REPORT, &isolated).unwrap(), here);
    let cut = extract("report.pdf", &REPORT[..2000], &isolated).unwrap_err();
    let is_clear = matches!(cut, DocError::Damaged(_) | DocError::Empty);
    assert!(is_clear, "{cut:?}");
}

struct Martin;

impl Engine for Martin {
    fn version(&self) -> &str {
        "martin"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        let found = text.match_indices("Max Morel").map(|(start, found)| Span {
            start,
            end: start + found.len(),
            entity: EntityType::new("PERSON").unwrap(),
            score: 1.0,
        });
        Ok(found.collect())
    }
}

fn copies_like_this_process() {
    let isolated = options("read-document", Limits::default());
    for name in [
        "contract.docx",
        "clients.xlsx",
        "meeting.pptx",
        "export.csv",
    ] {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
        let file = std::fs::read(folder.join(name)).unwrap();
        let copy = |options: &ExtractOptions| {
            let mut session = Session::new();
            let detection = DetectOptions::default();
            let copy = redact(name, &file, options, &mut session, &Martin, &detection).unwrap();
            let back = restore(name, &copy.bytes, options, &session).unwrap();
            (
                copy.bytes,
                copy.text,
                copy.tokens,
                back.bytes,
                back.restored,
            )
        };
        let made = copy(&isolated);
        assert!(made == copy(&ExtractOptions::default()), "{name}");
        assert!(
            !made.1.contains("Max Morel") && made.4.contains("<PERSON_1>"),
            "{name}"
        );
    }
    let copy = |role: &str| {
        let options = options(role, Limits::default());
        let mut session = Session::new();
        let detection = DetectOptions::default();
        let error = redact("a.csv", b"a;b", &options, &mut session, &Martin, &detection);
        let same = restore("a.csv", b"a;b", &options, &session).unwrap_err();
        assert_eq!(error.unwrap_err(), same);
        same
    };
    assert_eq!(copy("crash"), DocError::Limit(Excess::Memory));
    assert_eq!(copy("print"), DocError::Worker(Fault::BadReply));
}

fn says_why_it_stopped() {
    let small = Limits {
        worker_memory: 24 * 1024 * 1024,
        ..Limits::default()
    };
    let memory = DocError::Limit(Excess::Memory);
    assert_eq!(refused("read-document", small), memory);
    assert_eq!(refused("crash", Limits::default()), memory);

    let late = DocError::Limit(Excess::Time);
    let start = Instant::now();
    assert_eq!(refused("sleep", short()), late);
    // It does not read the file either: nobody may wait for it to do so.
    let large = vec![b'x'; 10 * 1024 * 1024];
    let error = extract("a.txt", &large, &options("sleep", short())).unwrap_err();
    assert_eq!(error, late);
    let error = refused(
        "flood",
        Limits {
            text_bytes: 1,
            ..short()
        },
    );
    assert_eq!(error, late);
    assert!(start.elapsed() < Duration::from_secs(30));
}

fn leaves_nothing_running() {
    let start = Instant::now();
    let error = refused("leave-then-crash", Limits::default());
    assert_eq!(error, DocError::Limit(Excess::Memory));
    let error = refused("leave-then-sleep", short());
    assert_eq!(error, DocError::Limit(Excess::Time));
    assert!(
        start.elapsed() < Duration::from_secs(30),
        "it was waited for"
    );
    #[cfg(target_os = "linux")]
    {
        // The end of a process that nobody looks after takes a moment.
        std::thread::sleep(Duration::from_millis(200));
        let program = std::env::current_exe().unwrap();
        let program = program.to_str().unwrap().as_bytes();
        for process in std::fs::read_dir("/proc").unwrap() {
            let line = std::fs::read(process.unwrap().path().join("cmdline"));
            let line = line.unwrap_or_default();
            assert!(!(line.starts_with(program) && line.ends_with(b"left-behind\0")));
        }
    }
}

/// The server has its own limit: without seccomp, a program can leave the
/// group that it stops.
#[cfg(unix)]
fn waits_for_nobody_else() {
    // More than a pipe holds: the server is also writing when it gives up.
    let large = vec![b'x'; 10 * 1024 * 1024];
    let start = Instant::now();
    let options = options("answer-then-escape", Limits::default());
    let error = extract("a.txt", &large, &options).unwrap_err();
    assert_eq!(error, DocError::Worker(Fault::NoReply));
    assert!(start.elapsed() < ESCAPED / 2, "{:?}", start.elapsed());
}

/// Whatever the reader answers, its words are never shown.
fn cannot_pass_a_text_in_an_error() {
    for role in ["print", "lie-damaged", "lie-limit", "lie-leftover"] {
        let error = refused(role, Limits::default());
        assert_eq!(error, DocError::Worker(Fault::BadReply), "{role}");
        assert!(!format!("{error} {error:?}").contains("Lebrun"));
    }
}
