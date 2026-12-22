//! Numbers that nothing explains.
//!
//! The other rules name what they find: a card, a telephone, a social security
//! number. People also write identifiers no list will ever hold: a meter, a
//! membership, a police report. Here the question is turned round: a long
//! number, or a code with digits, is masked unless its form or the words around
//! it say that it identifies nobody: a date, a count, a size, a version, a
//! price, a product.

use std::ops::Range;

use crate::pattern::Regex;

use crate::dialogue::COUNTED;
use crate::plausible::is_uuid;
use crate::rule::Match;

pub(crate) const ENTITY: &str = "CUSTOMER_REF";

/// Digits that make an identifier without any help from the words around.
const ALONE: usize = 8;
/// The same for a value in a cell or after `name=`, where counts are frequent.
const IN_DATA: usize = 9;
/// Digits that make one right after a word that announces an identifier.
const ANNOUNCED: usize = 4;

/// Groups of capitals and digits, each with a digit, joined by one character.
const CANDIDATE: &str = r"(?-u:\b)(?:[A-Z]{1,6}[ ./-])?(?:[A-Z0-9]*[0-9][A-Z0-9]*)(?:(?: ?[/-] ?|[ .])(?:[A-Z] )?(?:[A-Z0-9]*[0-9][A-Z0-9]*)(?-u:\b))*(?:[ /-][A-Z](?-u:\b)|-[A-Z]{2,3}(?-u:\b))?";

/// Words that announce a number or a code of somebody, then what may stand
/// between them and the value.
const LABEL: &str = concat!(
    r"(?i)(?:^|[^\p{L}\p{N}_])(?:(?:my|his|her|their|mon|son|sa|ma|leur|le|la|du|de|the|mein|mi|meu)[ ]+)?(?:",
    r"id|i\.?d\.?|ic|nric|fin|cin|cni|nif|nie|dni|rut|rfc|curp|clabe|tfn|abn|gst(?:in)?|pan|aadhaar|uan|ein|itin|npi|upn|urn|mpan|mprn|mpr|prm|pdl|pce|vin|imei|iccid|imsi|eid",
    r"|badge|matricule|matr|immatriculation|dossier|police|policy|polizza|póliza|poliza|polis|sinistre|claim|compteur|meter|contador|zähler(?:nummer)?|serial|s[ée]rie|sn|s/n",
    r"|r[ée]f(?:[ée]rence)?|referencia|aktenzeichen|az|compte|account|acct|konto(?:nummer)?|cuenta|conta|contrat|contract|\p{L}{0,12}vertrag(?:snummer)?|contrato|abonn[ée]e?|abonnement|adh[ée]rente?|allocataire|order|commande|bestellung|pedido|encomenda|ordine|orden|contratto|utente|expediente|processo|dossiernummer|affili(?:é|ée|ado|ada|ate)",
    r"|client(?:e|id)?|customer|cliente|kunde(?:n(?:nummer|nr)?)?|klant(?:nummer)?|subscriber|member(?:ship)?|membre|mitglied(?:snummer)?|socio|patiente?|student|[ée]tudiante?|employee|employ[ée]e?|staff|payroll|driver",
    r"|carte|card|karte|tarjeta|kaart|permis|permit|licen[cs]e|passe?port|handphone|hp|telco|mobile|extension|ext|poste|durchwahl|ending(?: in| with)?|terminant par|finissant par|se terminant par",
    r"|cheque|ch[èe]que|check no|kd|rx|bl|mat|waybill|awb|tracking|autorisation|acc[èe]s|steuer-id|чек|№|\p{L}{3,16}n(?:umme)?r|l[åa]neavtal\p{L}*",
    r"|transit|folio|institution|succursale|sort code|routing|utr|crn|chart|specimen|sample|[ée]chantillon|accession|parcel|colis|facture|invoice|rechnung|factura|fattura|devis|quote|quotation|avoir|credit note|po|purchase order|bon de commande|re[çc]u|receipt|livraison|delivery|cl[ée]|allocation|share code|buzzer|locker|casier|last ?4|last four",
    r"|pv|plainte|hosp(?:ital)?|bar|mandat|rum|rpps|adeli|finess|proc[èe]s[- ]verbal|case|docket|affaire|opposition|svc|service|line|ligne|loyalty|fid[ée]lit[ée]|voucher|reservation|r[ée]servation|booking|pnr|tag|chip|puce|device|token|emp|employee|grp|group|sub|vendor|supplier|fournisseur|r[ée]paration|repair|warranty|garantie|workstation|site|docket|localizador|localizzatore|locator",
    // "numéro allocataire CAF": the number of something that the words name.
    r"|(?:num[ée]ro|number|n[°º])(?: [\p{L}'’-]{2,20}){1,3}",
    r")(?: ?(?:id|ids|ref|no|nr|n[°ºo]|num|num[ée]ro|number|n[úu]mero|nummer|code|#))?\.?",
    r"(?:[ \t]*(?:is|est|es|ist|é|è|was|le|la|the|:|=|#|-|n[°ºo]\.?|no\.?|nr\.?|num[ée]ro|number|n[úu]mero|nummer|de|du|d'un|of)){0,3}[ \t]*[#:('\x22«]*[ \t]*(?:\[[ \t]*[\x22'])?$",
);

