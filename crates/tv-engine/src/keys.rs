//! What the name of a field says about its value.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::names::TECHNOLOGY;
use crate::plausible::{is_reference, looks_generated, looks_like_password};
use crate::technical::{explain, Piece};

/// Kind of value announced by a field name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Password,
    Secret,
    /// Names that are often something else: `key`, `code`, `session`.
    MaybeSecret,
    Pin,
    Person,
    User,
    Phone,
    BirthDate,
    Address,
    City,
    NationalId,
    CompanyId,
    Account,
    Card,
    CardCode,
    Plate,
    CustomerRef,
    /// The number of a row about somebody, see `table.rs`.
    RowNumber,
    Organization,
    Email,
    Host,
}

impl Kind {
    pub(crate) fn entity(self) -> &'static str {
        match self {
            Kind::Password | Kind::Pin => "PASSWORD",
            Kind::Secret | Kind::MaybeSecret => "API_SECRET",
            Kind::Person => "PERSON",
            Kind::User => "SYSTEM_USER",
            Kind::Phone => "PHONE_NUMBER",
            Kind::BirthDate => "DATE_OF_BIRTH",
            Kind::Address | Kind::City => "LOCATION",
            Kind::NationalId => "NATIONAL_ID",
            Kind::CompanyId => "COMPANY_ID",
            Kind::Account => "BANK_ACCOUNT",
            Kind::Card | Kind::CardCode => "CREDIT_CARD",
            Kind::Plate => "LICENSE_PLATE",
            Kind::CustomerRef | Kind::RowNumber => "CUSTOMER_REF",
            Kind::Organization => "ORGANIZATION",
            Kind::Email => "EMAIL_ADDRESS",
            Kind::Host => "HOSTNAME",
        }
    }

    pub(crate) fn is_secret(self) -> bool {
        matches!(
            self,
            Kind::Password | Kind::Secret | Kind::MaybeSecret | Kind::Pin
        )
    }
}

