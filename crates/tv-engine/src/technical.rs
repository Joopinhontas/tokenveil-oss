//! The words that software is made of, to tell the pieces of an identifier
//! that name somebody's project, customer or site.
//!
//! Counted in the packages of a Linux machine by `tools/models/technical/`.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use crate::lexicon::{is_family, is_given};
use crate::names::TECHNOLOGY;
use crate::words::{is_in_dictionary, is_inflected};

/// Each word, and whether most programs use it.
static WORDS: LazyLock<HashMap<&str, bool>> = LazyLock::new(|| {
    include_str!("technical.txt")
        .lines()
        .map(|line| match line.strip_prefix('+') {
            Some(word) => (word, true),
            None => (line, false),
        })
        .collect()
});

static SITES: LazyLock<HashSet<&str>> =
    LazyLock::new(|| include_str!("public-domains.txt").lines().collect());

/// What explains a piece of an identifier, from the best to the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Piece {
    /// A number, one or two letters, a part of a hash.
    Neutral,
    /// A word of every program, or a service that every company runs.
    Software,
    /// A word of a dictionary or of a few programs: a project can be called so.
    Word,
    /// Nothing.
    Unknown,
    /// A first name or a surname that is no word.
    Name,
}

/// What every company runs, and the stages of every deployment.
#[rustfmt::skip]
const SERVICES: &[&str] = &[
    "billing", "payment", "payments", "invoice", "invoices", "invoicing", "order", "orders", "checkout", "cart", "customer", "customers", "client", "clients", "shop", "store", "storefront", "catalog", "catalogue", "inventory", "stock", "warehouse", "shipping", "delivery", "ledger", "accounting", "payroll", "crm", "erp", "hr", "marketing", "support", "reporting", "reports", "analytics", "mailer", "newsletter", "booking", "search", "chat", "wiki", "blog", "website", "site", "portal", "extranet", "intranet", "backoffice", "back", "front", "office", "admin", "dashboard", "landing", "mobile", "android", "ios", "relay", "users", "accounts", "auth", "sso", "gateway", "registry", "kiosk", "printer", "laptop", "desktop", "workstation", "tablet",
    "prod", "production", "preprod", "staging", "stage", "dev", "test", "tests", "demo", "uat", "qa", "recette", "rct", "sandbox", "live", "primary", "replica", "standby", "bastion", "facturation", "factures", "facture", "commandes", "commande", "compta", "comptabilite", "paie", "stocks", "livraison", "utilisateurs", "sauvegarde", "sauvegardes", "dump", "backup", "backups", "archive", "archives", "rapport", "rapports", "photos", "images", "documents", "factory",
    "kube", "kubelet", "kubectl", "kubeconfig", "kubeadm", "k3s", "coredns", "etcd", "argocd", "helm", "istio", "envoy", "calico", "cilium", "longhorn", "traefik", "ingress", "grafana", "prometheus", "loki", "alertmanager", "keycloak", "vault", "consul", "nomad", "terraform", "ansible", "jenkins", "gitlab", "gitea", "forgejo", "harbor", "nexus", "sonarqube", "redis", "kafka", "rabbitmq", "postgres", "postgresql", "mysql", "mariadb", "mongodb", "elasticsearch", "opensearch", "kibana", "logstash", "minio", "nextcloud", "odoo", "dolibarr", "wordpress", "magento", "prestashop", "shopify", "stripe", "cloudfront", "cloudwatch", "lambda", "dynamodb", "sagemaker", "bigquery", "firestore",
];

/// Explains one piece, in lowercase and without punctuation.
pub(crate) fn explain(piece: &str) -> Piece {
    let letters = piece.chars().filter(|c| c.is_alphabetic()).count();
    if letters <= 2 || letters < piece.chars().count() && !is_word_and_rank(piece) {
        return Piece::Neutral;
    }
    let word = piece.trim_end_matches(|c: char| c.is_ascii_digit());
    if SERVICES.contains(&word) || TECHNOLOGY.contains(&word) {
        return Piece::Software;
    }
    match WORDS.get(word) {
        Some(true) => return Piece::Software,
        Some(false) => return Piece::Word,
        None => {}
    }
    if is_in_dictionary(word) || is_inflected(word) {
        return Piece::Word;
    }
    // `tanaka` is no "tan aka".
    if word.len() >= 5 && is_family(word) {
        return Piece::Name;
    }
    if is_glued(word) {
        return Piece::Software;
    }
    if is_given(word) || is_family(word) {
        return Piece::Name;
    }
    Piece::Unknown
}

/// Whether a piece of an identifier is a word that no program uses: nothing,
/// a name, or a word of a dictionary only (`orchid`).
pub(crate) fn is_foreign(token: &str) -> bool {
    crate::compound::pieces(token).any(|piece| {
        let word = piece.trim_end_matches(|c: char| c.is_ascii_digit());
        word.chars().count() >= 4 && !is_known(word) && explain(&piece) >= Piece::Word
    })
}

/// `lonestar`: two words glued that no program uses together.
pub(crate) fn is_coined(token: &str) -> bool {
    crate::compound::pieces(token).any(|piece| {
        let word = piece.trim_end_matches(|c: char| c.is_ascii_digit());
        word.len() >= 7
            && explain(word) == Piece::Software
            && !is_known(word)
            && !SERVICES.contains(&word)
    })
}

/// Whether programs use this word.
pub(crate) fn is_known(word: &str) -> bool {
    WORDS.contains_key(word) || TECHNOLOGY.contains(&word)
}

/// Whether most programs use this word.
pub(crate) fn is_of_every_program(word: &str) -> bool {
    WORDS.get(word) == Some(&true)
}

/// `web02`: letters, then digits.
fn is_word_and_rank(piece: &str) -> bool {
    let word = piece.trim_end_matches(|c: char| c.is_ascii_digit());
    piece.len() - word.len() <= 4 && word.chars().all(char::is_alphabetic)
}

/// `filename`, `errmsg`: two words of every program written as one.
fn is_glued(word: &str) -> bool {
    word.is_ascii()
        && word.len() >= 6
        && (3..=word.len() - 3).any(|at| {
            let common = |word: &str| WORDS.get(word) == Some(&true);
            common(&word[..at]) && common(&word[at..])
        })
}

/// Whether unrelated packages link to this site. `domain` is a registrable
/// name, such as `kernel.org`.
pub(crate) fn is_public_site(domain: &str) -> bool {
    SITES.contains(domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_explained_by_the_best_reason() {
        for (piece, reason) in [
            ("02", Piece::Neutral),
            ("x7", Piece::Neutral),
            ("6c9f7d5b8", Piece::Neutral),
            ("worker", Piece::Software),
            ("web02", Piece::Software),
            ("nginx", Piece::Software),
            ("kubelet", Piece::Software),
            ("orchid", Piece::Word),
            ("pzhqyps", Piece::Unknown),
            ("kowalik", Piece::Name),
        ] {
            assert_eq!(explain(piece), reason, "{piece}");
        }
        assert!(is_public_site("kernel.org") && !is_public_site("kowalik.org"));
    }
}