/// Names of fields, in logs and queries, whose number is somebody.
#[rustfmt::skip]
const FIELDS: &[&str] = &[
    "uid", "userid", "user", "from", "to", "caller", "callee", "sender", "recipient", "msisdn", "customer", "customerid", "client", "clientid", "account",
    "accountid", "acct", "subscriber", "member", "memberid", "patient", "patientid", "employee", "employeeid", "owner", "author", "contact", "dest", "destinataire",
    "src", "dst", "badge", "last4", "last", "invoice", "facture", "devis", "quote", "order", "plate", "plaque", "immat", "cus", "cust", "matricule", "tfn", "nif", "cin", "mrn", "holder", "payer", "payee", "driver", "student", "studentid", "ext", "extension",
    "polis", "policy", "police", "contract", "contrat", "claim", "case", "dossier",
];

/// Names of fields for a party of the business rather than a person: whose
/// record it is.
#[rustfmt::skip]
const PARTIES: &[&str] = &[
    "org", "orgid", "organisation", "organization", "tenant", "tenantid", "company", "companyid", "shop", "shopid", "store", "storeid", "merchant", "merchantid",
    "vendor", "vendorid", "supplier", "supplierid", "partner", "partnerid", "agency", "branch", "household", "family", "foyer", "site", "siteid", "school", "clinic",
    "practice", "office", "workspace", "team", "group", "grp", "entity", "société", "societe", "entreprise", "magasin", "fournisseur", "agence",
];

/// Words before a number that is about a thing: its size, its place, its model.
#[rustfmt::skip]
const ABOUT_THINGS: &[&str] = &[
    "port", "ports", "version", "v", "build", "release", "pid", "commit", "rev", "revision", "timeout", "size", "max", "min", "limit", "offset", "total", "count", "score",
    "rows", "row", "lines", "line", "lignes", "bytes", "length", "duration", "latency", "elapsed", "time", "ts", "timestamp", "epoch", "ms", "ns", "memory", "heap", "rss",
    "seed", "hash", "checksum", "crc", "inode", "mtime", "ctime", "expires", "exp", "iat", "nbf", "ttl", "budget", "price", "prix", "amount", "montant", "population",
    "revenue", "turnover", "quantity", "qty", "value", "valeur", "width", "height", "index", "indice", "error", "erreur", "err", "code", "status", "exit", "msg", "page", "pages", "part",
    "model", "modèle", "modele", "modell", "modelo", "sku", "product", "produit", "produkt", "producto", "isbn", "issn", "ean", "upc", "gtin", "asin", "doi", "pmid", "arxiv",
    "ticket", "issue", "bug", "pr", "event", "events", "evt", "reason", "raison", "motif", "job", "task", "run", "batch", "seq", "sequence", "step",
    "rfc", "iso", "en", "din", "kb", "cve", "cwe", "ieee", "std", "nf", "ansi", "loi", "law", "article", "section", "chapter", "norme", "year", "année", "sprint", "lot", "gate", "room", "salle",
    "channel", "nonce", "block", "generation", "gen", "tokens", "requests", "users", "habitants", "inhabitants", "balance", "solde", "sum", "somme", "steps", "iterations", "samples", "params", "parameters",
];

