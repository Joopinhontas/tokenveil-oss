//! Text recognition, by the `tesseract` program when it is installed.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use image::GrayImage;

use crate::limits::Deadline;
use crate::{DocError, Excess};

/// How to reach tesseract.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Ocr {
    /// A name looked up in `PATH`, or a full path.
    pub program: PathBuf,
    /// Languages to read together. The ones that are not installed are
    /// ignored, as long as one is.
    pub languages: Vec<String>,
    /// Pages read at the same time, each on one processor.
    pub jobs: usize,
}

impl Default for Ocr {
    fn default() -> Self {
        Self {
            program: "tesseract".into(),
            languages: vec!["fra".to_owned(), "eng".to_owned()],
            jobs: std::thread::available_parallelism().map_or(1, |n| n.get().min(4)),
        }
    }
}

#[derive(Debug)]
pub(crate) enum OcrError {
    Missing,
    Failed,
    TooSlow,
}

impl OcrError {
    pub fn on(self, pages: Vec<usize>) -> DocError {
        match self {
            OcrError::Missing => DocError::OcrMissing { pages },
            OcrError::Failed => DocError::OcrFailed { pages },
            OcrError::TooSlow => DocError::Limit(Excess::Time),
        }
    }
}

/// Tesseract with the languages it can use.
pub(crate) struct Recognizer<'o> {
    ocr: &'o Ocr,
    languages: String,
}

impl<'o> Recognizer<'o> {
    pub fn find(ocr: &'o Ocr, deadline: Deadline) -> Result<Self, OcrError> {
        let mut command = Command::new(&ocr.program);
        command.arg("--list-langs");
        let installed = run(command, Vec::new(), deadline)?;
        let languages: Vec<&str> = ocr
            .languages
            .iter()
            .map(String::as_str)
            .filter(|wanted| installed.lines().any(|line| line.trim() == *wanted))
            .collect();
        if languages.is_empty() {
            return Err(OcrError::Missing);
        }
        Ok(Self {
            ocr,
            languages: languages.join("+"),
        })
    }

    pub fn jobs(&self) -> usize {
        self.ocr.jobs.max(1)
    }

    pub fn read(
        &self,
        picture: &GrayImage,
        dpi: Option<u32>,
        deadline: Deadline,
    ) -> Result<String, OcrError> {
        let mut command = Command::new(&self.ocr.program);
        command
            .args(["stdin", "stdout", "-l", &self.languages])
            .args(["--oem", "1", "--psm", "3"])
            // The pages are already shared between processors.
            .env("OMP_THREAD_LIMIT", "1");
        if let Some(dpi) = dpi {
            command.args(["--dpi", &dpi.to_string()]);
        }
        let mut input = format!("P5\n{} {}\n255\n", picture.width(), picture.height()).into_bytes();
        input.extend(stretch(picture));
        let text = run(command, input, deadline)?;
        Ok(text.replace('\u{c}', "").trim().to_owned())
    }
}

/// Spreads the greys over the whole range: pale scans are read better.
fn stretch(picture: &GrayImage) -> Vec<u8> {
    let pixels = picture.as_raw();
    let low = pixels.iter().copied().min().unwrap_or(0);
    let high = pixels.iter().copied().max().unwrap_or(255);
    let range = u32::from(high - low).max(1);
    pixels
        .iter()
        .map(|p| (u32::from(p - low) * 255 / range) as u8)
        .collect()
}

/// Runs a program to its end and returns what it wrote.
fn run(mut command: Command, input: Vec<u8>, deadline: Deadline) -> Result<String, OcrError> {
    const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // It may quote file names, never needed here.
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| OcrError::Missing)?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(OcrError::Failed);
    };
    std::thread::scope(|scope| {
        // A program that stops early closes the pipe: its status says why.
        scope.spawn(move || drop(stdin.write_all(&input)));
        let output = scope.spawn(move || {
            let mut output = Vec::new();
            stdout
                .take(MAX_OUTPUT)
                .read_to_end(&mut output)
                .map(|_| output)
        });
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if !deadline.is_over() => std::thread::sleep(Duration::from_millis(10)),
                _ => {
                    // Refused in the isolated reader, which may send no signal:
                    // this then waits until the server stops them both.
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(OcrError::TooSlow);
                }
            }
        };
        match output.join() {
            Ok(Ok(output)) if status.success() => Ok(String::from_utf8_lossy(&output).into_owned()),
            _ => Err(OcrError::Failed),
        }
    })
}
