//! Embeds the web application, built beforehand with `npm run build`, with the
//! compressed files that stand beside it.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SETTING: &str = "TOKENVEIL_WEB_DIST";
const PAGE: &str = "index.html";
/// Shown by a server built without the application. The API works.
const ABSENT: &str = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">\
    <title>TokenVeil</title><h1>TokenVeil</h1>\
    <p>This server was built without the web application. The API is available.</p></html>\n";

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-env-changed={SETTING}");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
    let source = env::var_os(SETTING).map_or(root, PathBuf::from);
    println!("cargo:rerun-if-changed={}", source.display());

    let mut table = String::from("&[\n");
    let mut files = Vec::new();
    if source.join(PAGE).is_file() {
        list(&source, "", &mut files)?;
    }
    files.sort();
    for (name, path) in &files {
        if name.ends_with(".br") || name.ends_with(".gz") {
            continue;
        }
        let compressed = |extension: &str| {
            let name = format!("{name}.{extension}");
            files.iter().find(|(other, _)| *other == name).map_or_else(
                || "None".to_owned(),
                |(_, path)| format!("Some(include_bytes!({path:?}))"),
            )
        };
        let (brotli, gzip) = (compressed("br"), compressed("gz"));
        add(
            &mut table,
            name,
            &format!("include_bytes!({path:?})"),
            &brotli,
            &gzip,
        );
    }
    if files.is_empty() {
        add(
            &mut table,
            PAGE,
            &format!("{ABSENT:?}.as_bytes()"),
            "None",
            "None",
        );
    }
    table.push(']');
    let out = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("OUT_DIR is missing"))?;
    fs::write(Path::new(&out).join("web.rs"), table)
}

fn add(table: &mut String, name: &str, plain: &str, brotli: &str, gzip: &str) {
    // Writing to a text cannot fail.
    let _ = writeln!(
        table,
        "File {{ name: {name:?}, plain: {plain}, brotli: {brotli}, gzip: {gzip} }},"
    );
}

/// Names use `/` and are relative to the directory of the build.
fn list(directory: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            list(&entry.path(), &format!("{name}/"), files)?;
        } else {
            files.push((name, entry.path().canonicalize()?));
        }
    }
    Ok(())
}
