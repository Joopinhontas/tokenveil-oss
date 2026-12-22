//! One-shot use: text on standard input, the same text with tokens on standard
//! output. The mapping is forgotten: use the API to get the values back.

use std::io::{self, Read, Write};
use std::path::Path;

use anyhow::{Context, Result};
use tv_core::Session;

use crate::engine;

pub fn run(models: Option<&Path>, mask_amounts: bool) -> Result<()> {
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .context("standard input is not UTF-8 text")?;
    let engine = engine::load_for_command(models)?;
    let result = Session::new().anonymize_text(&engine, &text, &engine::options(mask_amounts))?;
    let mut output = io::stdout().lock();
    output.write_all(result.text.as_bytes())?;
    output.flush()?;
    for (entity, count) in &result.counts {
        eprintln!("{}: {count}", entity.as_str());
    }
    Ok(())
}
