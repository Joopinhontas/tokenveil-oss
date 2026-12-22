//! The whole command line, as the main binary can expose it. Used by the end-to-end suite.
//!
//! ```text
//! connect setup claude-code http://127.0.0.1:8610
//! connect setup codex https://tokenveil.example.com/gateway company < key
//! connect status
//! connect uninstall codex
//! ```

use std::error::Error;
use std::io::Read;
use std::process::ExitCode;

use tv_clients::{
    managed, setup, status, uninstall, Client, Connection, Environment, Key, Mode, System,
};

const USAGE: &str = "usage: connect setup|managed CLIENT ADDRESS [company|personal|local]\n       \
                     connect uninstall CLIENT\n       connect status";

fn client(name: &str) -> Result<Client, Box<dyn Error>> {
    [Client::ClaudeCode, Client::Codex]
        .into_iter()
        .find(|client| client.id() == name)
        .ok_or_else(|| "the client is claude-code or codex".into())
}

fn connection(address: &str, mode: Option<&str>) -> Result<Connection, Box<dyn Error>> {
    let mode = match mode {
        None | Some("local") => return Ok(Connection::new(address, Mode::Local, None)?),
        Some("company") => Mode::Company,
        Some("personal") => Mode::Personal,
        Some(_) => return Err(USAGE.into()),
    };
    let mut key = String::new();
    std::io::stdin().read_to_string(&mut key)?;
    Ok(Connection::new(address, mode, Some(Key::new(&key)?))?)
}

fn run(arguments: &[&str]) -> Result<ExitCode, Box<dyn Error>> {
    let environment = Environment::from_process()?;
    match arguments {
        ["setup", name, address, mode @ ..] => {
            let connection = connection(address, mode.first().copied())?;
            let plan = setup(client(name)?, &environment, &connection)?;
            println!("{plan}");
            plan.apply()?;
        }
        ["managed", name, address, mode @ ..] => {
            let connection = connection(address, mode.first().copied())?;
            let text = match client(name)? {
                Client::ClaudeCode => managed::claude_code(&connection, System::Unix)?,
                Client::Codex => managed::codex(&connection, System::Unix)?,
            };
            print!("{text}");
        }
        ["uninstall", name] => {
            let plan = uninstall(client(name)?, &environment)?;
            println!("{plan}");
            plan.apply()?;
        }
        ["status"] => {
            let mut exit = ExitCode::SUCCESS;
            for client in [Client::ClaudeCode, Client::Codex] {
                let status = status(client, &environment)?;
                match &status.gateway {
                    Some(gateway) if status.is_protected() => println!("{client}: {gateway}"),
                    Some(_) => println!("{client}: NOT PROTECTED"),
                    None => println!("{client}: not connected"),
                }
                for finding in &status.findings {
                    println!("  {:?}: {}", finding.level, finding.text);
                }
                if status.gateway.is_some() && !status.is_protected() {
                    exit = ExitCode::FAILURE;
                }
            }
            return Ok(exit);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    run(&arguments).unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::FAILURE
    })
}
