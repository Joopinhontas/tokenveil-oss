//! Addresses and names of machines.

use std::net::{Ipv4Addr, Ipv6Addr};

use crate::handles::is_unknown_account;
use crate::hosts::{is_internal, is_machine, is_public};
use crate::keys::is_shared_account;
use crate::rule::{whole, Match, Rule};

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "private IPv4 address",
        entity: "IP_INTERNAL",
        pattern: IPV4,
        check: |m| address(m).is_some_and(|ip| is_private(&ip)),
        finds: &[
            ("http://10.79.43.119:8080/admin", "10.79.43.119"),
            ("inet 192.168.1.20/24 brd", "192.168.1.20"),
        ],
        ignores: &[
            "127.0.0.1",
            "10.0.0.0.1",
            "v10.2.3.4",
            "10.300.1.1",
            "version 10.1.2.3",
        ],
    },
    Rule {
        name: "public IPv4 address",
        entity: "IP_ADDRESS",
        pattern: IPV4,
        check: |m| address(m).is_some_and(|ip| !is_private(&ip)),
        finds: &[
            ("from 94.169.3.140 - -", "94.169.3.140"),
            ("[51.15.20.3]:22", "51.15.20.3"),
        ],
        ignores: &[
            "bind 0.0.0.0:80",
            "mask 255.255.255.0",
            "upgrade from v1.2.3.4 to 2.0.0",
            "dns 8.8.8.8",
            "group 224.0.0.251",
            "Chrome/120.0.6099.109 Safari",
        ],
    },
    Rule {
        name: "defanged IPv4 address",
        entity: "IP_ADDRESS",
        pattern: r"(?-u:\b)\d{1,3}(?:(?:\[\.\]|\(\.\)|\[dot\]|\{\.\}| dot )\d{1,3}){3}(?-u:\b)",
        check: whole,
        finds: &[("ioc 85[.]134[.]92[.]155", "85[.]134[.]92[.]155")],
        ignores: &["1[.]2[.]3"],
    },
    Rule {
        name: "IPv6 address",
        entity: "IP_ADDRESS",
        pattern: r"(?:[0-9A-Fa-f]{0,4}:){2,7}(?:[0-9A-Fa-f]{1,4}|:)?",
        check: |m| {
            let value = m.value();
            let parsed: Option<Ipv6Addr> = value.parse().ok();
            let edge = |c: char| c.is_alphanumeric() || c == ':' || c == '_';
            parsed.is_some_and(|ip| !ip.is_loopback() && !ip.is_unspecified())
                && value.contains(|c: char| c.is_ascii_digit())
                && !m.before(4).ends_with(edge)
                && !m.after(4).starts_with(edge)
        },
        finds: &[
            (
                "peer 2001:db8:6e6a:a689:c150:ffb0:3d0b:a547 down",
                "2001:db8:6e6a:a689:c150:ffb0:3d0b:a547",
            ),
            (
                "inet6 fe80::1ff:fe23:4567:890a/64",
                "fe80::1ff:fe23:4567:890a",
            ),
        ],
        ignores: &["std::mem::swap", "at 10:20:30", "::1", "a::b", "Foo::B2"],
    },
    Rule {
        name: "MAC address",
        entity: "MAC_ADDRESS",
        pattern: r"(?-u:\b)(?:(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}|(?:[0-9A-Fa-f]{2}-){5}[0-9A-Fa-f]{2}|(?:[0-9A-Fa-f]{4}\.){2}[0-9A-Fa-f]{4})(?-u:\b)",
        check: |m| {
            let hex: String = m.value().chars().filter(char::is_ascii_hexdigit).collect();
            let uniform = hex
                .bytes()
                .all(|b| b.eq_ignore_ascii_case(&hex.as_bytes()[0]));
            !uniform
                && !m.before(1).ends_with([':', '-', '.'])
                && !m.after(1).starts_with([':', '-'])
                // Four groups of four digits are a card.
                && !(m.after(1) == "." && m.after(2).ends_with(|c: char| c.is_ascii_digit()))
        },
        finds: &[
            ("dev 51:f3:db:4e:a9:74 up", "51:f3:db:4e:a9:74"),
            ("arp 1f2c.ba02.f26d vlan 12", "1f2c.ba02.f26d"),
            ("Physical: 00-1B-44-11-3A-B7", "00-1B-44-11-3A-B7"),
        ],
        ignores: &[
            "ff:ff:ff:ff:ff:ff",
            "SHA 51:f3:db:4e:a9:74:aa:bb",
            "1234.5678.90",
        ],
    },
    Rule {
        name: "internal host name",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)(?:[A-Za-z0-9_](?:[A-Za-z0-9_-]*[A-Za-z0-9_])?\.){1,6}(?:local|internal|intranet|lan|corp|home|private|intra|localdomain|ad|prod|dev)(?-u:\b)",
        check: is_internal_name,
        finds: &[
            ("ssh srv-khxao-02.corp.local", "srv-khxao-02.corp.local"),
            ("https://wiki.acme.internal/x", "wiki.acme.internal"),
            ("ping nas.lan", "nas.lan"),
        ],
        ignores: &[
            "settings.local.json",
            "cp .env.local x",
            "host.docker.internal",
            "process.env.dev",
            "config.prod",
            "svc.cluster.local",
        ],
    },
    Rule {
        name: "machine name",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)[A-Za-z]{2,12}(?:-[A-Za-z0-9]{1,16}){0,4}-?\d{1,4}(?-u:\b)",
        check: |m| {
            let value = m.value();
            let lower = value.to_ascii_lowercase();
            let free = !m
                .before(4)
                .ends_with(|c: char| c.is_alphanumeric() || "_-./@".contains(c))
                && !m.after(1).starts_with(['_', '-', '/', '(', '=']);
            let version = matches!(m.after(2).as_bytes(), [b'.', b'0'..=b'9']);
            let server = lower.starts_with("srv") || lower.starts_with("svr");
            free && !version && (server || value.contains('-') && is_machine(value))
        },
        finds: &[
            ("le serveur srv-db-01 est lent", "srv-db-01"),
            ("SRVAD02 rebooted", "SRVAD02"),
        ],
        ignores: &["node18", "utf-8", "web3", "app-1.2", "/srv/web-01/"],
    },
    Rule {
        name: "machine named after its user",
        entity: "HOSTNAME",
        pattern: r"(?i)(?-u:\b)(?P<v>(?:laptop|pc|desktop|macbook(?:-pro|-air)?|mbp|imac|workstation|portable|poste|thinkpad|iphone|ipad)-(?:de-|of-)?[a-z][a-z0-9-]{3,30})(?-u:\b)",
        check: |m| m.is_whole() && m.value().rsplit('-').next().is_some_and(is_unknown_account),
        finds: &[("Received: from pc-pzhqyps ([10.1.2.3])", "pc-pzhqyps")],
        ignores: &["pc-portable", "desktop-environment", "laptop-charger"],
    },
    Rule {
        name: "host of a shell prompt",
        entity: "HOSTNAME",
        pattern: r"(?m)^\[?[a-z_][\w.-]*@(?P<v>[A-Za-z0-9][\w.-]*)(?::| )[~/][^\s$#]*\]?[$#](?: |$)",
        check: |m| !matches!(m.value(), "localhost" | "host" | "hostname"),
        finds: &[
            ("root@vegeta:~# ls", "vegeta"),
            ("[jd@atlas ~]$ ls", "atlas"),
        ],
        ignores: &["root@localhost:~# ls"],
    },
    Rule {
        name: "host of a syslog line",
        entity: "HOSTNAME",
        pattern: r"(?m)^(?:<\d+>)?(?:[A-Z][a-z]{2} [ \d]\d \d\d:\d\d:\d\d|\d{4}-\d\d-\d\dT[\d:.]+(?:Z|[+-]\d\d:?\d\d)) (?P<v>[A-Za-z][\w.-]{1,}) [\w./()-]+(?:\[\d+\])?: ",
        check: |m| !matches!(m.value(), "localhost" | "INFO" | "WARN" | "ERROR" | "DEBUG"),
        finds: &[("Jun 10 10:00:00 vegeta sshd[812]: Accepted", "vegeta")],
        ignores: &["2024-06-01T10:15:30Z INFO main: started"],
    },
    Rule {
        name: "host given to a database client",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)(?:psql|pg_dump|pg_restore|pg_basebackup|mysql|mysqldump|mysqladmin|mariadb|mariadb-dump|redis-cli|mongo|mongosh|mongodump|clickhouse-client|sqlcmd|bcp|ldapsearch|ldapmodify|cqlsh)(?-u:\b)[^\n|;&]*?[ \t](?:-[hHS]|--host(?:name)?)(?:[ \t]*=?[ \t]*)(?:ldaps?://|tcp:)?(?P<v>[A-Za-z][A-Za-z0-9-]*(?:\.[A-Za-z0-9-]+)*)(?:[\s:,/]|$)",
        check: |m| {
            !matches!(
                m.value(),
                "localhost" | "host" | "hostname" | "db" | "postgres" | "mysql"
            )
        },
        finds: &[
            (
                "psql -h db-prod.vauban.example -U crm",
                "db-prod.vauban.example",
            ),
            ("mysqldump -u root --host=sql01 paie", "sql01"),
        ],
        ignores: &["psql -h localhost", "mysql -h $DB_HOST", "psql --help"],
    },
    Rule {
        name: "host of a remote command",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)(?:ssh|scp|rsync|sftp|mosh|ssh-copy-id)(?-u:\b)[^\n|;]*?\s(?:[\w.-]+@)(?P<v>[A-Za-z][\w-]*(?:\.[\w-]+)*)",
        check: |m| {
            !is_public(m.value())
                && !matches!(m.value(), "host" | "server" | "hostname" | "localhost")
        },
        finds: &[("scp f.txt deploy@vegeta:/tmp", "vegeta")],
        ignores: &["ssh -T git@github.com", "ssh user@host"],
    },
    Rule {
        name: "Windows share",
        entity: "HOSTNAME",
        pattern: r"(?:^|[\s\x22'(=])\\\\(?P<v>[A-Za-z][\w.-]{1,})\\[\w$]",
        check: |m| !matches!(m.value(), "server" | "localhost"),
        finds: &[(r"open \\FILER02\compta$ now", "FILER02")],
        ignores: &[r"\\server\share", r"C:\\Users\\x"],
    },
    Rule {
        name: "user of a remote command or prompt",
        entity: "SYSTEM_USER",
        pattern: r"(?m)(?:(?-u:\b)(?:ssh|scp|rsync|sftp|mosh|ssh-copy-id)(?-u:\b)[^\n|;]*?\s|^\[?)(?P<v>[a-z_][\w.-]{1,})@[A-Za-z0-9][\w.-]*(?:[: ]|$)",
        check: |m| !is_shared_account(m.value()),
        finds: &[
            ("ssh jdupont@10.1.2.3 ls", "jdupont"),
            ("mlefevre@vegeta:~$ ls", "mlefevre"),
        ],
        ignores: &["ssh root@h", "ssh git@github.com"],
    },
];