/// Field names by kind, as lowercase words without accents. A field matches
/// when its name ends with one of them: `db_password` is a password but
/// `password_min_length` is a length.
#[rustfmt::skip]
const NAMES: &[(Kind, &[&str])] = &[
    (Kind::Password, &[
        "password", "passwords", "passwd", "pass", "pwd", "passphrase", "passcode", "userpassword",
        "mot de passe", "mots de passe", "motdepasse", "mdp", "pgpassword", "psk", "wpa passphrase",
        "community", "key string", "psksecret", "pre shared key", "preshared key", "pre shared secret", "kennwort", "wachtwoord", "haslo", "clave", "parola ordine", "requirepass", "masterauth", "password hash", "passwort", "contrasena", "senha", "pw",
        "keystorepass", "storepass", "keypass", "adminpass", "rootpass", "dbpass", "sshpass",
        "code wifi", "wifi code", "code acces", "unlock code", "passwrd", "credential", "credentials",
    ]),
    (Kind::Secret, &[
        "secret", "secrets", "token", "tokens", "apikey", "apikeys", "api key", "api keys", "jeton",
        "secret key", "secretkey", "access key", "accesskey", "access key id", "private key",
        "privatekey", "encryption key", "signing key", "master key", "auth key", "authkey",
        "account key", "accountkey", "shared key", "sharedaccesskey", "shared access key",
        "service key", "server key", "client key", "app key", "application key", "license key",
        "deploy key", "storage key", "session key", "webhook key", "admin key", "root key",
        "unseal key", "recovery key", "recovery code", "recovery codes", "backup codes",
        "cle api", "cle secrete", "cle privee", "cle acces", "salt", "pepper", "authtoken",
        "accesstoken", "refreshtoken", "idtoken", "clientsecret", "appsecret", "csrf", "jwt",
        "bearer", "session id", "sessionid", "phpsessid", "jsessionid", "connect sid", "sid",
        "cookie secret", "seed phrase", "mnemonic", "signature", "x amz signature", "hmac", "dsn key",
        "service role key", "anon key", "subscription key", "ocp apim subscription key", "hmac key",
    ]),
    (Kind::MaybeSecret, &["key", "auth", "authorization", "session", "code", "sig", "nonce", "cle", "state", "seed"]),
    (Kind::Pin, &["pin", "code pin", "pin code", "otp", "digicode", "code secret", "code confidentiel", "security code", "verification code"]),
    (Kind::Person, &[
        "first name", "firstname", "last name", "lastname", "full name", "fullname", "middle name",
        "surname", "given name", "givenname", "family name", "familyname", "maiden name", "prenom",
        "prenoms", "nom", "nom complet", "nom de famille", "nom de naissance", "nom usage",
        "customer name", "client name", "contact name", "user full name", "employee name",
        "patient name", "holder name", "cardholder", "cardholder name", "card holder", "titulaire",
        "owner name", "beneficiary", "beneficiaire", "recipient name", "destinataire", "patient",
        "display name", "displayname", "customername", "account holder", "assure", "salarie",
        "employe", "interlocuteur", "signataire", "author name", "nom client", "nom du client", "contact",
        "real name", "legal name", "fname", "lname", "nachname", "vorname", "familienname", "apellido", "apellidos", "cognome", "achternaam", "voornaam", "sobrenome", "spouse", "conjoint", "manager name", "guest", "passenger", "passager", "tenant name", "locataire", "voyageur", "eleve", "student", "applicant", "attendee",
    ]),
    (Kind::User, &[
        "user", "username", "user name", "nick", "nickname", "screen name", "login", "account name", "utilisateur", "identifiant",
        "nom utilisateur", "benutzer", "benutzername", "usuario", "utente", "gebruiker", "gebruikersnaam", "samaccountname", "logon account", "userid", "user id", "uid", "screen name", "pseudo",
        "client", "owner", "userprincipalname", "remote user", "ruser", "logname", "subject user name", "usename", "rolname", "role name",
    ]),
    (Kind::Phone, &[
        "telefon", "telefono", "telefoon", "telefone", "handy", "movil", "phone", "telephone", "tel", "mobile", "phone number", "phonenumber", "mobile number", "portable",
        "numero de telephone", "cell", "cellphone", "cell phone", "fax", "gsm", "home phone", "work phone", "msisdn",
        "contact number", "num tel", "telephone fixe", "telephone portable",
    ]),
    (Kind::BirthDate, &[
        "birth date", "birthdate", "birthday", "dob", "date of birth", "dateofbirth", "date naissance",
        "date de naissance", "datenaissance", "ddn", "ne le", "nee le", "born", "born on", "naissance",
        "geburtsdatum", "geburtstag", "geboortedatum", "fecha nacimiento", "fecha de nacimiento", "data nascita", "data di nascita", "data nascimento",
    ]),
    (Kind::Address, &[
        "address", "adresse", "street", "rue", "street address", "postal address", "adresse postale",
        "billing address", "shipping address", "home address", "address line1", "address line2", "address line",
        "address1", "address2", "adresse 1", "adresse 2", "domicile", "street name", "adresse de livraison",
        "adresse de facturation", "addr line", "residence", "addr", "adr", "site address", "delivery address", "direccion", "domicilio", "anschrift", "lieferadresse",
        "indirizzo", "endereco", "morada", "adres", "afleveradres", "afl adres", "adresa", "adress", "osoite", "sender address", "ship to", "deliver to",
    ]),
    (Kind::City, &[
        "city", "ville", "town", "commune", "zip", "zip code", "zipcode", "postal code", "postalcode", "postcode",
        "code postal", "lieu de naissance", "birth place", "place of birth", "birthplace", "lieu naissance",
    ]),
    (Kind::NationalId, &[
        "ssn", "social security number", "social security", "nir", "numero de securite sociale", "numero secu",
        "securite sociale", "num secu", "nino", "ni number", "national insurance number", "cpr", "cpr number", "passport",
        "passport number", "passeport", "numero de passeport", "national id", "id number", "carte identite", "cni",
        "numero cni", "driver license", "drivers license", "driving licence", "license number", "permis de conduire",
        "numero fiscal", "tax id", "tin", "avs", "ahv", "dni", "nie", "bsn", "codice fiscale", "registre national",
        "numero registre national", "steuer id", "personnummer", "pesel", "cpf", "medical record number", "mrn", "nhs number",
        "identity number", "numero identite", "insee",
    ]),
    (Kind::CompanyId, &["siret", "siren", "vat", "vat number", "tva", "numero tva", "tva intracommunautaire", "ein", "vat id", "rcs", "numero siret", "numero siren", "cnpj"]),
    (Kind::Account, &[
        "iban", "account number", "accountnumber", "numero de compte", "compte bancaire", "bank account", "routing number",
        "sort code", "bic", "swift", "rib", "account no", "acct", "acct number", "sepa mandate", "compte", "bank account number",
    ]),
    (Kind::Card, &[
        "card number", "cardnumber", "credit card", "creditcard", "credit card number", "carte bancaire", "numero de carte",
        "pan", "cc number", "ccnumber", "cc num", "card no", "debit card",
    ]),
    (Kind::CardCode, &["cvv", "cvc", "cvv2", "cvc2", "cryptogramme", "card code", "csc"]),
    (Kind::Plate, &["license plate", "licence plate", "plate", "immatriculation", "plaque", "plate number", "registration plate", "numberplate"]),
    (Kind::CustomerRef, &[
        "customer id", "customer number", "customer ref", "customer no", "client id number", "numero client", "ref client",
        "reference client", "code client", "id client", "employee id", "employee number", "matricule", "emp id", "emp no", "empid", "staff no", "numero de dossier",
        "numero dossier", "patient id", "member id", "membership number", "loyalty number", "frequent flyer number", "kundennummer", "kundennr", "kunden nr", "klantnummer", "kundnummer", "numero de cliente", "numero cliente", "codice cliente", "numero do cliente", "vertragsnummer", "mitgliedsnummer", "versicherungsnummer", "polizzennummer", "numero adherent", "policy number", "numero de contrat",
        "numero contrat", "contract number", "customerid", "employeeid", "staff id", "numero de police",
    ]),
    (Kind::Organization, &[
        "company", "company name", "societe", "raison sociale", "employer", "employeur", "organization name", "organisation name",
        "nom societe", "nom entreprise", "entreprise", "companyname", "client company", "customer company", "business name",
    ]),
    (Kind::Email, &["email", "e mail", "mail", "courriel", "email address", "adresse mail", "adresse email", "emailaddress", "mailto"]),
    (Kind::Host, &["hostname", "host name", "server name", "computer name", "nom du serveur", "nom machine", "fqdn", "computername", "workstation", "netbios name"]),
];