/// Codes known to everybody that are written with digits.
const PUBLIC_CODES: &str = r"^(?:KB|CVE|CWE|RFC|ISO|IEC|EN|DIN|IEEE|AADSTS|ORA|SQLSTATE|ERR|ERROR|HTTP|TLS|SHA|MD|AES|RSA|UTF|CP|ASCII|PEP|JSR|MS|GHSA|RHSA|USN|DSA|S-1|LM|NE|TL|RTX|GTX|RX|WD|ST|SM|MC|BC|IRF|ERJ|GRM|CRCW|DDR|PC|USB|PCI)[ -]?\d";

/// Codes of somebody, which the word "code" alone does not tell from the code
/// of an error.
const STRONG: &str = concat!(
    r"(?i)(?:^|[^\p{L}\p{N}_])(?:(?:sec|security|card security|employee|staff|student|member|patient|client|customer|tenant|driver|agent|supplier|badge|transit|institution|branch|allocataire|salari[ée]|[ée]l[èe]ve|adh[ée]rent|fournisseur)",
    r"[ _-](?:code|id|no|number|num[ée]ro)|cvv2?|cvc2?|transit|folio|cryptogramme)(?: (?:is|est|no|n°))?[ :=#]{1,3}$",
);

/// Beginnings of the numbers of tickets, articles of law and drawings.
const PUBLIC_WORK: &str = r"^(?:INC|REQ|RITM|CHG|PRB|TKT|TICKET|TASK|STORY|EPIC|BUG|ISSUE|JIRA|SPRINT|US|PR|MR|GH|ART|FIG|REV|VER|LTS|NF|GCC|LLVM|JDK|GPT|CLAUDE|COVID|SARS|KW|FY|UTC|GMT|CET|UN|JIRA|BIP|PEP|EIP|HELP|PROJ|TASK|TICKET|ISSUE|BUG|FEAT|STORY|EPIC)[ -]?\d{1,5}(?:-\d{1,3})?$|^[A-Z](?:[ ]?\d{1,5}|-\d{1,3})(?:-\d{1,3})?$";

pub(crate) struct Unexplained {
    candidate: Regex,
    label: Regex,
    public: Regex,
    work: Regex,
    strong: Regex,
}

