//! Reads a file in a process of its own, with a limit on memory and time that
//! holds whatever the file does to the libraries that read it.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::copy::{texts_here, write_here, Edits, Purpose};
use crate::document::extract_here;
use crate::isolation::{confine, Isolation};
use crate::limits::Deadline;
use crate::{DocError, Document, Excess, ExtractOptions, Fault, Format};

/// What the reader needs to find tesseract and its data.
const ENVIRONMENT: [&str; 8] = [
    "PATH",
    "HOME",
    "LANG",
    "LC_ALL",
    "LD_LIBRARY_PATH",
    "TESSDATA_PREFIX",
    "TMPDIR",
    "SystemRoot",
];

/// How to start the process that reads files: a program that calls
/// [`run_worker`] when it gets these arguments.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Worker {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Reads files even where the system cannot confine the reader. A hostile
    /// file could then reach what the server reaches, its master key included.
    pub unconfined: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Request {
    name: String,
    options: ExtractOptions,
    task: Task,
    unconfined: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) enum Task {
    /// Answers how the reader is isolated, and reads no file.
    Probe,
    Extract,
    Texts(Purpose),
    Write(Purpose, Edits),
}

impl Worker {
    /// The running program, started again with `argument`.
    pub fn this_program(argument: &str) -> std::io::Result<Self> {
        Ok(Self {
            program: std::env::current_exe()?,
            args: vec![argument.to_owned()],
            unconfined: false,
        })
    }

    pub(crate) fn extract(
        &self,
        name: &str,
        bytes: &[u8],
        options: &ExtractOptions,
    ) -> Result<Document, DocError> {
        // JSON can take six bytes for one character of text.
        let most = (options.limits.text_bytes as u64).saturating_mul(6);
        let reply = self.ask(name, bytes, options, Task::Extract, most)?;
        answer(&reply)
    }

    /// What the reader answers to a task about a copy, and the file it wrote.
    pub(crate) fn copy<T: serde::de::DeserializeOwned>(
        &self,
        name: &str,
        bytes: &[u8],
        options: &ExtractOptions,
        task: Task,
    ) -> Result<(T, Vec<u8>), DocError> {
        let limits = &options.limits;
        let most = (limits.text_bytes as u64).saturating_mul(24);
        let most = most.saturating_add((limits.file_bytes as u64).saturating_mul(4));
        let mut reply = self.ask(name, bytes, options, task, most)?;
        // The file comes after the first line: JSON writes its own line
        // breaks in another way.
        let end = reply.iter().position(|byte| *byte == b'\n');
        let file = end.map_or(Vec::new(), |end| reply.split_off(end + 1));
        Ok((answer(&reply)?, file))
    }

    /// What the system refuses to the reader on this machine. Starts one.
    pub fn isolation(&self) -> Result<Isolation, DocError> {
        let mut options = ExtractOptions::default();
        options.limits.time = Duration::from_secs(10);
        let reply = self.ask("", &[], &options, Task::Probe, 0)?;
        serde_json::from_slice(&reply).map_err(|_| DocError::Worker(Fault::BadReply))
    }

    /// `most` is the size of the largest answer that makes sense.
    fn ask(
        &self,
        name: &str,
        bytes: &[u8],
        options: &ExtractOptions,
        task: Task,
        most: u64,
    ) -> Result<Vec<u8>, DocError> {
        let request = Request {
            name: name.to_owned(),
            options: ExtractOptions {
                worker: None,
                ..options.clone()
            },
            task,
            unconfined: self.unconfined,
        };
        let request = serde_json::to_vec(&request).map_err(|_| DocError::Worker(Fault::Start))?;
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // A library may print a part of the document.
            .stderr(Stdio::null())
            // The one of a server can hold its secrets, and the reader is
            // the first thing that a hostile file would take over.
            .env_clear()
            .envs(std::env::vars_os().filter(|(name, _)| {
                name.to_str()
                    .is_some_and(|name| ENVIRONMENT.contains(&name))
            }));
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command
            .spawn()
            .map_err(|_| DocError::Worker(Fault::Start))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(DocError::Worker(Fault::Start));
        };
        let most = most.saturating_add(1024 * 1024);
        let deadline = options.limits.deadline();
        let given_up = &AtomicBool::new(false);
        let length = (request.len() as u64).to_le_bytes();
        std::thread::scope(|scope| {
            // However this ends, both threads stop with it.
            let _give_up = SetOnDrop(given_up);
            scope.spawn(|| write_all(stdin, &[&length, &request, bytes], given_up));
            let (answer, reply) = std::sync::mpsc::channel();
            scope.spawn(move || drop(answer.send(read_all(stdout, most, given_up))));
            if !wait(&mut child, deadline) {
                return Err(DocError::Limit(Excess::Time));
            }
            // All was written when the reader ended. A program that left its
            // group and holds the pipe open must not be waited for.
            let Ok(Some(reply)) = reply.recv_timeout(LAST_WORDS) else {
                return Err(DocError::Worker(Fault::NoReply));
            };
            if reply.is_empty() {
                // Stopped by its own limits, or by a bug in a library.
                return Err(DocError::Limit(Excess::Memory));
            }
            Ok(reply)
        })
    }
}