const IPV4: &str = r"(?-u:\b)(?:\d{1,3}\.){3}\d{1,3}(?-u:\b)";

/// The address, unless the number is a version or an address that every
/// machine has.
fn address(m: &Match) -> Option<Ipv4Addr> {
    let ip: Ipv4Addr = m.value().parse().ok()?;
    let [a, b, c, d] = ip.octets();
    let resolver = matches!(
        [a, b, c, d],
        [8, 8, 8, 8] | [8, 8, 4, 4] | [1, 1, 1, 1] | [1, 0, 0, 1] | [9, 9, 9, 9]
    );
    // Groups of every network, such as the one of mDNS.
    let group = a == 224 && b == 0;
    let common = a == 0 || a == 127 || a == 255 || resolver || group;
    let before = m.before(24).to_ascii_lowercase();
    let product = before.trim_end_matches(['/', 'v', '^', '~']);
    let numbered =
        product.len() < before.len() && !before.ends_with("//") && !before.ends_with(" /");
    let version = numbered && product.ends_with(|c: char| c.is_ascii_alphabetic() || c == ' ')
        || [
            "version ",
            "version: ",
            "version=",
            "version \"",
            "release ",
            "==",
            ">=",
        ]
        .iter()
        .any(|word| before.ends_with(word));
    let longer = matches!(m.after(2).as_bytes(), [b'.', b'0'..=b'9']) || before.ends_with('.');
    (!common && !version && !longer && m.is_whole()).then_some(ip)
}

