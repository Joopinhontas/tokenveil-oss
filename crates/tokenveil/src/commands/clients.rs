//! Connection of Claude Code and Codex, delegated to `tv-clients`.

use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use clap::{Args, ValueEnum};
use reqwest::StatusCode;
use tv_clients::{Client, Connection, Environment, Key, Level, Mode, Offer, KEY_HEADER};

#[derive(Clone, Copy, ValueEnum)]
pub enum ClientName {
    ClaudeCode,
    Codex,
}

impl From<ClientName> for Client {
    fn from(name: ClientName) -> Self {
        match name {
            ClientName::ClaudeCode => Self::ClaudeCode,
            ClientName::Codex => Self::Codex,
        }
    }
}

/// Who pays for the model calls.
#[derive(Clone, Copy, ValueEnum)]
pub enum Account {
    /// The contract of your company. You only need your TokenVeil key.
    Company,
    /// Your own provider account, if your administrator allows it.
    Personal,
}

impl From<Account> for Mode {
    fn from(account: Account) -> Self {
        match account {
            Account::Company => Self::Company,
            Account::Personal => Self::Personal,
        }
    }
}

#[derive(Args)]
pub struct SetupOptions {
    client: ClientName,
    /// Address of TokenVeil: the server of your company, or `tokenveil
    /// gateway` on this machine.
    #[arg(default_value = "http://127.0.0.1:8610")]
    address: String,
    /// Account used through the server of your company. By default, the company
    /// contract if there is one.
    #[arg(long)]
    account: Option<Account>,
    /// Show the changes without making them.
    #[arg(long)]
    dry_run: bool,
}

pub async fn setup(options: &SetupOptions) -> Result<()> {
    let client = Client::from(options.client);
    let connection = if is_local_gateway(&options.address).await? {
        Connection::new(&options.address, Mode::Local, None)?
    } else {
        let address = company_gateway(&options.address);
        let key = read_key()?;
        // Checks the address before the key is sent to it.
        Connection::new(&address, Mode::Company, Some(Key::new(&key)?))?;
        let requested = options.account.map(Mode::from);
        let mode = offer(&address, &key).await?.choose(client, requested)?;
        eprintln!("Account: {mode}");
        Connection::new(&address, mode, Some(Key::new(&key)?))?
    };
    let environment = Environment::from_process()?;
    let plan = tv_clients::setup(client, &environment, &connection)?;
    println!("{plan}");
    if !options.dry_run {
        plan.apply()?;
    }
    Ok(())
}

/// Plain HTTP is only accepted on this machine, where a company server can also
/// run, for a trial. The gateway of one developer does not know `/gateway`, and
/// may not be started yet.
async fn is_local_gateway(address: &str) -> Result<bool> {
    if !address.starts_with("http://") {
        return Ok(false);
    }
    // Refuses another machine before anything is sent to it.
    Connection::new(address, Mode::Local, None)?;
    let modes = format!("{}/modes", company_gateway(address));
    let answer = http_client()?.get(modes).send().await;
    Ok(!answer.is_ok_and(|answer| answer.status() != StatusCode::NOT_FOUND))
}

/// Employees know the address of the application, not the path of its gateway.
fn company_gateway(address: &str) -> String {
    let address = address.trim_end_matches('/');
    let host = address.split_once("://").map_or(address, |(_, rest)| rest);
    if host.contains('/') {
        address.to_owned()
    } else {
        format!("{address}/gateway")
    }
}

