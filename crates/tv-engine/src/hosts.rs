//! Host names: which ones belong to the user's infrastructure.

use crate::technical::{explain, Piece};

/// Sites and registries every project refers to. Masking them would break
/// links, package names and install commands, and they reveal nothing.
#[rustfmt::skip]
const PUBLIC: &[&str] = &[
    "example.com", "example.org", "example.net", "example.io", "localhost",
    "github.com", "githubusercontent.com", "gitlab.com", "bitbucket.org", "codeberg.org", "npmjs.com", "npmjs.org", "pypi.org",
    "pythonhosted.org", "crates.io", "docs.rs", "rust-lang.org", "golang.org", "go.dev", "maven.org", "apache.org", "docker.com", "docker.io",
    "quay.io", "ghcr.io", "gcr.io", "k8s.io", "kubernetes.io", "helm.sh", "python.org", "nodejs.org", "mozilla.org", "w3.org", "ietf.org",
    "wikipedia.org", "stackoverflow.com", "google.com", "googleapis.com", "microsoft.com", "windows.net", "azure.com", "amazonaws.com",
    "aws.amazon.com", "amazon.com", "cloudflare.com", "openai.com", "anthropic.com", "debian.org", "ubuntu.com", "redhat.com",
    "archlinux.org", "alpinelinux.org", "gnu.org", "kernel.org", "letsencrypt.org", "schema.org", "json-schema.org", "jsdelivr.net", "unpkg.com",
    "postgresql.org", "mysql.com", "redis.io", "mongodb.com", "nginx.org", "nginx.com", "hashicorp.com", "terraform.io", "ansible.com",
    "grafana.com", "prometheus.io", "elastic.co", "opentelemetry.io", "slack.com", "discord.com", "stripe.com", "sentry.io", "twitter.com",
    "x.com", "linkedin.com", "youtube.com", "facebook.com", "vercel.app", "netlify.app", "readthedocs.io", "gouv.fr", "europa.eu",
];

/// Suffixes that only resolve inside an organisation.
const INTERNAL: &[&str] = &[
    "local",
    "internal",
    "intranet",
    "lan",
    "corp",
    "home",
    "private",
    "intra",
    "localdomain",
    "ad",
    "prod",
    "dev",
];

pub(crate) fn is_public(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    PUBLIC.iter().any(|domain| {
        host.strip_suffix(domain)
            .is_some_and(|head| head.is_empty() || head.ends_with('.'))
    })
}

/// Whether `host` ends with a suffix reserved to private networks.
pub(crate) fn is_internal(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host.rsplit_once('.')
        .is_some_and(|(head, last)| !head.is_empty() && INTERNAL.contains(&last))
}

/// Whether a single label names one machine: `srv-db-01`, `web03`.
pub(crate) fn is_machine(label: &str) -> bool {
    let label = label.to_ascii_lowercase();
    const ROLES: &[&str] = &[
        "srv", "svr", "server", "host", "vm", "pc", "desktop", "laptop", "ws", "wks", "dc", "node",
        "db", "sql", "web", "app", "mail", "fw", "sw", "rt", "nas", "esx", "esxi", "hv", "bastion",
        "jump", "vpn", "proxy", "ns", "dns", "ldap", "ad",
    ];
    let role = label
        .split(['-', '_'])
        .map(|part| part.trim_end_matches(|c: char| c.is_ascii_digit()))
        .any(|part| ROLES.contains(&part));
    // "web-0": the replica of a service, the same in every cluster.
    let replica = label.split_once('-').is_some_and(|(word, number)| {
        matches!(
            word,
            "web" | "app" | "db" | "node" | "server" | "host" | "proxy" | "vm"
        ) && number.len() == 1
    });
    // "app-postgres-1", as Compose names a container.
    let container = label.rsplit_once('-').is_some_and(|(service, number)| {
        number.len() == 1
            && service.contains('-')
            && service.split('-').all(|part| {
                part.len() > 2 && !ROLES[..9].contains(&part) && explain(part) == Piece::Software
            })
    });
    let replica = replica || container;
    role && !replica && label.ends_with(|c: char| c.is_ascii_digit()) && label.len() >= 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_sorted() {
        assert!(is_public("registry.example.com") && is_public("GitHub.com"));
        assert!(!is_public("notgithub.com") && !is_public("git.acme.com"));
        assert!(is_internal("srv-1.corp.local") && !is_internal("local"));
        assert!(is_machine("srv-db-01") && is_machine("web03"));
        assert!(!is_machine("web-0") && is_machine("web-srv-1"));
        assert!(!is_machine("utf8") && !is_machine("production"));
    }
}