fn answer<T: serde::de::DeserializeOwned>(reply: &[u8]) -> Result<T, DocError> {
    let bad = DocError::Worker(Fault::BadReply);
    match serde_json::from_slice::<Result<T, DocError>>(reply) {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(error)) if can_be_answered(&error) => Err(error),
        _ => Err(bad),
    }
}

/// Time to take what the reader wrote, once it has ended.
const LAST_WORDS: Duration = Duration::from_secs(2);

struct SetOnDrop<'a>(&'a AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// `None` when the pipe broke, was given up, or brought more than `most`.
fn read_all(mut pipe: ChildStdout, most: u64, given_up: &AtomicBool) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    let mut part = vec![0; 1 << 16];
    while can_read(&pipe, given_up) {
        match pipe.read(&mut part).ok()? {
            0 => return Some(all),
            read => all.extend_from_slice(&part[..read]),
        }
        if all.len() as u64 > most {
            return None;
        }
    }
    None
}

/// Stops at the first failure: the end of the reader says why.
fn write_all(mut pipe: ChildStdin, parts: &[&[u8]], given_up: &AtomicBool) {
    // A pipe that is ready takes this much without making the writer wait.
    for piece in parts.iter().flat_map(|part| part.chunks(PIPE_ROOM)) {
        if !can_write(&pipe, given_up) || pipe.write_all(piece).is_err() {
            return;
        }
    }
}

#[cfg(unix)]
const PIPE_ROOM: usize = rustix::pipe::PIPE_BUF;
#[cfg(not(unix))]
const PIPE_ROOM: usize = 4096;

#[cfg(unix)]
fn can_read(pipe: &ChildStdout, given_up: &AtomicBool) -> bool {
    is_ready(pipe, rustix::event::PollFlags::IN, given_up)
}

#[cfg(unix)]
fn can_write(pipe: &ChildStdin, given_up: &AtomicBool) -> bool {
    is_ready(pipe, rustix::event::PollFlags::OUT, given_up)
}

/// Waits until the pipe can be used, or closed, or is given up.
#[cfg(unix)]
fn is_ready(
    pipe: &impl std::os::fd::AsFd,
    wanted: rustix::event::PollFlags,
    given_up: &AtomicBool,
) -> bool {
    use rustix::event::{poll, PollFd, Timespec};
    const LOOK_AGAIN: Timespec = Timespec {
        tv_sec: 0,
        tv_nsec: 50_000_000,
    };
    while !given_up.load(Ordering::Relaxed) {
        match poll(&mut [PollFd::new(pipe, wanted)], Some(&LOOK_AGAIN)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => {}
            Ok(_) => return true,
            Err(_) => return false,
        }
    }
    false
}

#[cfg(not(unix))]
fn can_read(_: &ChildStdout, given_up: &AtomicBool) -> bool {
    !given_up.load(Ordering::Relaxed)
}

#[cfg(not(unix))]
fn can_write(_: &ChildStdin, given_up: &AtomicBool) -> bool {
    !given_up.load(Ordering::Relaxed)
}

/// The errors that only exist on this side are not for the reader to send.
fn can_be_answered(error: &DocError) -> bool {
    !matches!(error, DocError::Worker(_) | DocError::Detection)
}