/// Endings that change nothing to what a field holds.
#[rustfmt::skip]
const QUALIFIERS: &[&str] = &[
    "value", "val", "raw", "plain", "plaintext", "clear", "text", "new", "old", "current", "confirm",
    "confirmation", "confirmed", "prod", "production", "staging", "dev", "development", "test", "preprod",
    "local", "live", "sandbox", "default", "primary", "secondary", "backup", "admin", "root", "main",
    "b64", "base64", "temporaire", "temporary", "temp", "actuel", "initial", "provisoire", "again", "v1", "v2", "v3",
    "read", "write", "ro", "rw", "user", "db", "database", "app", "api", "is", "est", "header", "secret", "encoded", "encrypted", "hashed",
];

/// Words that make a field describe a secret instead of holding one.
#[rustfmt::skip]
const DESCRIPTIONS: &[&str] = &[
    "min", "max", "length", "len", "type", "file", "path", "dir", "url", "uri", "endpoint", "name", "names", "id", "ids",
    "expiry", "expires", "expiration", "ttl", "timeout", "policy", "count", "size", "limit", "enabled", "disabled", "required",
    "regex", "pattern", "field", "label", "placeholder", "error", "errors", "reset", "link", "at", "by", "on", "date", "age", "days",
    "strength", "rules", "algorithm", "alg", "method", "provider", "manager", "store", "source", "ref", "version", "usage",
    "budget", "per", "request", "prompt", "hint", "valid", "invalid", "changed", "updated", "created", "hidden", "visible", "class", "input",
    "helper", "service", "validator", "encoder", "generator", "rotation", "scope", "scopes", "prefix", "suffix", "format",
    "arn", "env", "var", "variable", "attempts", "retries", "complexity", "issuer", "audience", "message", "title", "description",
];