impl Unexplained {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        Ok(Self {
            candidate: Regex::new(CANDIDATE)?,
            label: Regex::new(LABEL)?,
            public: Regex::new(PUBLIC_CODES)?,
            work: Regex::new(PUBLIC_WORK)?,
            strong: Regex::new(STRONG)?,
        })
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>)) {
        for m in self.candidate.find_iter(text) {
            let whole = with_suffix(text, m.range());
            let value = self.labelled_part(text, whole.clone());
            if value.start > whole.start && self.is_labelled_series(text, &whole, value.start) {
                found(whole);
                continue;
            }
            let m = Match { text, range: value };
            if self.identifies(&m) {
                found(m.range);
            }
        }
    }

    /// A candidate without the capitals at its start that are its label: `PRM
    /// 14862093317745`, `N 4471`.
    fn labelled_part(&self, text: &str, range: Range<usize>) -> Range<usize> {
        let value = &text[range.clone()];
        let head = value
            .split(' ')
            .next()
            .filter(|head| head.len() < value.len());
        // `PA 4471829`: two letters are a part of the number, unless they say
        // "number".
        let series = |head: &str| {
            head.len() == 2
                && ![
                    "NO", "NR", "ID", "PO", "PV", "SN", "SS", "TC", "NI", "IC", "HP", "SA", "AZ",
                    "OF", "BL",
                ]
                .contains(&head)
                && value[3..].bytes().filter(u8::is_ascii_digit).count() >= 6
        };
        match head.filter(|head| head.bytes().all(|b| b.is_ascii_uppercase()) && !series(head)) {
            Some(head) => range.start + head.len() + 1..range.end,
            None => range,
        }
    }

    /// `sub ID KVR 417 220 983`: the capitals are a part of the number when the
    /// label stands before them.
    fn is_labelled_series(&self, text: &str, whole: &Range<usize>, number: usize) -> bool {
        let m = Match {
            text,
            range: whole.clone(),
        };
        let before = m.before(80).rsplit('\n').next().unwrap_or_default();
        let head = &text[whole.start..number];
        digits_of(m.value()) >= 6
            && is_free(&m)
            && !m.value().contains('/')
            && !is_quantity(&m, m.value())
            && !self.public.is_match(m.value())
            && !self.label.is_match(head)
            && !crate::generic::is_common_body(head.trim())
            && crate::technical::explain(&head.trim().to_lowercase())
                >= crate::technical::Piece::Unknown
            && self.label.is_match(before)
    }

    fn identifies(&self, m: &Match) -> bool {
        let value = m.value();
        let digits = value.bytes().filter(u8::is_ascii_digit).count();
        if !(3..=34).contains(&digits) || !is_free(m) || is_uuid(value) {
            return false;
        }
        let before = m.before(80);
        let before = before.rsplit('\n').next().unwrap_or_default();
        // `"GET /x HTTP/1.1" 206 1048576`: a status and a size.
        if is_notation(value, digits) || is_quantity(m, value) || before.contains(" HTTP/") {
            return false;
        }
        if self.strong.is_match(before) && !(digits == 4 && is_year(value)) {
            return true;
        }
        let letters = value.bytes().any(|b| b.is_ascii_uppercase());
        if letters && self.public.is_match(value) {
            return false;
        }
        let field = field_before(before);
        if let Some(field) = &field {
            let last = field.rsplit(['_', '-', '.', ' ']).next().unwrap_or(field);
            if FIELDS.contains(&last) || FIELDS.contains(&field.as_str()) {
                return digits > ANNOUNCED || last.starts_with("last") && digits == 4;
            }
            if ABOUT_THINGS.contains(&last) {
                return false;
            }
            // `org=4471`: a field named after who the record is about.
            let party = field
                .split(['_', '-', '.', ' '])
                .any(|word| PARTIES.contains(&word.to_lowercase().as_str()));
            if party && digits >= ANNOUNCED && !(digits == 4 && is_year(value)) {
                return true;
            }
        }
        // `ticket 0083318`: a count never starts with a zero.
        if !letters
            && digits >= 7
            && value.starts_with('0')
            && !value.contains(['.', ',', ' ', '/', ':'])
        {
            return true;
        }
        // "error code 4417", "part number 8830-21"
        if about_a_thing(before) {
            return false;
        }
        let enough = digits >= ANNOUNCED || letters && digits >= 3 && value.len() >= 5;
        if enough && self.label.is_match(before) && !(digits == 4 && is_year(value)) {
            return true;
        }
        if letters && self.work.is_match(value) {
            return false;
        }
        let groups = || value.split(|c: char| !c.is_ascii_alphanumeric());
        let longest = groups().map(str::len).max().unwrap_or(0);
        let data = field.is_some() || in_a_row(m);
        let least = if data { IN_DATA } else { ALONE };
        match (letters, groups().count()) {
            (false, 1) => digits >= least,
            // "10 20 30 40", "1920 1080"
            (false, _) => {
                digits >= ALONE
                    && longest >= 3
                    && (!is_thousands(value) || digits == 9 && is_aside(m))
                    && !groups().all(is_year)
                    || is_case_number(value)
            }
            (true, 1) => {
                digits >= ALONE - 1 && (value.len() >= 9 || is_letter_and_number(value))
                    || is_short_code(value)
            }
            // `INB-20417`, `HM-7741-0093-IE`, `2025/11873/C`
            // of work: `fixes SHOP-20417`.
            (true, _) if is_about_work(before) => false,
            (true, _) => {
                digits >= 5 && groups().any(|g| digits_of(g) >= 5)
                    || digits >= 7 && groups().any(|g| digits_of(g) >= 4)
                    || digits >= 9 && groups().count() >= 4
                    || is_series(value)
            }
        }
    }
}

