//! Prints the script of the company server, to read it or to try it:
//! `cargo run -p tv-clients --example script -- claude-code windows connect https://tokenveil.example.com/gateway`
#![allow(clippy::print_stdout)]

use tv_clients::{script, Action, Client, Error, System};

fn main() -> Result<(), Error> {
    let given: Vec<String> = std::env::args().skip(1).collect();
    let is = |index: usize, word: &str| given.get(index).is_some_and(|given| given == word);
    let client = if is(0, "codex") {
        Client::Codex
    } else {
        Client::ClaudeCode
    };
    let system = if is(1, "windows") {
        System::Windows
    } else {
        System::Unix
    };
    let action = if is(2, "disconnect") {
        Action::Disconnect
    } else {
        Action::Connect
    };
    print!(
        "{}",
        script(client, system, action, given.get(3).map(String::as_str))?
    );
    Ok(())
}
