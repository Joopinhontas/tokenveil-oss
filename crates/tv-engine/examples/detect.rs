//! Runs the engine on a corpus and writes one result per line.
//!
//!     cargo run --release -p tv-engine --example detect -- MODELS < cases.jsonl > results.jsonl
//!
//! Input lines hold at least `{"id", "text"}`. Output lines hold the spans, the
//! text with numbered tokens, and the value behind each token, the format that
//! `tools/corpus/build.py judge` reads.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use serde_json::json;
use tv_core::{DetectOptions, Detected};
use tv_engine::{DefaultEngine, EngineConfig};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let usage = "usage: detect MODELS [light|maximum] [amounts]";
    let mut config = EngineConfig::new(arguments.next().ok_or(usage)?);
    let mut options = DetectOptions::default();
    for argument in arguments {
        match argument.as_str() {
            // Masks amounts of money too.
            "amounts" => options.disabled.clear(),
            level => config.level = level.parse().map_err(|_| usage)?,
        }
    }
    let engine = DefaultEngine::load(&config)?;
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let case: serde_json::Value = serde_json::from_str(&line?)?;
        let text = case["text"].as_str().ok_or("case without text")?;
        // Like the product: the core also shows the engine the decoded views.
        let mut spans = Detected::detect(&engine, text, &options)?.spans;
        spans.sort_by_key(|span| (span.start, span.end));
        let mut output = String::new();
        let mut mapping = BTreeMap::new();
        let mut cursor = 0;
        let mut merged: Vec<(usize, usize, String)> = Vec::new();
        for span in &spans {
            match merged.last_mut().filter(|last| span.start < last.1) {
                Some(last) => last.1 = last.1.max(span.end),
                None => merged.push((span.start, span.end, span.entity.as_str().to_owned())),
            }
        }
        for (index, (start, end, entity)) in merged.into_iter().enumerate() {
            let token = format!("<{entity}_{}>", index + 1);
            output.push_str(&text[cursor..start]);
            output.push_str(&token);
            mapping.insert(token, text[start..end].to_owned());
            cursor = end;
        }
        output.push_str(&text[cursor..]);
        let spans: Vec<_> = spans
            .iter()
            .map(|s| json!([s.start, s.end, s.entity.as_str(), s.score]))
            .collect();
        writeln!(
            out,
            "{}",
            json!({"id": case["id"], "output": output, "mapping": mapping, "spans": spans})
        )?;
    }
    Ok(())
}