fn is_private(ip: &Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || ip.is_link_local() || a == 100 && (64..128).contains(&b)
}

/// Names with a fixed meaning in a product, the same everywhere.
const CONSTANT_NAMES: &[&str] = &[
    "host.docker.internal",
    "gateway.docker.internal",
    "metadata.google.internal",
    "cluster.local",
    "svc.cluster.local",
    "kubernetes.default.svc.cluster.local",
];

/// `.local` or `.dev` also end file names and code, so short names need to
/// look like a machine.
fn is_internal_name(m: &Match) -> bool {
    let value = m.value().to_ascii_lowercase();
    let (head, suffix) = value.rsplit_once('.').unwrap_or_default();
    let code = head.split('.').any(|label| {
        matches!(
            label,
            "env"
                | "config"
                | "settings"
                | "self"
                | "this"
                | "import"
                | "meta"
                | "docker-compose"
                | "compose"
                | "foo"
                | "bar"
                | "example"
        )
    });
    let reserved = matches!(
        suffix,
        "internal" | "intranet" | "lan" | "corp" | "intra" | "localdomain"
    );
    let after = m.after(2);
    let file = after.starts_with('(')
        || after.starts_with('.') && after[1..].starts_with(char::is_alphanumeric);
    let inside = m.before(1).ends_with(['.', '$', '-']);
    is_internal(&value)
        && !CONSTANT_NAMES.contains(&value.as_str())
        && !code
        && !file
        && !inside
        && (reserved || head.contains(['.', '-']) || is_machine(head))
}