/// Whether the words before are those of a list of tasks: its keys are written
/// like the numbers of customers.
fn is_about_work(before: &str) -> bool {
    #[rustfmt::skip]
    const WORK: &[&str] = &[
        "ticket", "tickets", "jira", "issue", "issues", "commit", "commits", "branch", "branche", "merge", "merged", "fix", "fixes", "fixed", "closes", "closed", "resolves", "refs", "sprint", "epic", "backlog", "story", "stories", "pr", "mr", "feat", "chore", "revert",
    ];
    before
        .split(|c: char| !c.is_alphanumeric())
        .rev()
        .filter(|word| !word.is_empty())
        .take(5)
        .any(|word| WORK.contains(&word.to_lowercase().as_str()))
}

/// `KLNT-4417`: a few capitals and a number of four digits, which is no year.
fn is_series(value: &str) -> bool {
    value.split_once('-').is_some_and(|(series, number)| {
        (1..=6).contains(&series.len())
            && series.bytes().all(|b| b.is_ascii_uppercase())
            && (4..=8).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
            && !is_year(number)
    })
}

/// `M0617732`.
fn is_letter_and_number(value: &str) -> bool {
    value.len() == 8
        && value.starts_with(|c: char| c.is_ascii_uppercase())
        && value[1..].bytes().all(|b| b.is_ascii_digit())
}

/// `2022/4471/`, the number of a case in its year.
fn is_case_number(value: &str) -> bool {
    let mut parts = value.split('/');
    parts.next().is_some_and(is_year)
        && parts
            .next()
            .is_some_and(|number| (4..=8).contains(&number.len()) && !is_year(number))
}

/// Whether the number stands alone in brackets, or in its cell: a count stands
/// in a sentence.
fn is_aside(m: &Match) -> bool {
    m.before(1) == "(" && m.after(1) == ")"
}

/// `S9117103G`: one or two letters, then seven digits or more, then letters.
fn is_short_code(value: &str) -> bool {
    let middle = value.trim_matches(|c: char| c.is_ascii_uppercase());
    middle.len() >= 7
        && middle.bytes().all(|b| b.is_ascii_digit())
        && value.ends_with(|c: char| c.is_ascii_uppercase())
}

/// `4471 203 886 VK` in a cell: two letters end the code.
fn with_suffix(text: &str, range: Range<usize>) -> Range<usize> {
    let rest = &text.as_bytes()[range.end..];
    let letters =
        matches!(rest, [b' ', a, b, ..] if a.is_ascii_uppercase() && b.is_ascii_uppercase());
    let closed = rest
        .get(3)
        .is_none_or(|b| matches!(b, b'~' | b'^' | b'|' | b';' | b'\t' | b'\n'));
    let marked = text[..range.start].ends_with(['~', '^', '|', ';', '\t']);
    match letters && closed && marked {
        true => range.start..range.end + 3,
        false => range,
    }
}

fn digits_of(group: &str) -> usize {
    group.bytes().filter(u8::is_ascii_digit).count()
}

/// Whether nothing glued to the value makes it a part of something longer: a
/// path, a hash, an identifier of code, a decimal number.
fn is_free(m: &Match) -> bool {
    let before = m.before(8);
    let after = m.after(8);
    let glued_before = before.ends_with(|c: char| {
        c.is_alphanumeric() || matches!(c, '_' | '/' | '\\' | '%' | '$' | '€' | '£' | '+' | '&')
    }) || before.ends_with(['~', '^'])
        && !before[..before.len() - 1].ends_with(|c: char| c.is_ascii_alphanumeric())
        || before.ends_with(['-', '.', ',', ':', '#', '@'])
            && before[..before.len() - 1].ends_with(|c: char| c.is_ascii_alphanumeric())
            && !(before.ends_with(':')
                && !before[..before.len() - 1].ends_with(|c: char| c.is_ascii_digit()))
            && !(before.ends_with(',') && m.value().len() >= IN_DATA);
    let mut next = after.chars();
    let glued_after = match next.next() {
        Some(c) if c.is_alphanumeric() => true,
        Some('_' | '%' | '€' | '£' | '$' | '°' | '\\' | '(' | '²') => true,
        Some('-' | '/' | '.' | ':' | '@' | '+') => next.next().is_some_and(|c| c.is_alphanumeric()),
        Some(',') => next.next().is_some_and(|c| c.is_ascii_digit()) && m.value().len() < IN_DATA,
        _ => false,
    };
    !glued_before && !glued_after
}

