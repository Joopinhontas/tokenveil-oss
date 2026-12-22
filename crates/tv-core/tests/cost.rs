//! Cost of one request on a long coding session. Not run by default:
//! `cargo test -p tv-core --release --test cost -- --ignored --nocapture`.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::*;
use tv_core::*;

/// Deterministic filler that looks like code and prose.
fn filler(seed: usize, bytes: usize) -> String {
    let words = [
        "let", "value", "=", "config", ".", "get", "(", ")", ";", "\n", "return", "if", "else",
        "the", "request", "session", "<div>", "a < b", "&&", "fn", "main", "{", "}", "user",
    ];
    let mut out = String::with_capacity(bytes + 16);
    let mut state = seed as u64 + 1;
    while out.len() < bytes {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push_str(words[(state >> 33) as usize % words.len()]);
        out.push(' ');
    }
    out
}

#[test]
#[ignore = "measurement, run on demand in release mode"]
fn cost_of_a_request_on_a_long_session() {
    let engine = rules(&[("ID", "id[0-9]{5}x", 0.9)]);
    let options = DetectOptions::default();
    for values in [100usize, 1_000, 5_000, 20_000] {
        let mut session = Session::new();
        let known: String = (0..values).map(|i| format!("id{i:05}x ")).collect();
        session.anonymize_text(&engine, &known, &options).unwrap();

        // 400 KB of history in 200 blocks, with known values spread in it.
        let texts: Vec<String> = (0..200)
            .map(|i| {
                format!(
                    "{} id{:05}x {}",
                    filler(i, 1000),
                    i % values,
                    filler(i + 7, 1000)
                )
            })
            .collect();
        let start = Instant::now();
        let batch: Vec<Detected<'_>> = texts
            .iter()
            .map(|text| Detected {
                text,
                spans: Vec::new(),
            })
            .collect();
        let out = session.anonymize(&batch, &options).unwrap();
        let anonymize = start.elapsed();

        let sent: String = out.iter().map(|a| a.text.as_str()).collect();
        let start = Instant::now();
        let restored = session.restore(&sent, Escape::None, &RestorePolicy::everything());
        let restore = start.elapsed();
        assert_eq!(
            restored.text.len(),
            texts.iter().map(String::len).sum::<usize>()
        );

        let start = Instant::now();
        let stored = serde_json::to_string(&session).unwrap();
        let _: Session = serde_json::from_str(&stored).unwrap();
        let storage = start.elapsed();

        println!(
            "{values:>6} values, {} KB: anonymize {anonymize:?}, restore {restore:?}, \
             save+load {storage:?} ({} KB)",
            sent.len() / 1024,
            stored.len() / 1024
        );
    }
}