/// Words of a field name in lowercase without accents: `DB_PASSWORD`,
/// `dbPassword` and `db password` all give `db password`.
pub(crate) fn words(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        let previous = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1);
        let hump = c.is_uppercase()
            && (previous.is_some_and(|p| p.is_lowercase() || p.is_numeric())
                || previous.is_some_and(char::is_uppercase)
                    && next.is_some_and(|n| n.is_lowercase()));
        if hump && !out.ends_with(' ') {
            out.push(' ');
        }
        out.extend(c.to_lowercase().map(without_accent));
    }
    // A French elision leaves a lone letter: "d'accès", "l'assuré".
    let out = out.replace(" d ", " ").replace(" l ", " ");
    out.trim_end().to_owned()
}

fn without_accent(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' | 'á' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' => 'i',
        'ô' | 'ö' | 'ó' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        _ => c,
    }
}

/// Kind of the field called `name`. The second value is false when the name
/// only contains a secret's name somewhere, as in `password_for_bob`: the value
/// then has to look like a secret by itself.
pub(crate) fn kind_of(name: &str) -> Option<(Kind, bool)> {
    let words = words(name);
    let mut rest = words.as_str();
    loop {
        let unnumbered = rest.trim_end_matches(|c: char| c.is_ascii_digit());
        if let Some(kind) = ending(rest).or_else(|| ending(unnumbered)) {
            return Some((kind, true));
        }
        let (head, last) = rest.rsplit_once(' ')?;
        let neutral = QUALIFIERS.contains(&last) || last.bytes().all(|b| b.is_ascii_digit());
        if !neutral {
            break;
        }
        rest = head;
    }
    if words.split(' ').any(|word| DESCRIPTIONS.contains(&word)) {
        return None;
    }
    let secret = NAMES[..2]
        .iter()
        .find(|(_, names)| names.iter().any(|name| contains_words(&words, name)));
    secret.map(|(kind, _)| (*kind, false))
}

/// Longest name a field can end with, in words.
const LONGEST_NAME: usize = 5;

static INDEX: LazyLock<HashMap<&str, Kind>> = LazyLock::new(|| {
    NAMES
        .iter()
        .flat_map(|(kind, names)| names.iter().map(move |name| (*name, *kind)))
        .collect()
});

/// The longest known name at the end of `words`: "cookie secret" over "secret".
fn ending(words: &str) -> Option<Kind> {
    let starts = words.rmatch_indices(' ').map(|(at, _)| at + 1);
    let mut longest = None;
    for start in starts.take(LONGEST_NAME).chain([0]) {
        if let Some(kind) = INDEX.get(&words[start..]) {
            longest = Some(*kind);
        }
    }
    longest
}

fn contains_words(words: &str, name: &str) -> bool {
    words.match_indices(name).any(|(at, _)| {
        (at == 0 || words[..at].ends_with(' '))
            && words[at + name.len()..]
                .chars()
                .next()
                .is_none_or(|c| c == ' ')
    })
}