/// Dates, times, versions, addresses of machines, round and sample numbers.
fn is_notation(value: &str, digits: usize) -> bool {
    let plain: String = value.chars().filter(char::is_ascii_digit).collect();
    if plain.len() == value.len() {
        let number: u128 = plain.parse().unwrap_or(0);
        let next = number.wrapping_add(1);
        let power = number > 0 && (number.is_power_of_two() || next.is_power_of_two());
        let round = digits < 14 && plain.ends_with("0000");
        let epoch = matches!(digits, 10 | 13 | 16 | 19)
            && matches!(&plain[..2], "14" | "15" | "16" | "17" | "18");
        return power || round || epoch || is_stamp(&plain) || is_sample(&plain);
    }
    let groups: Vec<&str> = value.split(['-', '/', '.', ' ']).collect();
    let numeric = groups
        .iter()
        .all(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit()));
    // `10.4.0.12 255.255.255.0`
    let quads = value.split(' ').any(|part| {
        part.split('.').count() == 4 && part.split('.').all(|g| (1..=3).contains(&g.len()))
    });
    if quads {
        return true;
    }
    if !numeric {
        // "2024-W12", "2025-11-03T08", "Q3 2024"
        return groups.first().is_some_and(|g| is_year(g)) && digits < 10 && !is_case_number(value)
            || is_stamp(&plain) && value.trim_end_matches('Z').split('T').count() == 2
            || is_sample(&plain);
    }
    let sizes: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    let date = matches!(sizes[..], [4, 1..=2, 1..=2] | [1..=2, 1..=2, 4])
        && groups.iter().any(|g| is_year(g))
        || matches!(sizes[..], [1..=2, 1..=2, 2])
        || matches!(sizes[..], [4, 2, 2, ..]) && is_year(groups[0]);
    let dotted = value.contains('.') && !value.contains([' ', '-', '/']);
    let version =
        dotted && (groups.len() == 2 || groups.len() <= 4 && sizes.iter().all(|s| *s <= 3));
    date || version || is_sample(&plain)
}

/// `20251103`, `20251103081402`.
fn is_stamp(digits: &str) -> bool {
    let part = |range: Range<usize>| digits.get(range).and_then(|part| part.parse::<u32>().ok());
    matches!(digits.len(), 8 | 10 | 12 | 14 | 17)
        && part(0..4).is_some_and(|year| (1900..2100).contains(&year))
        && part(4..6).is_some_and(|month| (1..=12).contains(&month))
        && part(6..8).is_some_and(|day| (1..=31).contains(&day))
}

/// `123456789`, `00000000`, `987654321`: written in examples.
fn is_sample(digits: &str) -> bool {
    let steps = |step: i16| {
        digits
            .as_bytes()
            .windows(2)
            .all(|pair| (i16::from(pair[1]) - i16::from(pair[0]) - step).rem_euclid(10) == 0)
    };
    digits.len() > 4 && (steps(0) || steps(1) || steps(-1))
}

fn is_year(group: &str) -> bool {
    group.len() == 4 && (group.starts_with("19") || group.starts_with("20"))
}

/// `67 391 582`, `1.850.000`: how a count is written, and few identifiers.
fn is_thousands(value: &str) -> bool {
    let mut groups = value.split([' ', '.', '\'']);
    groups
        .next()
        .is_some_and(|g| (1..=3).contains(&g.len()) && !g.starts_with('0'))
        && groups.all(|g| g.len() == 3)
}

