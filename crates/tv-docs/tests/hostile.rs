//! Hostile files through the isolated reader, which this program also is. Each
//! one is refused, or read, in bounded time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "hostile/office.rs"]
mod office;
#[path = "hostile/pdf.rs"]
mod pdf;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use tv_docs::{extract, run_worker, DocError, Excess, ExtractOptions, Limits, Worker};

/// Far above what any of these files takes, so that a slow machine is not a
/// failure, and far below the time of a loop that never ends.
const PATIENCE: Duration = Duration::from_secs(40);

type File = (&'static str, &'static str, Vec<u8>);

fn main() -> ExitCode {
    let argument = std::env::args().nth(1);
    if argument.as_deref() == Some("read-document") {
        return run_worker();
    }
    if argument.as_deref() == Some("server-that-dies") {
        let (_, name, bytes) = pdf::endless();
        std::thread::spawn(move || extract(name, &bytes, &isolated()));
        std::thread::sleep(Duration::from_millis(500));
        std::process::abort();
    }
    let options = isolated();
    // A name given on the command line keeps the files that contain it.
    let wanted = |file: &File| argument.as_ref().is_none_or(|part| file.0.contains(part));
    let mut wrong = Vec::new();
    let refused = office::refused().into_iter().chain(pdf::refused());
    for file in refused.filter(wanted) {
        let late = DocError::Limit(Excess::Time);
        match try_one(&file, &options) {
            Err(DocError::Worker(_)) | Ok(_) => wrong.push(file.0),
            Err(error) if error == late => wrong.push(file.0),
            Err(_) => {}
        }
    }
    let endless = pdf::endless();
    let short = ExtractOptions {
        limits: Limits {
            time: Duration::from_secs(1),
            ..Limits::default()
        },
        ..options.clone()
    };
    if wanted(&endless) && try_one(&endless, &short) != Err(DocError::Limit(Excess::Time)) {
        wrong.push(endless.0);
    }
    let heavy = office::heavy().into_iter().chain(pdf::heavy());
    for file in heavy.filter(wanted) {
        if try_one(&file, &options).is_err() {
            wrong.push(file.0);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    println!("test hostile_files ... ok");
    #[cfg(target_os = "linux")]
    the_reader_does_not_outlive_the_server();
    ExitCode::SUCCESS
}

fn isolated() -> ExtractOptions {
    ExtractOptions {
        worker: Some(Worker::this_program("read-document").unwrap()),
        limits: Limits {
            time: PATIENCE,
            ..Limits::default()
        },
        ..ExtractOptions::default()
    }
}

#[cfg(target_os = "linux")]
fn the_reader_does_not_outlive_the_server() {
    let program = std::env::current_exe().unwrap();
    let reader = format!("{}\0read-document\0", program.display());
    let is_running = || {
        let mut processes = std::fs::read_dir("/proc").unwrap();
        processes.any(|process| {
            let line = std::fs::read(process.unwrap().path().join("cmdline"));
            line.is_ok_and(|line| line == reader.as_bytes())
        })
    };
    let mut server = std::process::Command::new(&program);
    let mut server = server.arg("server-that-dies").spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(is_running());
    assert!(!server.wait().unwrap().success());
    std::thread::sleep(Duration::from_millis(200));
    assert!(!is_running());
    println!("test the_reader_does_not_outlive_the_server ... ok");
}

/// Reads a file and puts its text together, as a server does.
fn try_one((title, name, bytes): &File, options: &ExtractOptions) -> Result<usize, DocError> {
    assert!(
        bytes.len() < options.limits.file_bytes,
        "{title}: too large to say anything"
    );
    let start = Instant::now();
    let read = extract(name, bytes, options).map(|document| document.text().len());
    let took = start.elapsed();
    println!("{title}: {} KiB, {took:.1?}, {read:?}", bytes.len() / 1024);
    read
}