/// Accounts every system has: naming them reveals nobody.
#[rustfmt::skip]
const SHARED_ACCOUNTS: &[&str] = &[
    "root", "admin", "administrator", "administrateur", "postgres", "mysql", "mariadb", "oracle", "sa", "node", "app", "user", "users",
    "test", "tester", "guest", "nobody", "www-data", "nginx", "apache", "ubuntu", "debian", "centos", "ec2-user", "azureuser",
    "git", "github", "gitlab", "jenkins", "ci", "bot", "deploy", "deployer", "runner", "service", "svc", "system", "daemon", "bin", "sys",
    "backup", "monitoring", "prometheus", "grafana", "redis", "rabbitmq", "elastic", "kibana", "docker", "vagrant", "ansible", "pi",
    "demo", "example", "dev", "developer", "default", "anonymous", "public", "api", "web", "worker", "client", "owner", "me", "self", "all",
    "any", "none", "null", "unknown", "n/a", "true", "false", "string", "name", "username", "login", "readonly", "replicator", "master",
    "local", "localhost", "postfix", "smtp", "mail", "ftp", "sftp", "ssh", "sshd", "sync", "kafka", "mongo", "mongodb", "minio", "vault",
    "current", "actif", "active", "inactive", "member", "manager", "operator", "viewer", "editor", "agent", "server", "proxy",
    "libvirt", "kvm", "video", "audio", "plugdev", "dialout", "lxd", "input", "render", "disk", "netdev", "lpadmin", "sambashare", "incus", "etl", "dba", "ops", "sre", "dwh", "cdc", "usr", "tmp", "job", "jobs", "cron", "lab", "soc", "sql", "dbo", "pub", "sub", "ads", "bdd", "rpc",
    "reader", "writer", "readwrite", "read_write", "analyst", "analysts", "analytics", "auditor", "audit", "reporting", "reports", "report", "replication", "migrator",
    "migration", "migrations", "importer", "exporter", "scheduler", "builder", "support", "staff", "wheel", "sudo", "adm", "operators", "contractor", "intern",
];

pub(crate) fn is_shared_account(name: &str) -> bool {
    const ROLES: &[&str] = &[
        "svc", "service", "bot", "ci", "app", "admin", "backup", "system", "runner", "api", "test",
        "deploy", "daemon", "exporter",
    ];
    let name = name.to_lowercase();
    if SHARED_ACCOUNTS.contains(&name.as_str())
        || matches!(
            name.as_str(),
            "minikube" | "docker-desktop" | "rancher-desktop"
        )
        || name.starts_with("kind-")
        || name.starts_with("k3d-")
    {
        return true;
    }
    // `backup_ops`, `ci-runner`: an account made for a role is still an account
    // of this organisation, and its name tells how the machines are run.
    if name.contains(['-', '_', '.']) {
        return false;
    }
    let parts: Vec<&str> = name.split(['-', '_', '.']).collect();
    // `svc_paie`: an account of a service is told by what the service does.
    let served = matches!(parts[0], "svc" | "sa" | "srv");
    parts.iter().any(|part| ROLES.contains(part))
        && parts.iter().skip(usize::from(served)).all(|part| {
            let word = part.trim_end_matches(|c: char| c.is_ascii_digit());
            word.len() < 3
                || ROLES.contains(&word)
                || SHARED_ACCOUNTS.contains(&word)
                || TECHNOLOGY.contains(&word)
                || !served && explain(word) <= Piece::Software && !crate::technical::is_coined(word)
        })
}

