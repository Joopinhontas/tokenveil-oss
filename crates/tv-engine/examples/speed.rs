//! Speed of the engine on one text, cold then with a warm cache, and the most
//! memory the process has used.
//!
//!     cargo run --release -p tv-engine --example speed -- MODELS [THREADS] [LEVEL] [TERMS] < text
//!
//! TERMS is a number of terms declared by the organisation, invented here.

use std::io::Read;
use std::time::Instant;

use tv_core::{DetectOptions, Detected, EngineError, EntityType};
use tv_engine::{DefaultEngine, EngineConfig};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let usage = "usage: speed MODELS [THREADS] [light|default|maximum] [TERMS]";
    let mut config = EngineConfig::new(arguments.next().ok_or(usage)?);
    if let Some(threads) = arguments.next() {
        config.threads = threads.parse()?;
    }
    if let Some(level) = arguments.next() {
        config.level = level.parse().map_err(|_| usage)?;
    }
    let terms = arguments.next().map_or(Ok(0), |number| number.parse())?;
    let options = DetectOptions {
        custom_terms: (0..terms).map(declared).collect::<Result<_, _>>()?,
        ..DetectOptions::default()
    };
    let start = Instant::now();
    let engine = DefaultEngine::load(&config)?;
    println!(
        "loaded in {:.1} s, {}",
        start.elapsed().as_secs_f64(),
        memory()
    );
    // The first text of a process also pays for reading the dictionaries.
    let first = "Sent by Ada Lovelace to the team in Leeds, see ticket 4471.";
    let start = Instant::now();
    Detected::detect(&engine, first, &DetectOptions::default())?;
    println!("first text in {:.2} s", start.elapsed().as_secs_f64());
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    for state in ["cold", "warm", "again"] {
        let (start, used) = (Instant::now(), processor());
        let spans = Detected::detect(&engine, &text, &options)?.spans;
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "{state}: {:.1} KB, {} threads, {seconds:.2} s, {:.1} KB/s, {:.2} s of processor, {} spans, {}",
            text.len() as f64 / 1000.0,
            config.threads,
            text.len() as f64 / 1000.0 / seconds,
            processor() - used,
            spans.len(),
            memory()
        );
    }
    Ok(())
}

/// An invented name of one or two words.
fn declared(number: usize) -> Result<(String, EntityType), EngineError> {
    let word = |mut number: usize| {
        let mut word = String::new();
        for part in ["bra", "cle", "dro", "fin", "gal", "mor", "ten", "vis"] {
            word.push_str(part);
            word.push((b'a' + (number % 26) as u8) as char);
            number /= 26;
            if number == 0 && word.len() > 7 {
                break;
            }
        }
        word
    };
    let name = match number % 2 {
        0 => word(number),
        _ => format!("{} {}", word(number), word(number / 7)),
    };
    Ok((name, EntityType::new("CLIENT")?))
}

/// Processor time used so far, in seconds. Linux only, like the next one.
fn processor() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let fields = stat.rsplit(") ").next().unwrap_or_default();
    let ticks: f64 = fields
        .split(' ')
        .skip(11)
        .take(2)
        .filter_map(|n| n.parse::<f64>().ok())
        .sum();
    ticks / 100.0
}

fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let megabytes = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name)?.split_whitespace().next())
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or_default()
            / 1024
    };
    format!(
        "{} MB now, {} MB at most",
        megabytes("VmRSS:"),
        megabytes("VmHWM:")
    )
}