/// Whether the words around make it an amount, a size or a count.
fn is_quantity(m: &Match, value: &str) -> bool {
    let after = m.after(24);
    let word = after.trim_start_matches([' ', '\u{a0}']);
    let word: String = word
        .chars()
        .take_while(|c| c.is_alphabetic() || matches!(c, '€' | '$' | '£' | '%' | '°' | '²' | '₹'))
        .collect::<String>()
        .to_lowercase();
    // "4 patients" counts, "patient 4417 absent" does not.
    let unit = after.starts_with([' ', '\u{a0}'])
        && (COUNTED.contains(&word.as_str()) || UNITS.contains(&word.as_str()));
    let money = m.before(6).trim_end().ends_with(['€', '$', '£', '₹', '¥'])
        || ["Rs", "Rs.", "EUR", "USD", "GBP", "CHF", "INR"]
            .iter()
            .any(|sign| m.before(6).trim_end().ends_with(sign));
    let cents = after.strip_prefix(',').or_else(|| after.strip_prefix('.'));
    let cents = cents.is_some_and(|rest| {
        rest.bytes().take_while(u8::is_ascii_digit).count() == 2
            && !rest[2..].starts_with(|c: char| c.is_ascii_digit())
    });
    unit || money || cents && value.len() < 14
}

#[rustfmt::skip]
const UNITS: &[&str] = &[
    "€", "$", "£", "%", "°", "₹", "euro", "k", "m", "mm", "cm", "km", "kg", "g", "mg", "ml", "l", "w", "kw", "kwh", "mwh", "wh", "v", "a", "mah", "hz", "khz", "mhz", "ghz", "dpi", "ppm", "bar",
    "pa", "db", "kib", "mib", "gib", "tb", "to", "ns", "us", "µs", "s", "h", "x", "px", "pt", "rows", "records", "lignes", "entries", "entrées", "items", "requests", "requêtes", "hits", "tokens",
    "habitants", "inhabitants", "citizens", "voters", "visiteurs", "visitors", "views", "vues", "downloads", "copies", "exemplaires", "pages", "mots", "words", "vehicles", "véhicules", "units",
    "unités", "pieces", "pièces", "stück", "pcs", "ohm", "ohms", "iterations", "steps", "events", "messages", "objects", "clients", "customers", "employees", "salariés", "shares", "actions",
    "yen", "rupees", "roupies", "fcfa", "cfa", "dh", "mad", "chf", "gbp", "usd", "inr", "jpy", "dollar", "pounds", "livres", "francs", "pesos", "reais", "rials", "points", "miles", "steps", "people", "tonnes", "tons",
];

/// `user_id` in `user_id=4417`, `"user_id": "4417"`, `@tfn='4417'`.
fn field_before(before: &str) -> Option<String> {
    let name = before.trim_end_matches(['"', '\'', ' ']);
    let spaced = before.len() - name.len() > 2;
    let separator = name.ends_with('=') || name.ends_with("\":") || name.ends_with("':");
    let name = name
        .trim_end_matches([':', '='])
        .trim_end_matches(['"', '\'', ' ']);
    let start = name
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .last()
        .map(|(i, _)| i)?;
    (separator && !spaced).then(|| crate::keys::words(&name[start..]))
}