/// Whether `value` can be what `kind` announces. `certain` comes from
/// [`kind_of`]; `quoted` tells a literal from a word of code.
pub(crate) fn accepts(kind: Kind, certain: bool, value: &str, quoted: bool) -> bool {
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let letters = value.chars().filter(|c| c.is_alphabetic()).count();
    if is_reference(value) {
        return false;
    }
    if kind == Kind::Secret && is_common_word(value) {
        return false;
    }
    match kind {
        Kind::Password | Kind::Secret if certain => {
            value.chars().count() >= 3 && !(digits == value.len() && digits < 4) && !is_label(value)
                // A hash or an identifier is what some "tokens" and "keys" are.
                && !(kind == Kind::Secret && !quoted && is_small_number(value))
        }
        Kind::Password | Kind::Secret => looks_like_password(value) && !value.contains(' '),
        Kind::MaybeSecret => looks_generated(value),
        Kind::Pin => (4..=8).contains(&digits) && digits == value.trim().len(),
        Kind::Person => is_name(value),
        Kind::User => {
            let part = |c: char| c.is_alphanumeric() || "._-+@\\".contains(c);
            (3..=64).contains(&value.len())
                && letters >= 2
                && value.chars().all(part)
                && !is_shared_account(value)
        }
        Kind::Phone => {
            (6..=15).contains(&digits)
                && value
                    .chars()
                    .all(|c| c.is_ascii_digit() || " +-.()/".contains(c))
        }
        Kind::BirthDate => digits >= 4 && value.len() <= 30,
        Kind::Address => {
            digits >= 1
                && letters >= 3
                && value.len() <= 160
                && !value.contains("://")
                && !value.starts_with("0x")
                && value.contains(' ')
        }
        Kind::City => {
            let name = letters >= 2 && is_name(value);
            name || (4..=10).contains(&value.len())
                && digits >= 3
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " -".contains(c))
        }
        Kind::NationalId | Kind::Account => {
            digits >= 5 && value.len() <= 40
                || kind == Kind::Account
                    && matches!(value.len(), 8 | 11)
                    && letters >= 6
                    && value
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        }
        Kind::CompanyId => digits >= 8 && value.len() <= 24,
        Kind::Card => digits >= 12,
        Kind::CardCode => matches!(digits, 3 | 4) && value.len() == digits,
        Kind::Plate => {
            (4..=12).contains(&value.len())
                && digits >= 1
                && letters >= 1
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " -".contains(c))
        }
        // `TD-00917`, and not the plain number of a line.
        Kind::RowNumber => {
            digits >= 3
                && value.contains('-')
                && value.len() <= 24
                && value.contains(|c: char| c.is_ascii_uppercase())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        }
        Kind::CustomerRef => digits >= 4 && value.len() <= 32 && !value.contains(' '),
        Kind::Organization => {
            letters >= 2
                && value.len() <= 80
                && value.chars().next().is_some_and(char::is_uppercase)
        }
        Kind::Email => value.contains('@') && value.len() >= 5,
        Kind::Host => {
            letters >= 2
                && value.contains(['-', '.', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9'])
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-._".contains(c))
                && !crate::hosts::is_public(value)
        }
    }
}

/// Credentials are masked wherever they appear, inside longer words too:
/// a password such as `test` or `admin` would make every text unreadable.
pub(crate) fn is_common_word(value: &str) -> bool {
    let word = value.to_lowercase();
    SHARED_ACCOUNTS.contains(&word.as_str())
        || matches!(
            word.as_str(),
            "pass"
                | "passwd"
                | "pwd"
                | "inherit"
                | "key"
                | "value"
                | "auth"
                | "data"
                | "file"
                | "manual"
        )
}

