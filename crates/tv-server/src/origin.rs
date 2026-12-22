//! Where a request comes from, seen through the reverse proxies.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;

use axum::extract::ConnectInfo;
use axum::extract::Request;
use axum::http::{header, HeaderMap, Method};
use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use url::Url;

use crate::state::ServerState;

/// Facts about the sender, stored in the request extensions.
#[derive(Debug, Clone)]
pub struct Origin {
    pub address: IpAddr,
    /// The browser reached the application over HTTPS.
    pub https: bool,
    /// Name and port typed in the browser, as far as the headers tell.
    pub host: String,
    /// Sent by a page of another site.
    pub cross_site: bool,
}

/// Where a reverse proxy is when nothing names it: on this machine, or in a
/// container beside this one. A private address is not enough: an employee of
/// the same network would be believed when he writes `X-Forwarded-*` himself.
pub fn default_proxies() -> Vec<IpNet> {
    let in_container = ["/.dockerenv", "/run/.containerenv"]
        .iter()
        .any(|mark| Path::new(mark).exists());
    // On a machine of the company network, the network beside is the employees.
    let routes = in_container
        .then(|| fs::read_to_string("/proc/net/route").ok())
        .flatten();
    proxies_beside(routes.as_deref().unwrap_or_default())
}

/// This machine, and the private networks of `/proc/net/route` that it is
/// directly on: those of its containers. Docker keeps the address of whoever
/// comes from outside, so an employee is not there.
fn proxies_beside(routes: &str) -> Vec<IpNet> {
    let mut proxies: Vec<IpNet> = vec![
        Ipv4Net::new_assert(Ipv4Addr::LOCALHOST, 8).trunc().into(),
        Ipv6Net::new_assert(Ipv6Addr::LOCALHOST, 128).into(),
    ];
    proxies.extend(routes.lines().filter_map(own_network));
    proxies
}

/// `Iface Destination Gateway Flags RefCnt Use Metric Mask ...`, the addresses
/// in hexadecimal as the processor reads their four bytes.
fn own_network(line: &str) -> Option<IpNet> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    let address = |field: usize| {
        let number = u32::from_str_radix(fields.get(field)?, 16).ok()?;
        Some(Ipv4Addr::from(number.to_ne_bytes()))
    };
    let (network, gateway, mask) = (address(1)?, address(2)?, address(7)?);
    let network = Ipv4Net::with_netmask(network, mask).ok()?;
    let private = network.network().is_private() && network.broadcast().is_private();
    (gateway.is_unspecified() && private).then(|| network.into())
}

impl Origin {
    pub fn of(request: &Request, state: &ServerState) -> Self {
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |info| {
                info.0.ip().to_canonical()
            });
        let trusted = |address: &IpAddr| state.proxies().iter().any(|net| net.contains(address));
        let headers = request.headers();
        let behind_proxy = trusted(&peer);

        let address = if behind_proxy {
            client_address(headers, trusted).unwrap_or(peer)
        } else {
            peer
        };
        let forwarded = |name: &str| {
            let value = headers.get_all(name).iter().next_back()?.to_str().ok()?;
            behind_proxy.then(|| value.rsplit(',').next().unwrap_or(value).trim())
        };
        let host = forwarded("x-forwarded-host")
            .or_else(|| headers.get(header::HOST)?.to_str().ok())
            .or_else(|| request.uri().authority().map(|a| a.as_str()))
            .unwrap_or_default();
        let page = headers
            .get(header::ORIGIN)
            .and_then(|value| Url::parse(value.to_str().ok()?).ok());
        let same_host = page
            .as_ref()
            .is_some_and(|page| is_same_host(page, host) || state.is_public_url(page));

        let https = state.serves_https()
            || forwarded("x-forwarded-proto").is_some_and(|p| p.eq_ignore_ascii_case("https"))
            || (same_host && page.as_ref().is_some_and(|page| page.scheme() == "https"));
        Self {
            address,
            https,
            host: host.to_owned(),
            cross_site: is_cross_site(request.method(), headers, same_host),
        }
    }
}

/// Last address that no trusted proxy added. What stands before it was written
/// by the client and proves nothing.
fn client_address(headers: &HeaderMap, trusted: impl Fn(&IpAddr) -> bool) -> Option<IpAddr> {
    let mut last = None;
    for value in headers.get_all("x-forwarded-for").iter().rev() {
        for part in value.to_str().ok()?.rsplit(',') {
            let Ok(address) = part.trim().parse::<IpAddr>() else {
                return last;
            };
            last = Some(address.to_canonical());
            if !trusted(&address.to_canonical()) {
                return last;
            }
        }
    }
    last
}