/// Asks the server which accounts the holder of the key may use, which also
/// proves that the address and the key are right before anything is changed.
async fn offer(address: &str, key: &str) -> Result<Offer> {
    let answer = http_client()?
        .get(format!("{address}/modes"))
        .header(KEY_HEADER, key)
        .send()
        .await
        .map_err(|error| error.without_url())
        .with_context(|| format!("{address} does not answer"))?;
    let status = answer.status();
    ensure!(
        status != StatusCode::UNAUTHORIZED,
        "{address} does not accept this key: copy it again from your TokenVeil page"
    );
    let body: serde_json::Value = answer
        .json()
        .await
        .map_err(|_| anyhow::anyhow!("{address} is not a TokenVeil server ({status})"))?;
    if let Some(reason) = body.pointer("/error/message").and_then(|m| m.as_str()) {
        bail!("{reason}");
    }
    ensure!(
        status.is_success(),
        "{address} is not a TokenVeil gateway ({status})"
    );
    Ok(serde_json::from_value(body)?)
}

/// Never an option of the command: it would stay in the shell history and be
/// visible to every process.
fn read_key() -> Result<String> {
    if io::stdin().is_terminal() {
        eprintln!("Paste your TokenVeil key, then press Enter:");
    }
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

pub fn uninstall(client: ClientName) -> Result<()> {
    let environment = Environment::from_process()?;
    let plan = tv_clients::uninstall(client.into(), &environment)?;
    println!("{plan}");
    plan.apply()?;
    Ok(())
}

/// Fails when a connected client is not protected or cannot work, so that the
/// command can be used in a script.
pub async fn status() -> Result<ExitCode> {
    let environment = Environment::from_process()?;
    let mut exit = ExitCode::SUCCESS;
    for client in [Client::ClaudeCode, Client::Codex] {
        let status = tv_clients::status(client, &environment)?;
        let Some(gateway) = &status.gateway else {
            println!("{client}: not connected");
            continue;
        };
        let answers = answers(gateway).await?;
        if status.is_protected() && answers {
            println!("{client}: protected by {gateway}");
        } else {
            let problem = if status.is_protected() {
                "BROKEN"
            } else {
                "NOT PROTECTED"
            };
            println!("{client}: {problem}");
            exit = ExitCode::FAILURE;
        }
        for finding in &status.findings {
            let level = match finding.level {
                Level::Bypass => "bypass",
                Level::Broken => "broken",
                Level::Warning => "warning",
            };
            println!("  {level}: {}", finding.text);
        }
        if !answers {
            println!("  broken: {gateway} does not answer");
        }
    }
    Ok(exit)
}

/// The gateway accepts `HEAD` on the root of a provider without recording it.
async fn answers(gateway: &str) -> Result<bool> {
    let root = gateway.trim_end_matches("/v1");
    let answer = http_client()?.head(root).send().await;
    Ok(answer.is_ok_and(|answer| answer.status().is_success()))
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("cannot prepare the HTTPS client")
}

#[cfg(test)]
mod tests {
    use super::{company_gateway, is_local_gateway};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn the_address_of_the_application_is_enough() {
        for typed in [
            "https://ai.example.com",
            "https://ai.example.com/",
            "https://ai.example.com/gateway",
        ] {
            assert_eq!(company_gateway(typed), "https://ai.example.com/gateway");
        }
    }

    /// Answers one request with this status, and returns its own address.
    fn answering(status: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("its address");
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("one request");
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            let answer = format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\n\r\n");
            stream.write_all(answer.as_bytes()).expect("an answer");
        });
        format!("http://{address}")
    }

    #[tokio::test]
    async fn a_company_server_on_this_machine_is_not_the_local_gateway() {
        // As the program does at its start; another test may have done it.
        #[allow(deprecated)] // The alternative, aws-lc, needs cmake to build.
        let _ = rustls::crypto::ring::default_provider().install_default();

        let company = answering("401 Unauthorized");
        assert!(!is_local_gateway(&company).await.expect("accepted"));

        let local = answering("404 Not Found");
        assert!(is_local_gateway(&local).await.expect("accepted"));

        // Not started yet.
        let closed = "http://127.0.0.1:1";
        assert!(is_local_gateway(closed).await.expect("accepted"));

        let elsewhere = "http://ai.example.com";
        assert!(is_local_gateway(elsewhere).await.is_err());
    }
}