fn is_small_number(value: &str) -> bool {
    value.len() <= 6 && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// Words of interface texts, which forms and translation files put behind
/// keys such as `password`.
#[rustfmt::skip]
const LABEL_WORDS: &[&str] = &[
    "your", "the", "must", "is", "are", "enter", "please", "votre", "vos", "le", "la", "les", "de", "du", "saisir", "saisissez", "required",
    "forgot", "oublie", "oublié", "reset", "confirm", "confirmer", "confirmez", "new", "nouveau", "invalid", "incorrect", "incorrecte",
    "wrong", "at", "least", "contain", "doit", "should", "will", "for", "to", "of", "a", "an", "and", "or", "pour", "et", "ou", "show", "hide",
];

/// Whether a value is a text about secrets rather than a secret: "Enter your
/// password", "required|min:8".
pub(crate) fn is_label(value: &str) -> bool {
    let words: Vec<&str> = value.split_whitespace().collect();
    if words.len() > 1 {
        let labels = words
            .iter()
            .filter(|w| {
                LABEL_WORDS.contains(
                    &w.to_lowercase()
                        .trim_matches(|c: char| !c.is_alphanumeric()),
                )
            })
            .count();
        let password = words.iter().any(|word| {
            looks_like_password(word)
                || word.contains(|c: char| c.is_ascii_digit()) && word.len() > 2
        });
        return labels > 0 && !password || words.len() > 12;
    }
    let first = value.split(['|', ',']).next().unwrap_or_default();
    value.len() > first.len() && matches!(first, "required" | "string" | "nullable" | "sometimes")
}

/// Whether a value can be the name of a person or a place.
fn is_name(value: &str) -> bool {
    let words = value.split_whitespace().count();
    let letters = value.chars().filter(|c| c.is_alphabetic()).count();
    (1..=6).contains(&words)
        && letters >= 2
        && value.len() <= 80
        && value
            .chars()
            .all(|c| c.is_alphabetic() || " '-.,".contains(c))
        && !is_label(value)
        && !is_shared_account(value)
        && !matches!(kind_of(value), Some((_, true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_split_into_words() {
        for (name, expected) in [
            ("DB_PASSWORD", "db password"),
            ("dbPassword", "db password"),
            ("X-Api-Key", "x api key"),
            ("AWSSecretKey", "aws secret key"),
            ("code d'accès", "code acces"),
            ("spring.datasource.password", "spring datasource password"),
        ] {
            assert_eq!(words(name), expected);
        }
    }

    #[test]
    fn kinds_follow_the_end_of_the_name() {
        for (name, kind) in [
            ("smtpPassword", Kind::Password),
            ("PASSWORD_PROD", Kind::Password),
            ("Mot de passe", Kind::Password),
            ("client-secret", Kind::Secret),
            ("AWS_SECRET_ACCESS_KEY", Kind::Secret),
            ("key", Kind::MaybeSecret),
            ("Prénom", Kind::Person),
            ("customerName", Kind::Person),
            ("date_naissance", Kind::BirthDate),
            ("token2", Kind::Secret),
        ] {
            assert_eq!(kind_of(name), Some((kind, true)), "{name}");
        }
        assert_eq!(kind_of("password_bob"), Some((Kind::Password, false)));
        for name in [
            "password_min_length",
            "token_type",
            "max_tokens_per_request",
            "PASSWORD_FILE",
            "secretName",
            "tokenizer",
            "monkey",
            "compass",
            "bypass",
            "name",
            "keyboard",
            "description",
        ] {
            assert_eq!(kind_of(name), None, "{name}");
        }
    }

    #[test]
    fn values_must_fit_their_kind() {
        for (kind, value) in [
            (Kind::Password, "hunter"),
            (Kind::Password, "correct horse battery staple"),
            (Kind::Password, "it s a b!9"),
            (Kind::Person, "Marie-Laure"),
            (Kind::User, "jdupont"),
            (Kind::Phone, "987208804"),
            (Kind::City, "44000"),
            (Kind::Account, "BNPAFRPP"),
        ] {
            assert!(accepts(kind, true, value, true), "{value}");
        }
        for (kind, value) in [
            (Kind::Password, "Enter your password"),
            (Kind::Secret, "inherit"),
            (Kind::Secret, "Test"),
            (Kind::Password, "required|min:8"),
            (Kind::Password, "${X}"),
            (Kind::MaybeSecret, "password"),
            (Kind::User, "www-data"),
            (Kind::User, "nobody"),
            (Kind::Person, "admin"),
            (Kind::Person, "first_name"),
            (Kind::CustomerRef, "42"),
        ] {
            assert!(!accepts(kind, true, value, true), "{value}");
        }
    }
}