/// Waits for the end of the process, and returns `false` when the time is
/// over before. Nothing that it started is left running in both cases.
fn wait(child: &mut Child, deadline: Deadline) -> bool {
    const STEP: Duration = Duration::from_millis(5);
    // The reader stops by itself first, with a better message.
    const PATIENCE: Duration = Duration::from_secs(2);
    let mut late = Duration::ZERO;
    let in_time = loop {
        match has_ended(child) {
            Ok(true) => break true,
            Ok(false) if late < PATIENCE => {
                if deadline.is_over() {
                    late += STEP;
                }
                std::thread::sleep(STEP);
            }
            _ => break false,
        }
    };
    #[cfg(unix)]
    if let Some(group) = pid(child) {
        use rustix::process::{kill_process_group, Signal};
        let _ = kill_process_group(group, Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
    in_time
}

#[cfg(unix)]
fn pid(child: &Child) -> Option<rustix::process::Pid> {
    i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
}

/// Looks without taking note: until then the number of the process, which is
/// also the one of its group, cannot be given to another one.
#[cfg(unix)]
fn has_ended(child: &mut Child) -> std::io::Result<bool> {
    use rustix::process::{waitid, WaitId, WaitIdOptions};
    let pid = pid(child).ok_or(std::io::ErrorKind::NotFound)?;
    let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    Ok(waitid(WaitId::Pid(pid), look)?.is_some())
}

#[cfg(not(unix))]
fn has_ended(child: &mut Child) -> std::io::Result<bool> {
    Ok(child.try_wait()?.is_some())
}

/// The other side of [`Worker`]: reads one file from the standard input and
/// writes the result to the standard output. Call it first in `main`, before
/// any thread starts.
pub fn run_worker() -> ExitCode {
    run_worker_with(extract_here)
}

/// [`run_worker`] with another reader, to test what a hostile one could do.
#[doc(hidden)]
pub fn run_worker_with(
    read: impl FnOnce(&str, &[u8], &ExtractOptions) -> Result<Document, DocError>,
) -> ExitCode {
    match serve(read) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn serve(
    read: impl FnOnce(&str, &[u8], &ExtractOptions) -> Result<Document, DocError>,
) -> std::io::Result<()> {
    // What to write in a copy is in it. It comes from the server.
    const MAX_REQUEST: u64 = 512 * 1024 * 1024;
    let mut input = std::io::stdin().lock();
    let mut length = [0; 8];
    input.read_exact(&mut length)?;
    let mut request = Vec::new();
    (&mut input)
        .take(u64::from_le_bytes(length).min(MAX_REQUEST))
        .read_to_end(&mut request)?;
    let Request {
        name,
        options,
        task,
        unconfined,
    } = serde_json::from_slice(&request)?;
    // Before the first byte of the file.
    restrict(options.limits.worker_memory, options.limits.time)?;
    // Only pages and pictures go through text recognition.
    let pictures = matches!(
        Format::of(&name),
        Ok(Format::Pdf | Format::Png | Format::Jpeg)
    );
    confine(pictures.then_some(&options.ocr));
    let isolation = Isolation::observe();
    if matches!(task, Task::Probe) {
        return std::io::stdout().write_all(&serde_json::to_vec(&isolation)?);
    }
    if !isolation.is_whole() && !unconfined {
        let refused: Result<Document, DocError> = Err(DocError::NotIsolated);
        return std::io::stdout().write_all(&serde_json::to_vec(&refused)?);
    }
    let mut bytes = Vec::new();
    input
        .take(options.limits.file_bytes as u64 + 1)
        .read_to_end(&mut bytes)?;
    let limits = &options.limits;
    let (answer, file) = match task {
        Task::Texts(purpose) => {
            let texts = texts_here(&name, &bytes, purpose, limits);
            (serde_json::to_vec(&texts)?, Vec::new())
        }
        Task::Write(purpose, edits) => {
            let mut written = write_here(&name, &bytes, purpose, edits, limits);
            let file = written.as_mut().map(|w| std::mem::take(&mut w.bytes));
            let file = file.unwrap_or_default();
            (serde_json::to_vec(&written)?, file)
        }
        Task::Probe | Task::Extract => {
            let document = read(&name, &bytes, &options);
            (serde_json::to_vec(&document)?, Vec::new())
        }
    };
    let mut output = std::io::stdout().lock();
    output.write_all(&answer)?;
    if !file.is_empty() {
        output.write_all(b"\n")?;
        output.write_all(&file)?;
    }
    output.flush()
}

/// Limits inherited by everything this process starts, tesseract included.
#[cfg(unix)]
fn restrict(memory: u64, time: Duration) -> std::io::Result<()> {
    use rustix::process::{setrlimit, Resource, Rlimit};
    let limit = |value| Rlimit {
        current: Some(value),
        maximum: Some(value),
    };
    setrlimit(Resource::As, limit(memory))?;
    // Several threads can share the work.
    setrlimit(Resource::Cpu, limit(time.as_secs().max(1) * 8))?;
    // No trace of the document in a crash file.
    setrlimit(Resource::Core, limit(0))?;
    // It writes to the pipe of the server, and to no file.
    setrlimit(Resource::Fsize, limit(0))?;
    setrlimit(Resource::Nofile, limit(256))?;
    // Nobody waits for the answer once the server is gone.
    #[cfg(target_os = "linux")]
    rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_: u64, _: Duration) -> std::io::Result<()> {
    Ok(())
}