/// Whether one of the two words before a number says it is about a thing.
fn about_a_thing(before: &str) -> bool {
    let near = before.trim_end_matches([' ', ':', '=', '#', '(', '"', '\'', '-']);
    if before.len() - near.len() > 4 {
        return false;
    }
    let words: Vec<String> = near
        .rsplit(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(3)
        .map(str::to_lowercase)
        .collect();
    let says = |word: &String| ABOUT_THINGS.contains(&word.as_str());
    let passes = |word: &String| {
        matches!(
            word.as_str(),
            "number"
                | "no"
                | "n"
                | "nr"
                | "num"
                | "numéro"
                | "numero"
                | "nummer"
                | "id"
                | "is"
                | "est"
                | "de"
                | "of"
                | "code"
                | "à"
                | "to"
                | "at"
        )
    };
    words.first().is_some_and(says)
        || words.first().is_some_and(passes) && words.get(1).is_some_and(says)
        || words.first().is_some_and(passes)
            && words.get(1).is_some_and(passes)
            && words.get(2).is_some_and(says)
}

/// Whether the value is a cell: tabs, pipes, semicolons or commas around it.
fn in_a_row(m: &Match) -> bool {
    let mark = |c: char| matches!(c, '\t' | '|' | ';' | ',');
    let left = m.before(3).trim_end_matches([' ', '\'', '"']);
    let right = m.after(3).trim_start_matches([' ', '\'', '"']);
    left.ends_with(mark) || right.starts_with(|c| mark(c) && c != ',')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        Unexplained::new()
            .unwrap()
            .find(text, |range| found.push(&text[range]));
        found
    }

    #[test]
    fn identifiers_are_found_whatever_their_name() {
        for (text, value) in [
            ("svc id: AVC000873512904", "AVC000873512904"),
            ("the gas meter 0733 4182 590 is stuck", "0733 4182 590"),
            ("call the desk, extension 2841, about it", "2841"),
            ("compteur 21874400931845 illisible", "21874400931845"),
            ("badge 1F-88-C2 perdu", "1F-88-C2"),
            ("pv 2024/008812 du 3 mai", "2024/008812"),
            ("from=491712204418 text=hi", "491712204418"),
            ("EXEC x @first='A', @tfn='712558031';", "712558031"),
            ("V1\tLakeside\t500300771201\tNEFT", "500300771201"),
            ("my ic is T8834120J", "T8834120J"),
            ("le dossier RET-40-228190 traîne", "RET-40-228190"),
            ("police 8831207 K 04, choc", "8831207 K 04"),
            ("Mitgliedsnummer 8812 330 471", "8812 330 471"),
            ("facture 2025-00812 en retard", "2025-00812"),
            ("ref QX-20914 reçue", "QX-20914"),
            ("Employee code INB-20417. Kindly", "INB-20417"),
            ("Policy HM-7741-0093-IE, storm", "HM-7741-0093-IE"),
            ("dossier RQTH 2022/4471/B au nom", "2022/4471/B"),
            ("champ 'gsm' -> \"0486 33 07\"", "0486 33 07"),
            ("Le parent de Besa (661 820 447) demande", "661 820 447"),
            ("Anne~4471 203 886 VK~312B", "4471 203 886 VK"),
            ("Chart M0617732. Signed", "M0617732"),
            ("transit 20417, puis", "20417"),
            ("MCALLISTER, sec code 7082. Merchant", "7082"),
            ("old book PA 4471829, issued", "PA 4471829"),
            ("Dossier MDPH 2025/11873/C, suivi", "2025/11873/C"),
            ("last4=0093 insufficient", "0093"),
            ("mon numéro adhérent club est le 7730412.", "7730412"),
            ("job=export org=5512 file=a.csv", "5512"),
            ("\"user\":\"x\",\"tenant_id\":7731,\"ip\"", "7731"),
            ("parked, ticket 0041197. Owner", "0041197"),
        ] {
            assert_eq!(found(text), [value], "{text}");
        }
    }

    #[test]
    fn explained_numbers_are_left_alone() {
        for text in [
            "SELECT returned 18234567 rows in 4.21 s",
            "67 391 582 habitants en 2017, 68 374 591 en 2024",
            "built on 20251103, then 20251103081402",
            "ts=1718812345 and 1718812345678 in ms",
            "timeout is 300000, max 2147483647, size 104857600",
            "KB5046617, CVE-2024-38063 and RFC 9110",
            "commit 9f2c1ab, id 550e8400-e29b-41d4-a716-446655440000",
            "error code 80070057, part number 8830-21177",
            "price 1250000 USD, or 45000000 euros",
            "version 10.0.19045.3570 on 192.168.10.24",
            "customer 1234567890 is a sample",
            "le ticket 99120 puis le ticket INC-40871",
            "PROJ-4417, US-20417 and article L1234-5",
            "let mask = 0xFF00FF00FF; x = 4294967295;",
            "https://example.com/issues/20417733",
            "client since 2019, account opened 2021",
            "ratio 0.91234567 of 12.34567890",
            "S-1-5-32-544",
            "\"GET /paie.pdf HTTP/1.1\" 200 88213 \"-\"",
            "DTSTART:20240612T130000Z and 2024-06-01T10:15:30.123456Z",
            "ip address 10.4.0.12 255.255.255.0",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }
}