fn is_same_host(page: &Url, host: &str) -> bool {
    // The scheme only decides which default port is left out.
    Url::parse(&format!("{}://{host}", page.scheme())).is_ok_and(|target| {
        target.host() == page.host()
            && target.port_or_known_default() == page.port_or_known_default()
    })
}

/// Browsers say where a request comes from with `Sec-Fetch-Site`, or at least
/// with `Origin` on plain HTTP. Other clients send neither and hold no cookie
/// that a page could abuse.
fn is_cross_site(method: &Method, headers: &HeaderMap, same_host: bool) -> bool {
    if method.is_safe() {
        return false;
    }
    if let Some(site) = headers.get("sec-fetch-site") {
        return site != "same-origin" && site != "none";
    }
    headers.contains_key(header::ORIGIN) && !same_host
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(name, value)| {
                (
                    header::HeaderName::from_static(name),
                    value.parse().unwrap(),
                )
            })
            .collect()
    }

    /// What every private address was believed for before.
    fn private_networks() -> Vec<IpNet> {
        [
            "127.0.0.0/8",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "192.168.0.0/16",
        ]
        .iter()
        .map(|net| net.parse().unwrap())
        .collect()
    }

    #[test]
    fn only_the_networks_of_the_containers_are_beside() {
        // A container of Docker, then a machine of the company network.
        let container =
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
            eth0\t00000000\t010012AC\t0003\t0\t0\t0\t00000000\t0\t0\t0\n\
            eth0\t000012AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0\n\
            eth1\t00007112\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0\n\
            eth2\t0000000A\t00000000\t0001\t0\t0\t0\t000000FE\t0\t0\t0\n";
        let believed = |routes, peer: &str| {
            let peer: IpAddr = peer.parse().unwrap();
            proxies_beside(routes).iter().any(|net| net.contains(&peer))
        };
        for (peer, expected) in [
            ("127.0.0.1", true),
            ("::1", true),
            // The proxy of the same network, and the machine that holds both.
            ("172.18.0.3", true),
            ("172.18.0.1", true),
            // An employee, a public network, and one that is larger than private.
            ("192.168.1.50", false),
            ("172.17.0.1", false),
            ("18.113.0.7", false),
            ("10.0.0.7", false),
        ] {
            assert_eq!(believed(container, peer), expected, "{peer}");
        }
        for peer in ["192.168.1.50", "172.18.0.3", "10.0.0.7"] {
            assert!(!believed("", peer), "{peer}");
        }
        assert!(believed("", "127.0.0.1") && believed("not a table\n\n", "::1"));
    }

    #[test]
    fn forged_forwarded_addresses_are_ignored() {
        let proxies = private_networks();
        let trusted = |ip: &IpAddr| proxies.iter().any(|net| net.contains(ip));
        let address = |value| client_address(&headers(&[("x-forwarded-for", value)]), trusted);
        let parse = |ip: &str| Some(ip.parse().unwrap());
        assert_eq!(address("203.0.113.7"), parse("203.0.113.7"));
        assert_eq!(
            address("1.2.3.4, 203.0.113.7, 10.0.0.2"),
            parse("203.0.113.7")
        );
        assert_eq!(address("192.168.1.5"), parse("192.168.1.5"));
        assert_eq!(address("nonsense"), None);
    }

    #[test]
    fn unsafe_requests_from_other_sites_are_spotted() {
        let cross = |pairs: &[(&'static str, &str)], same_host| {
            is_cross_site(&Method::POST, &headers(pairs), same_host)
        };
        assert!(cross(&[("sec-fetch-site", "cross-site")], false));
        assert!(cross(&[("sec-fetch-site", "same-site")], true));
        assert!(!cross(&[("sec-fetch-site", "same-origin")], false));
        assert!(cross(&[("origin", "https://evil.example")], false));
        assert!(cross(&[("origin", "null")], false));
        assert!(!cross(&[("origin", "https://veil.example")], true));
        assert!(!cross(&[], false));
        let get = headers(&[("sec-fetch-site", "cross-site")]);
        assert!(!is_cross_site(&Method::GET, &get, false));
    }

    #[test]
    fn hosts_are_compared_with_their_port() {
        let same = |page: &str, host| is_same_host(&Url::parse(page).unwrap(), host);
        assert!(same("https://veil.example", "veil.example"));
        assert!(same("https://veil.example", "veil.example:443"));
        assert!(same("http://127.0.0.1:8620", "127.0.0.1:8620"));
        assert!(!same("http://127.0.0.1:8621", "127.0.0.1:8620"));
        assert!(!same("https://veil.example.evil", "veil.example"));
    }
}
