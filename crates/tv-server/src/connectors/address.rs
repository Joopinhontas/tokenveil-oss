//! Which addresses a connector may reach.
//!
//! Its server, and whatever that server names, could lead inside the network
//! of the company. Only public addresses are reached, except for the exact
//! hosts that an administrator allowed. The check is made on the addresses of
//! the very lookup used to connect, so a name cannot change in between.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

use super::Trouble;

const CONNECT: Duration = Duration::from_secs(5);
/// Above this many sets of allowed hosts, the clients are built again.
const CLIENTS: usize = 64;

/// The exact hosts of the internal network that one connector may reach.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Inside(Arc<[String]>);

fn plain(host: &str) -> String {
    host.trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

impl Inside {
    pub fn new(hosts: &[String]) -> Self {
        Self(hosts.iter().map(|host| plain(host)).collect())
    }

    fn allows(&self, host: &str) -> bool {
        self.0.contains(&plain(host))
    }

    /// Whether a request may go to this address. Names are checked again when
    /// they are resolved.
    pub fn check(&self, url: &Url) -> Result<(), Trouble> {
        let host = url.host_str().ok_or(Trouble::Address)?;
        let allowed = self.allows(host);
        let here = match url.host() {
            Some(Host::Domain(name)) => plain(name) == "localhost",
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };
        let encrypted = url.scheme() == "https" || (url.scheme() == "http" && here && allowed);
        let bare = url.username().is_empty() && url.password().is_none();
        if !encrypted || !bare || tv_providers::check_host(url).is_err() {
            return Err(Trouble::Address);
        }
        let literal = match url.host() {
            Some(Host::Ipv4(ip)) => Some(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => Some(IpAddr::V6(ip)),
            _ => None,
        };
        match literal {
            Some(ip) if !allowed && !is_public(ip) => Err(Trouble::Address),
            _ => Ok(()),
        }
    }
}

/// Reachable from anywhere, so that reaching it from here gives nothing more.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 198 && (b == 18 || b == 19))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        // Azure serves its machines there.
        || ip == Ipv4Addr::new(168, 63, 129, 16))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let v4 = |high: u16, low: u16| Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    match s {
        // An IPv4 address in another coat.
        [0, 0, 0, 0, 0, 0xffff, high, low] => is_public_v4(v4(high, low)),
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] => is_public_v4(v4(high, low)),
        [0x2002, high, low, ..] => is_public_v4(v4(high, low)),
        // Teredo, then documentation.
        [0x2001, 0, ..] | [0x2001, 0xdb8, ..] | [0x3fff, 0..=0xfff, ..] => false,
        _ => s[0] & 0xe000 == 0x2000,
    }
}

#[derive(Debug, thiserror::Error)]
#[error("this address is inside the network")]
struct Forbidden;

struct Resolver(Inside);

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allowed = self.0.allows(name.as_str());
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            let serves_machines = |ip: IpAddr| {
                let url = Url::parse(&format!("http://{}/", SocketAddr::new(ip, 80)));
                url.map_or(true, |url| tv_providers::check_host(&url).is_err())
            };
            let refused = |ip: IpAddr| serves_machines(ip) || (!allowed && !is_public(ip));
            if found.iter().any(|address| refused(address.ip())) {
                return Err(Forbidden.into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Whether a request failed because of the address behind a name.
pub fn was_forbidden(error: &reqwest::Error) -> bool {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if error.is::<Forbidden>() {
            return true;
        }
        cause = error.source();
    }
    false
}

/// One HTTP client for each set of allowed hosts.
#[derive(Default)]
pub struct Clients(Mutex<HashMap<Inside, reqwest::Client>>);

impl Clients {
    pub fn get(&self, inside: &Inside) -> Result<reqwest::Client, Trouble> {
        let mut clients = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(client) = clients.get(inside) {
            return Ok(client.clone());
        }
        let failed = |error: &dyn std::fmt::Display| {
            tracing::error!(%error, "the client of the connectors cannot start");
            Trouble::Unreachable
        };
        let tls = crate::tls::client_config().map_err(|error| failed(&error))?;
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .dns_resolver(Resolver(inside.clone()))
            // A proxy would resolve the names itself, out of reach.
            .no_proxy()
            // A redirect could lead a token or a value to another host.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT)
            .user_agent("tokenveil")
            .build()
            .map_err(|error| failed(&error))?;
        if clients.len() >= CLIENTS {
            clients.clear();
        }
        clients.insert(inside.clone(), client.clone());
        Ok(client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(inside: &Inside, url: &str) -> bool {
        inside.check(&Url::parse(url).unwrap()).is_ok()
    }

    #[test]
    fn the_internal_network_is_closed_in_every_notation() {
        let nobody = Inside::default();
        assert!(ok(&nobody, "https://mcp.example.com/mcp"));
        assert!(ok(&nobody, "https://8.8.8.8/mcp"));
        for url in [
            "http://mcp.example.com/mcp",
            "ftp://mcp.example.com/",
            "https://me:secret@mcp.example.com/",
            "https://127.0.0.1/",
            "https://2130706433/",
            "https://0x7f.1/",
            "https://10.0.0.1/",
            "https://172.16.3.4/",
            "https://192.168.1.10/",
            "https://100.64.0.1/",
            "https://198.18.0.1/",
            "https://0.0.0.0/",
            "https://169.254.169.254/",
            "https://metadata.google.internal/",
            "https://[::1]/",
            "https://[::]/",
            "https://[fd00::1]/",
            "https://[fe80::1]/",
            "https://[::ffff:10.0.0.1]/",
            "https://[64:ff9b::a00:1]/",
            "https://[2002:a00:1::]/",
            "https://[2001:0:1::1]/",
        ] {
            assert!(!ok(&nobody, url), "{url}");
        }
    }

    #[test]
    fn an_exact_host_can_be_allowed() {
        let inside = Inside::new(&[
            "192.168.1.10".into(),
            " MCP.lan. ".into(),
            "127.0.0.1".into(),
        ]);
        assert!(ok(&inside, "https://192.168.1.10/mcp"));
        assert!(ok(&inside, "https://mcp.lan/mcp"));
        assert!(ok(&inside, "http://127.0.0.1:9000/mcp"), "this machine");
        for url in [
            "https://192.168.1.11/",
            "http://192.168.1.10/mcp",
            "http://mcp.lan/mcp",
            "https://127.0.0.2/",
        ] {
            assert!(!ok(&inside, url), "{url}");
        }
        // Where clouds serve the credentials of their machines: never.
        let metadata = Inside::new(&["169.254.169.254".into()]);
        assert!(!ok(&metadata, "https://169.254.169.254/"));
    }

    #[tokio::test]
    async fn a_name_is_judged_by_its_address() {
        let resolve = |inside: Inside, name: &str| Resolver(inside).resolve(name.parse().unwrap());
        let refused = resolve(Inside::default(), "localhost").await.err().unwrap();
        assert!(refused.is::<Forbidden>());
        let allowed = Inside::new(&["localhost".into()]);
        assert!(resolve(allowed, "localhost").await.is_ok());
        let metadata = Inside::new(&["169.254.169.254".into()]);
        let refused = resolve(metadata, "169.254.169.254").await.err().unwrap();
        assert!(refused.is::<Forbidden>());
    }

    #[tokio::test]
    async fn the_client_says_why_it_did_not_connect() {
        let client = Clients::default().get(&Inside::default()).unwrap();
        let error = client.get("https://localhost:1/").send().await.unwrap_err();
        assert!(was_forbidden(&error), "{error:?}");
    }
}
