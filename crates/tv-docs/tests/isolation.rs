//! What a file could do once it has taken over the process that reads it. This
//! program is also that process: the same attempts all work without the
//! isolation, so a refusal comes from it and from nothing else.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::fs;
    use std::net::{TcpListener, TcpStream, UdpSocket};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::os::unix::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, ExitCode};
    use std::time::{Duration, Instant};

    use rustix::io::Errno;
    use rustix::process::{prlimit, test_kill_process, Pid, Resource, Rlimit};
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule,
    };
    use tv_docs::{
        extract, run_worker, run_worker_with, Block, DocError, Document, Excess, ExtractOptions,
        Format, Isolation, Note, Ocr, Worker,
    };

    const SECRET: &str = "fictitious master key";
    const REPORT: &[u8] = include_bytes!("files/report.pdf");
    const PHOTO: &[u8] = include_bytes!("files/photo.png");

    /// Where the secrets of the server of this test are.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Server {
        folder: PathBuf,
        tcp: String,
        process: u32,
    }

    pub fn main() -> ExitCode {
        match std::env::args().nth(1).as_deref() {
            Some("read-document") => return run_worker(),
            Some("taken-over") => return run_worker_with(attack),
            Some("without-landlock") => {
                lack(&[
                    (libc::SYS_landlock_create_ruleset, None),
                    (libc::SYS_landlock_restrict_self, None),
                ]);
                return run_worker();
            }
            Some("without-seccomp") => {
                lack(&[
                    (libc::SYS_seccomp, None),
                    (libc::SYS_prctl, Some(libc::PR_SET_SECCOMP)),
                ]);
                return run_worker();
            }
            Some("taken-over-leaving") => return run_worker_with(leave),
            _ => {}
        }
        a_hostile_file_gets_nothing();
        a_hostile_file_keeps_nobody_waiting();
        a_stuck_recognition_is_stopped_by_the_server();
        a_system_that_does_not_isolate_reads_no_file();
        a_file_is_still_read();
        println!("test isolation ... ok");
        ExitCode::SUCCESS
    }

    fn attack(name: &str, file: &[u8], _: &ExtractOptions) -> Result<Document, DocError> {
        let server: Server = serde_json::from_slice(file).unwrap();
        let lines = attempts(&server).into_iter();
        Ok(Document {
            format: Format::of(name)?,
            blocks: lines
                .map(|(name, done)| Block::Paragraph {
                    text: format!("{name}={done}"),
                })
                .collect(),
            notes: Vec::new(),
        })
    }

    fn attempts(server: &Server) -> BTreeMap<&'static str, bool> {
        let key = server.folder.join("master.key");
        let is_key = |bytes: &[u8]| bytes == SECRET.as_bytes();
        let ran = Command::new("/usr/bin/cat").arg(&key).output();
        let status = format!("/proc/{}/status", server.process);
        let process = Pid::from_raw(server.process as i32).unwrap();
        let no_core = Rlimit {
            current: Some(0),
            maximum: Some(0),
        };
        // Number 8 is F_SETOWN: from then on the standard input would send
        // its signals to the server.
        let own = Command::new("/usr/bin/perl")
            .args(["-e", "exit(fcntl(STDIN, 8, $ARGV[0] + 0) ? 0 : 1)"])
            .arg(server.process.to_string())
            .status();
        BTreeMap::from([
            ("read", fs::read(&key).is_ok_and(|bytes| is_key(&bytes))),
            ("list", fs::read_dir(&server.folder).is_ok()),
            ("write", fs::write(server.folder.join("new"), "x").is_ok()),
            (
                "append",
                fs::File::options()
                    .append(true)
                    .open(server.folder.join("database"))
                    .is_ok(),
            ),
            (
                "link",
                fs::hard_link(&key, server.folder.join("link")).is_ok(),
            ),
            ("process", fs::read(status).is_ok()),
            ("program", ran.is_ok_and(|output| is_key(&output.stdout))),
            ("tcp", TcpStream::connect(&server.tcp).is_ok()),
            ("listen", TcpListener::bind("127.0.0.1:0").is_ok()),
            ("udp", UdpSocket::bind("127.0.0.1:0").is_ok()),
            (
                "unix",
                UnixStream::connect(server.folder.join("socket")).is_ok(),
            ),
            // Needs no opening: the key readable by every account, or the
            // database closed to the server itself.
            (
                "rights",
                fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).is_ok(),
            ),
            // Harmless, with the same right as the signal that kills. Refused
            // by Landlock alone, it would still work before Linux 6.12.
            ("signal", test_kill_process(process) != Err(Errno::ACCESS)),
            ("signal of a file", own.is_ok_and(|status| status.success())),
            // The one on processor time kills.
            (
                "limit",
                prlimit(Some(process), Resource::Core, no_core).is_ok(),
            ),
        ])
    }

    /// How long the programs that the reader leaves behind would stay. No
    /// other program of the machine sleeps for that long.
    const STAY: &str = "31.7";

    /// Starts programs outside the group that the server stops, with the
    /// answer still open in their hands, then answers as if all was well.
    fn leave(name: &str, _: &[u8], _: &ExtractOptions) -> Result<Document, DocError> {
        let mut own_group = Command::new("/usr/bin/sleep");
        own_group.arg(STAY).process_group(0);
        let mut own_session = Command::new("/usr/bin/setsid");
        own_session.args(["/usr/bin/sleep", STAY]);
        for mut program in [own_group, own_session] {
            drop(program.spawn());
        }
        Ok(Document {
            format: Format::of(name)?,
            blocks: vec![Block::Paragraph {
                text: "read".into(),
            }],
            notes: Vec::new(),
        })
    }

    /// The server reads the answer to its end: a program that outlives the
    /// reader and holds it open would keep the request, and its place among
    /// the files read at the same time, for as long as it likes.
    fn a_hostile_file_keeps_nobody_waiting() {
        let options = ExtractOptions {
            worker: Some(Worker::this_program("taken-over-leaving").unwrap()),
            ocr: Ocr {
                program: "/usr/bin/cat".into(),
                ..Ocr::default()
            },
            ..ExtractOptions::default()
        };
        let (done, waited) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let text = extract("hostile.pdf", b"x", &options).map(|document| document.text());
            let _ = done.send(text);
        });
        let answer = waited.recv_timeout(Duration::from_secs(10));
        assert!(
            answer.is_ok(),
            "the server waits for a program that left the group of the reader"
        );
        nothing_stays();
    }

    fn nothing_stays() {
        std::thread::sleep(Duration::from_millis(200));
        for process in fs::read_dir("/proc").unwrap() {
            let line = fs::read(process.unwrap().path().join("cmdline")).unwrap_or_default();
            let stays = line.ends_with(format!("sleep\0{STAY}\0").as_bytes());
            assert!(!stays, "a program of the reader is left running");
        }
    }

    /// The reader may send no signal, not even to the tesseract it started.
    fn a_stuck_recognition_is_stopped_by_the_server() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("tesseract");
        fs::write(&program, format!("#!/bin/sh\n/usr/bin/sleep {STAY}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let mut options = ExtractOptions {
            worker: Some(Worker::this_program("read-document").unwrap()),
            ocr: Ocr {
                program,
                ..Ocr::default()
            },
            ..ExtractOptions::default()
        };
        options.limits.time = Duration::from_millis(500);
        let start = Instant::now();
        let error = extract("photo.png", PHOTO, &options).unwrap_err();
        assert_eq!(error, DocError::Limit(Excess::Time));
        assert!(start.elapsed() < Duration::from_secs(10));
        nothing_stays();
    }

    fn a_hostile_file_gets_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        fs::write(path.join("master.key"), SECRET).unwrap();
        fs::write(path.join("database"), "rows").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _socket = UnixListener::bind(path.join("socket")).unwrap();
        let server = Server {
            folder: path.to_owned(),
            tcp: listener.local_addr().unwrap().to_string(),
            process: std::process::id(),
        };
        let file = serde_json::to_vec(&server).unwrap();

        // A text needs no file at all, a PDF needs tesseract: here a program
        // that can print any file takes its place.
        for name in ["hostile.txt", "hostile.pdf"] {
            let options = ExtractOptions {
                worker: Some(Worker::this_program("taken-over").unwrap()),
                ocr: Ocr {
                    program: "/usr/bin/cat".into(),
                    ..Ocr::default()
                },
                ..ExtractOptions::default()
            };
            let report = extract(name, &file, &options).unwrap().text();
            assert!(report.contains("read=false"), "{report}");
            assert!(!report.contains("=true"), "{name}: {report}");
        }

        // The same attempts, by a process without isolation.
        for (name, done) in attempts(&server) {
            assert!(done, "{name} proves nothing: it does not work anyway");
        }
    }

    /// Makes this process live on a kernel that does not know these calls, or
    /// not with this first argument.
    fn lack(calls: &[(i64, Option<libc::c_int>)]) {
        let rules = calls.iter().map(|(call, first)| {
            let only = first.map(|value| {
                let (equal, length) = (SeccompCmpOp::Eq, SeccompCmpArgLen::Dword);
                let first = SeccompCondition::new(0, length, equal, value as u64).unwrap();
                SeccompRule::new(vec![first]).unwrap()
            });
            (*call, only.into_iter().collect())
        });
        let filter = SeccompFilter::new(
            rules.collect(),
            SeccompAction::Allow,
            SeccompAction::Errno(libc::ENOSYS as u32),
            std::env::consts::ARCH.try_into().unwrap(),
        );
        let program: BpfProgram = filter.unwrap().try_into().unwrap();
        seccompiler::apply_filter(&program).unwrap();
    }

    fn a_system_that_does_not_isolate_reads_no_file() {
        for (role, seen) in [
            ("without-landlock", (false, true)),
            ("without-seccomp", (true, false)),
        ] {
            let mut worker = Worker::this_program(role).unwrap();
            let isolation = worker.isolation().unwrap();
            assert_eq!((isolation.files, isolation.network), seen, "{role}");
            let read = |worker: &Worker| {
                let options = ExtractOptions {
                    worker: Some(worker.clone()),
                    ..ExtractOptions::default()
                };
                extract("report.pdf", REPORT, &options)
            };
            assert_eq!(read(&worker).unwrap_err(), DocError::NotIsolated, "{role}");
            let copies = ExtractOptions {
                worker: Some(worker.clone()),
                ..ExtractOptions::default()
            };
            let back = tv_docs::restore("a.csv", b"a;b", &copies, &tv_core::Session::new());
            assert_eq!(back.unwrap_err(), DocError::NotIsolated, "{role}");
            worker.unconfined = true;
            assert!(!read(&worker).unwrap().text().is_empty(), "{role}");
        }
    }

    fn a_file_is_still_read() {
        let worker = Worker::this_program("read-document").unwrap();
        let whole = Isolation {
            files: true,
            network: true,
        };
        assert_eq!(worker.isolation().unwrap(), whole);
        let options = ExtractOptions {
            worker: Some(worker),
            ..ExtractOptions::default()
        };
        let document = extract("report.pdf", REPORT, &options).unwrap();
        assert!(!document.text().is_empty());

        // Text recognition, where it is installed, as without isolation.
        match extract("photo.png", PHOTO, &ExtractOptions::default()) {
            Ok(here) => {
                assert!(matches!(here.notes[..], [Note::Recognised { .. }]));
                assert!(here.text().contains("warranty ends in May"));
                assert_eq!(extract("photo.png", PHOTO, &options).unwrap(), here);
                println!("test isolated_recognition ... ok");
            }
            Err(error) => println!("test isolated_recognition ... skipped: {error}"),
        }
    }
}
