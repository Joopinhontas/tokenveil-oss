//! Findings that name nobody once the whole of them is read.
//!
//! The models see a name in `John Doe`, in `CNSS`, in "Baudelaire" of a lesson
//! and in "souffle fonctionnel bénin". Nothing is lost by leaving these in
//! clear, and a text full of tokens is a text the assistant no longer
//! understands. What a rule found with a label or a shape is left alone: only
//! the guesses of the models, below [`SURE`], are dropped here by their
//! meaning.

use std::cell::LazyCell;
use std::ops::Range;
use std::sync::LazyLock;

use crate::pattern::Regex;

use crate::generic::{is_tied, words_of};
use crate::lexicon::{is_family, is_given};
use crate::names::{follows_preposition, ADDRESS_WORDS};
use crate::peoples::{is_people, is_thing_of_people};
use crate::referred::{self, Reference};
use crate::things::{is_common_noun, is_kind_of_user, is_program, is_salutation, writes_capitals};
use crate::words::{is_in_dictionary, is_inflected};
use crate::Finding;

/// Score of the findings that a rule explains.
const SURE: f32 = 0.95;

/// Drops what names nobody, and cuts the secrets of an address at the end of
/// their parameter.
pub(crate) fn drop(text: &str, findings: &mut Vec<Finding>) {
    for reference in referred::find(text) {
        follow(&reference, findings);
    }
    for finding in findings.iter_mut() {
        // "Gehalt Autohaus Wendt"
        if finding.score < SURE {
            let value = &text[finding.range.clone()];
            let first = value.split(' ').next().unwrap_or_default();
            if first.len() < value.len() && MOVEMENTS.contains(&first) {
                finding.range.start += first.len() + 1;
            }
        }
        if matches!(finding.entity, "PASSWORD" | "API_SECRET") {
            end_of_parameter(text, &mut finding.range);
            inner_value(text, &mut finding.range);
        }
    }
    let people: Vec<Range<usize>> = findings
        .iter()
        .filter(|finding| finding.entity == "PERSON")
        .map(|finding| finding.range.clone())
        .collect();
    // "Paul Smith" is a brand and thousands of people.
    let companies: Vec<Range<usize>> = findings
        .iter()
        .filter(|finding| finding.entity == "ORGANIZATION")
        .map(|finding| finding.range.clone())
        .collect();
    let culture = LazyCell::new(|| is_about_culture(text));
    let music = LazyCell::new(|| crate::music::is_about_music(text));
    // "Michael" inside "Michael Jackson": the parts of an artist go with it.
    let artists: Vec<Range<usize>> = findings
        .iter()
        .filter(|finding| matches!(finding.entity, "PERSON" | "ORGANIZATION" | "LOCATION"))
        .filter(|finding| crate::music::is_artist(text, &finding.range, *music))
        .map(|finding| finding.range.clone())
        .collect();
    let careful = LazyCell::new(|| writes_capitals(text));
    findings.retain(|finding| {
        let value = &text[finding.range.clone()];
        let guessed = finding.score < SURE;
        if is_size_of_file(text, &finding.range) || is_public_number(finding.entity, value) {
            return false;
        }
        // "row 212", "-p 2222"
        let number = value.bytes().all(|b| b.is_ascii_digit());
        if number && finding.entity == "LOCATION" && finding.score <= crate::scan::NOT_SWEPT {
            return false;
        }
        if guessed && finding.entity == "LOCATION" && crate::generic::is_country(value) {
            return false;
        }
        if guessed
            && matches!(finding.entity, "PERSON" | "ORGANIZATION" | "LOCATION")
            && is_program(text, &finding.range)
        {
            return false;
        }
        if guessed
            && matches!(finding.entity, "PERSON" | "ORGANIZATION" | "LOCATION")
            && (is_people(text, &finding.range, people.iter()) || is_thing_of_people(value))
        {
            return false;
        }
        if guessed
            && matches!(finding.entity, "PERSON" | "ORGANIZATION" | "LOCATION")
            && (is_setting(text, &finding.range)
                || is_region(value)
                || is_jotted(text, &finding.range))
        {
            return false;
        }
        // "Reykjavik", which a model doubtfully takes for somebody.
        if finding.entity == "PERSON"
            && finding.score <= 0.4
            && crate::lexicon::is_town(value)
            && !is_given(value)
            && !is_family(value)
        {
            return false;
        }
        // "Morgan Stanley", whose two halves are names.
        if finding.entity == "PERSON"
            && guessed
            && value.contains(' ')
            && (crate::generic::is_known_everywhere(text, &finding.range)
                && (!is_full_name(value) || companies.contains(&finding.range))
                || crate::generic::is_branded(value))
        {
            return false;
        }
        if guessed
            && matches!(finding.entity, "PERSON" | "ORGANIZATION" | "LOCATION")
            && is_in_public_name(text, &finding.range)
        {
            return false;
        }
        // A model may take "Badinter" for a place.
        if (matches!(finding.entity, "PERSON" | "ORGANIZATION")
            || guessed && finding.entity == "LOCATION" && !crate::lexicon::is_on_the_map(value))
            && (is_famous(value) && (*culture || is_unmistakable(text, &finding.range))
                || *culture
                    && (crate::lexicon::is_public_person(value)
                        || crate::lexicon::is_public_surname(value))
                    && !crate::generic::is_private(text, &finding.range)
                || is_title_of_work(text, &finding.range)
                // "What would Marcus Aurelius say?"
                || crate::lexicon::is_public_person(value)
                    && !is_full_name(value)
                    && is_unmistakable(text, &finding.range)
                    && !crate::generic::is_private(text, &finding.range))
        {
            return false;
        }
        if matches!(finding.entity, "PERSON" | "ORGANIZATION" | "LOCATION")
            && (artists.iter().any(|artist| {
                artist.start <= finding.range.start && finding.range.end <= artist.end
            }) || crate::music::is_title(text, &finding.range, *music))
        {
            return false;
        }
        !match finding.entity {
            "EMAIL_ADDRESS" => is_sample_address(value),
            "PASSWORD" | "API_SECRET" => is_stamp(value) || is_syntax(text, &finding.range),
            "SYSTEM_USER" => {
                is_stamp(value) || value == "Disconnected" || is_kind_of_user(text, &finding.range)
            }
            "BANK_ACCOUNT" | "NATIONAL_ID" => is_amount(value),
            "PERSON" => {
                is_sample_person(value)
                    || finding.score <= crate::scan::NOT_SWEPT && is_run_of_things(value)
                    || is_common_noun(text, &finding.range, || *careful)
                    || guessed
                        && (is_salutation(text, &finding.range)
                            || is_title_of_column(text, &finding.range)
                            || is_ordinary_run(text, &finding.range)
                            || is_unknown_word(value)
                            || is_body(text, &finding.range)
                            || is_eponym(text, &finding.range))
            }
            "ORGANIZATION" => {
                guessed && (is_body(text, &finding.range) || is_function(text, &finding.range))
            }
            "LOCATION" => {
                guessed
                    && (is_eponym(text, &finding.range)
                        || is_anywhere(value)
                        || is_instruction(text, &finding.range))
            }
            _ => false,
        }
    });
    drop_lone_places(text, findings);
    keep_people(text, findings);
}

/// "Aline Aubrac": a first name, then a word that is also a region or a firm,
/// is somebody, unless a legal form or a trade makes it a company. A model may
/// read a company or a place there: the person found on the same words wins.
fn keep_people(text: &str, findings: &mut [Finding]) {
    let people: Vec<Range<usize>> = findings
        .iter()
        .filter(|finding| finding.entity == "PERSON")
        .map(|finding| finding.range.clone())
        .collect();
    for finding in findings.iter_mut() {
        if !matches!(finding.entity, "ORGANIZATION" | "LOCATION") {
            continue;
        }
        let named = |range: &Range<usize>| {
            let words: Vec<&str> = text[range.clone()].split(' ').collect();
            let next = text[range.end..]
                .trim_start_matches([' ', ','])
                .split(|c: char| !(c.is_alphanumeric() || c == '.'))
                .next()
                .unwrap_or_default();
            words.len() <= 3
                && is_given(words[0])
                && words
                    .iter()
                    .all(|word| word.starts_with(char::is_uppercase))
                && !words
                    .iter()
                    .chain([&next])
                    .any(|word| crate::generic::is_company_word(word))
        };
        // "Uzerche" inside "Ulysse Uzerche", "Elsa Estrade" told a place.
        let seen = people.iter().any(|person| {
            person.start <= finding.range.start && finding.range.end <= person.end && named(person)
                || finding.range.start <= person.start
                    && person.end <= finding.range.end
                    && named(&finding.range)
        });
        if seen {
            finding.entity = "PERSON";
        }
    }
}

/// "Un itinéraire de Nevers à Angers": the places of a text that names nobody
/// and holds nothing else of anybody.
fn drop_lone_places(text: &str, findings: &mut Vec<Finding>) {
    let is_place = |finding: &Finding| {
        finding.entity == "LOCATION"
            && finding.score < SURE
            && crate::names::is_lone(text, &finding.range, crate::lexicon::is_on_the_map)
            && !crate::generic::is_private(text, &finding.range)
    };
    let places: Vec<Range<usize>> = findings
        .iter()
        .filter(|finding| is_place(finding))
        .map(|finding| finding.range.clone())
        .collect();
    // "Chambord", a castle for one model and somebody for another; "Arthur's
    // Seat", a hill that a model takes for somebody.
    let in_place = |finding: &Finding| {
        let value = &text[finding.range.clone()];
        let rest = &text[finding.range.end..];
        let tail = rest
            .strip_prefix("'s ")
            .or_else(|| rest.strip_prefix("’s "))
            .map(|after| {
                let word = after
                    .split(|c: char| !c.is_alphanumeric())
                    .next()
                    .unwrap_or_default();
                &rest[..rest.len() - after.len() + word.len()]
            })
            .filter(|tail| {
                tail.trim_end().chars().last().is_some() && tail.contains(char::is_uppercase)
            })
            .unwrap_or_default();
        let whole = format!("{value}{tail}");
        let mapped = finding.entity == "PERSON"
            && whole.contains(' ')
            && !is_full_name(&whole)
            && crate::lexicon::is_on_the_map(&whole);
        mapped
            || finding.score < SURE
                && places.iter().any(|place| {
                    place.start <= finding.range.start && finding.range.end <= place.end
                })
    };
    // A large town says little, even next to somebody.
    let near: Vec<Range<usize>> = findings
        .iter()
        .filter(|finding| finding.entity != "LOCATION" || !is_place(finding))
        .filter(|finding| !in_place(finding))
        .map(|finding| finding.range.clone())
        .collect();
    findings.retain(|finding| {
        !(is_place(finding)
            && crate::names::is_lone(text, &finding.range, crate::lexicon::is_large_town)
            && !near
                .iter()
                .any(|other| crate::names::touches(text, other, &finding.range)))
    });
    if !places.is_empty() && !is_about_somebody(text) && findings.iter().all(in_place) {
        findings.clear();
    }
}

/// Whether a text tells the life of somebody whom it does not name.
fn is_about_somebody(text: &str) -> bool {
    #[rustfmt::skip]
    const LIVES: &[&str] = &[
        "patient", "patiente", "diagnosed", "cancer", "pregnant", "enceinte", "hiv", "vih", "depression", "dépression", "arrested", "tribunal", "court", "divorce", "burglary", "cambriolage", "victim", "victime", "witness", "témoin", "salary", "salaire", "fired", "licenciement", "licencié", "suicide", "surgery", "opération",
        "mother", "father", "mère", "père", "brother", "sister", "frère", "sœur", "uncle", "aunt", "oncle", "tante", "cousin", "cousine", "daughter", "wife", "husband", "fille", "femme", "mari", "widow", "veuve", "veuf", "ex", "neighbour", "neighbor", "voisin", "voisine", "colleague", "collègue", "boss", "patron", "patronne", "employee", "employé", "employée", "salarié", "salariée", "doctor", "médecin", "nurse", "infirmier", "infirmière", "mayor", "maire", "baker", "boulanger", "boulangère", "died", "décédé", "décédée", "mort", "morte", "enterrement", "funeral",
        "customer", "customers", "client", "clients", "cliente", "supplier", "fournisseur", "employer", "employeur", "agence", "branch", "warehouse", "entrepôt", "usine", "factory", "plant", "succursale", "filiale", "subsidiary",
    ];
    words_of(text)
        .iter()
        .any(|word| LIVES.contains(&word.as_str()))
}

/// `effort: max`, `https://directory.example/lyon`: a lowercase word that is
/// the value of a setting or a page of a site, however much it looks like a
/// name.
fn is_setting(text: &str, range: &Range<usize>) -> bool {
    /// Keys whose value is somebody or something of theirs.
    #[rustfmt::skip]
    const ABOUT_PEOPLE: &[&str] = &[
        "name", "nom", "by", "par", "from", "to", "cc", "de", "for", "pour", "author", "auteur", "contact", "owner", "client", "customer", "patient", "who", "qui",
        "user", "login", "manager", "city", "ville", "town", "place", "lieu", "address", "adresse", "site", "company", "host", "team", "tenant", "project",
    ];
    let value = &text[range.clone()];
    if value.contains(char::is_uppercase) || value.contains([' ', '-', '.', '_']) {
        return false;
    }
    let line = text[..range.start].rsplit('\n').next().unwrap_or_default();
    let rest = text[range.end..].lines().next().unwrap_or_default();
    let run = line
        .rsplit([' ', '"', '\'', '(', '<', '`'])
        .next()
        .unwrap_or_default();
    if let Some((_, path)) = run.split_once("://") {
        let folder = path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default();
        return path.ends_with(['/', '='])
            && path.contains('/')
            && !crate::slots::is_container(folder);
    }
    let Some(head) = line
        .trim_end_matches([' ', '"', '\'', '`'])
        .strip_suffix([':', '='])
    else {
        return false;
    };
    let head = head.trim_end_matches(['"', '\'', ' ']);
    let key = head
        .rsplit(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .next()
        .unwrap_or_default();
    let closed = rest.is_empty() || rest.starts_with(['"', '\'', '`', ',', '}', ';']);
    let opening =
        head[..head.len() - key.len()].trim_matches([' ', '-', '*', '"', '\'', '{', '`', ',']);
    let first = key.chars().next();
    closed
        && first.is_some_and(|c| c.is_ascii_alphabetic())
        && (opening.is_empty() || line.ends_with('"') || rest.starts_with('`'))
        && key.is_ascii()
        && crate::technical::explain(&key.to_lowercase()) <= crate::technical::Piece::Software
        && crate::keys::kind_of(key).is_none()
        && !ABOUT_PEOPLE.contains(&key.to_lowercase().as_str())
}

/// `1675` of `-rw-r--r--  1 ada  staff  1675 Nov 30 09:12 notes.txt`.
fn is_size_of_file(text: &str, range: &Range<usize>) -> bool {
    let digits = text[range.clone()].bytes().all(|b| b.is_ascii_digit());
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let mode = &text.as_bytes()[start..range.start];
    digits
        && mode.len() > 10
        && matches!(mode[0], b'-' | b'd' | b'l')
        && mode[1..10].iter().all(|b| b"rwxsStT-".contains(b))
        && text[range.end..]
            .trim_start()
            .starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// Free lines that companies publish, and the numbers of test cards.
/// A first name, then a surname.
fn is_full_name(value: &str) -> bool {
    let words: Vec<&str> = value.split(' ').collect();
    words.first().is_some_and(|word| is_given(word))
        && words.last().is_some_and(|word| is_family(word))
}

fn digits_of(value: &str) -> String {
    value.chars().filter(char::is_ascii_digit).collect()
}

fn is_public_number(entity: &str, value: &str) -> bool {
    // `0000000`, and the date that fills an empty column.
    if digits_of(value).len() >= 5 && digits_of(value).bytes().all(|b| b == b'0') {
        return true;
    }
    if entity == "DATE_OF_BIRTH"
        && ["1900-01-01", "01/01/1900", "0001-01-01", "9999-12-31"].contains(&value)
    {
        return true;
    }
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    match entity {
        "PHONE_NUMBER" => {
            let french =
                digits.len() == 10 && ["080", "0969"].iter().any(|head| digits.starts_with(head));
            let national = digits.strip_prefix('1').unwrap_or(&digits);
            let american = national.len() == 10
                && ["800", "888", "877", "866", "855", "844", "833"]
                    .iter()
                    .any(|head| national.starts_with(head));
            french || american && !value.starts_with('+')
        }
        "CREDIT_CARD" => matches!(digits.as_str(), "4242424242424242" | "4111111111111111"),
        _ => false,
    }
}

/// Movements of an account.
#[rustfmt::skip]
const MOVEMENTS: &[&str] = &[
    "Gehalt", "Miete", "Lohn", "Strom", "Überweisung", "Lastschrift", "Gutschrift", "Einkauf", "Dauerauftrag", "Rente", "Zinsen", "Versicherung", "Bargeld",
    "Abbuchung", "Einzahlung", "Auszahlung", "Kaution", "Rückzahlung", "Nebenkosten", "Salaire", "Loyer", "Virement", "Prélèvement", "Salary", "Rent",
    "Freshman", "Sophomore", "Junior", "Senior", "Captain", "Valedictorian",
];

/// "hx GERD", "ok nickel", "Gehalt", "300,00 Miete": what the models take for
/// a name in notes, chats and statements of accounts.
fn is_jotted(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let before = &text[..range.start];
    let acronym = value.len() <= 6 && value.chars().all(|c| c.is_ascii_uppercase());
    let word = before
        .trim_end()
        .rsplit(|c: char| !c.is_alphanumeric() && c != '/')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let digit = |c: char| c.is_ascii_digit();
    let amount = value.starts_with(digit)
        && before
            .strip_suffix([',', '.'])
            .is_some_and(|head| head.ends_with(digit));
    let last = value.rsplit(' ').next().unwrap_or_default();
    let document = value.contains(' ')
        && [
            "Description",
            "Letter",
            "Handbook",
            "Review",
            "Agenda",
            "Proposal",
            "Report",
            "Statement",
            "Summary",
            "Policy",
            "Checklist",
            "Template",
            "Outline",
            "Application",
            "Agreement",
            "Notice",
            "Announcement",
            "Invitation",
            "Newsletter",
            "Memo",
            "Worksheet",
            "Schedule",
            "Training",
            "Meeting",
            "Conference",
            "Certificate",
            "Form",
        ]
        .contains(&last);
    let noted = ["hx", "dx", "pmh", "pmhx", "ddx", "r/o", "atcd"].contains(&word.as_str());
    let agreed = ["ok", "oki", "okay", "cool", "thx"].contains(&word.as_str());
    amount
        || document
        || acronym && noted
        || agreed && value.chars().all(char::is_lowercase)
        || !value.contains(char::is_alphabetic) && value.contains([',', '.'])
        || MOVEMENTS.contains(&value)
}

/// "Floor Wax", "Warehouse Associates": words of the dictionary only, none of
/// them anybody's name.
fn is_run_of_things(value: &str) -> bool {
    let words: Vec<&str> = value.split(' ').collect();
    (2..=4).contains(&words.len())
        && words.iter().all(|word| {
            let lower = word.to_lowercase();
            word.len() >= 3
                && word.starts_with(char::is_uppercase)
                && is_in_dictionary(&lower)
                && !is_given(&lower)
                && !is_family(&lower)
        })
}

/// `westeurope`, `eastus2`: a place of a cloud, not of somebody.
fn is_region(value: &str) -> bool {
    #[rustfmt::skip]
    const PARTS: &[&str] = &[
        "northcentral", "southcentral", "northeast", "southeast", "northwest", "southwest", "north", "south", "east", "west", "central", "europe", "france",
        "germany", "switzerland", "norway", "sweden", "poland", "italy", "spain", "canada", "brazil", "japan", "korea", "india", "australia", "asia", "uae", "qatar",
        "us", "uk", "eu", "ap", "sa", "me", "af", "ca",
    ];
    let mut rest = value.trim_end_matches(|c: char| c.is_ascii_digit());
    let mut count = 0;
    while let Some(part) = PARTS.iter().find(|part| rest.starts_with(**part)) {
        rest = rest[part.len()..].trim_start_matches('-');
        count += 1;
    }
    rest.is_empty() && count >= 2
}

/// Takes the words of a reference ("the usual one") out of the secrets and of
/// the accounts, and masks the value that follows it.
fn follow(reference: &Reference, findings: &mut Vec<Finding>) {
    let words = &reference.words;
    findings.retain_mut(|finding| {
        let range = &mut finding.range;
        if !matches!(
            finding.entity,
            "PASSWORD" | "API_SECRET" | "COMMON_PASSWORD" | "SYSTEM_USER"
        ) || range.end <= words.start
            || range.start >= words.end
        {
            return true;
        }
        match &reference.value {
            Some(value) if range.end > value.start => {
                range.start = range.start.max(value.start);
                true
            }
            _ => false,
        }
    });
    if let Some(value) = &reference.value {
        findings.push(Finding {
            range: value.clone(),
            entity: "PASSWORD",
            score: 1.0,
        });
    }
}

/// `?password=x&useSSL=true`: the value stops at the next parameter.
fn end_of_parameter(text: &str, range: &mut Range<usize>) {
    static NEXT: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"&[A-Za-z][A-Za-z_-]{2,30}(?:=|$)").ok());
    let before = &text[..range.start];
    let Some(before) = before.strip_suffix('=') else {
        return;
    };
    let name = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let parameter = name.ends_with(['?', '&']) || before[name.len()..].ends_with("_token");
    if !parameter {
        return;
    }
    if let Some(next) = NEXT
        .as_ref()
        .and_then(|next| next.find(&text[range.clone()]))
        .filter(|next| next.start() > 0)
    {
        range.end = range.start + next.start();
    }
}

/// `N'secret' MUST_CHANGE`, and the whole of `Driver={SQL Server};Pwd=secret`:
/// the secret is what the quotes or the last field hold.
fn inner_value(text: &str, range: &mut Range<usize>) {
    static FIELD: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"(?i);\s?(?:pwd|password)=").ok());
    let value = &text[range.clone()];
    if let Some(quoted) = value.strip_prefix("N'") {
        if let Some(end) = quoted.find("' ") {
            range.end = range.start + 2 + end + 1;
        }
        return;
    }
    let field = FIELD.as_ref().and_then(|field| field.find(value));
    if let Some(field) = field.filter(|field| field.end() + 3 < value.len()) {
        range.start += field.end();
    }
}

/// The rest of a schema (`"password":{"type":...`), of a line of `shadow` without
/// a password, or the folder of a mount.
fn is_syntax(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let schema = [":{", "{\"", ":["]
        .iter()
        .any(|open| value.starts_with(open));
    let shadow =
        value.bytes().all(|b| b.is_ascii_digit() || b == b':') && value.matches(':').count() >= 3;
    let mount = value.starts_with('/') && text[..range.start].ends_with("):");
    schema || shadow || mount
}

/// Addresses of examples: both the mailbox and the domain are made up.
fn is_sample_address(value: &str) -> bool {
    #[rustfmt::skip]
    const BOXES: &[&str] = &[
        "test", "tests", "foo", "bar", "baz", "a", "b", "c", "x", "y", "user", "username", "me", "you", "name", "someone", "nobody", "email", "mail", "john", "jane", "john.doe", "jane.doe", "johndoe", "example", "sample", "demo",
    ];
    const DOMAINS: &[&str] = &[
        "test", "foo", "bar", "baz", "a", "b", "c", "x", "y", "example", "domain", "email", "mail",
        "mysite", "yoursite", "acme",
    ];
    let lower = value.to_lowercase();
    lower.split_once('@').is_some_and(|(mailbox, domain)| {
        BOXES.contains(&mailbox)
            && domain
                .split_once('.')
                .is_some_and(|(name, end)| DOMAINS.contains(&name) && end.len() <= 7)
            // The test suites write to `test@mail.com`, people have `john@mail.com`.
            && !(domain == "mail.com" && mailbox != "test")
    })
}

fn is_sample_person(value: &str) -> bool {
    #[rustfmt::skip]
    const SAMPLES: &[&str] = &[
        "john doe", "jane doe", "john q. public", "joe bloggs", "foo bar", "foo", "bar", "foobar", "max mustermann", "erika mustermann", "juan pérez pérez", "fulano", "fulano de tal", "mario rossi rossi", "lorem ipsum", "monsieur x", "madame x", "mr x", "mrs x",
        "alice and bob", "tartempion",
    ];
    SAMPLES.contains(&value.to_lowercase().as_str())
}

/// `20251118093012Z`, the time of an event.
fn is_stamp(value: &str) -> bool {
    static STAMP: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"^(?:19|20)\d\d[01]\d[0-3]\d(?:T[0-2]\d[0-5]\d(?:[0-5]\d)?Z?|[0-2]\d[0-5]\d[0-5]\d(?:\.\d+)?Z)$").ok()
    });
    STAMP.as_ref().is_some_and(|stamp| stamp.is_match(value))
}

/// `1 250,00`, in the column next to the accounts.
fn is_amount(value: &str) -> bool {
    static AMOUNT: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"^[-+]?\d{1,3}(?:[ .,'\u{a0}\u{202f}]?\d{3}){0,3}[.,]\d{2}$").ok()
    });
    AMOUNT.as_ref().is_some_and(|amount| amount.is_match(value))
}

/// "souffle fonctionnel discret": several lowercase words of the dictionary,
/// none of which is a first name, after no title.
fn is_ordinary_run(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let words: Vec<&str> = value
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .collect();
    let before = text[..range.start]
        .trim_end()
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default()
        .to_lowercase();
    words.len() >= 2
        && value.contains(|c: char| c.is_ascii_alphabetic())
        && !value.contains(|c: char| c.is_uppercase() || c.is_ascii_digit())
        && words
            .iter()
            .all(|word| (is_in_dictionary(word) || is_inflected(word)) && !is_given(word))
        && !matches!(
            before.as_str(),
            "m" | "mr" | "mrs" | "ms" | "mme" | "mlle" | "madame" | "monsieur" | "dr" | "docteur"
        )
}

/// "Taille" of `Nom,Taille,Dossard`: another cell of the line is the title of
/// a column, and this one is a word.
fn is_title_of_column(text: &str, range: &Range<usize>) -> bool {
    let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |i| range.end + i);
    let line = &text[start..end];
    let value = &text[range.clone()];
    let word = is_in_dictionary(&value.to_lowercase()) || is_inflected(&value.to_lowercase());
    end < text.len()
        && word
        && [',', ';', '\t', '|'].iter().any(|separator| {
            let cells = || line.split(*separator).map(str::trim);
            cells().count() >= 3
                && cells().any(|cell| cell == value)
                && cells().any(|cell| crate::keys::kind_of(cell).is_some())
                && !line.contains(|c: char| c.is_ascii_digit())
        })
}

/// "la CNSS", "l'ADRI", "our DPA": a few capitals that nobody works for, buys
/// from or sells to are an authority, a procedure or a document.
fn is_body(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let bare = value
        .strip_prefix("l'")
        .or_else(|| value.strip_prefix("l’"))
        .or_else(|| value.strip_prefix("L'"))
        .unwrap_or(value);
    let acronym = (2..=5).contains(&bare.len()) && bare.bytes().all(|b| b.is_ascii_uppercase());
    // "la CNSS" has an article where a company or a person has none.
    let from = text.ceil_char_boundary(range.start.saturating_sub(8));
    let before = format!(" {}", text[from..range.start].to_lowercase());
    let article = bare.len() < value.len()
        || [
            " la ", " l'", " l’", " le ", " the ", " our ", " au ", " du ", " notre ",
        ]
        .iter()
        .any(|article| before.ends_with(article));
    // "CSAT" is a name in Hungary, but not among "AHT, FCR, CSAT".
    let named =
        (is_given(bare) || is_family(bare) && bare.len() > 3) && !among_acronyms(text, range);
    acronym
        && (article || !named && !is_tied(text, range))
        && !is_shouted(text, range)
        && !in_list(text, range)
}

/// Whether the item before or after in the list is an acronym as well.
fn among_acronyms(text: &str, range: &Range<usize>) -> bool {
    let is_acronym = |word: &str| {
        (2..=4).contains(&word.len())
            && word.bytes().all(|b| b.is_ascii_uppercase())
            && !is_given(word)
    };
    let before = text[..range.start].strip_suffix(", ").and_then(|before| {
        before
            .rsplit(|c: char| !c.is_alphanumeric())
            .next()
            .filter(|word| is_acronym(word))
    });
    let after = text[range.end..]
        .strip_prefix(", ")
        .and_then(|after| after.split(|c: char| !c.is_alphanumeric()).next())
        .filter(|word| is_acronym(word));
    before.is_some() || after.is_some()
}

/// Whether the words around are in capitals too: then capitals say nothing.
fn is_shouted(text: &str, range: &Range<usize>) -> bool {
    let line = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |i| range.end + i);
    let letters = |upper: bool| {
        text[line..range.start]
            .chars()
            .chain(text[range.end..end].chars())
            .filter(|c| c.is_alphabetic() && c.is_uppercase() == upper)
            .count()
    };
    letters(true) > letters(false)
}

/// Cells and fields hold the name of a company as it is, without a sentence.
fn in_list(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].trim_end_matches(' ');
    let after = text[range.end..].trim_start_matches(' ');
    let edge = |c: char| matches!(c, '|' | ';' | '\t' | '"' | '=');
    before.ends_with(edge) || before.ends_with(':') || after.starts_with(edge)
}

/// "poste de DAF", "Band 7": a job or a grade.
fn is_function(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let mut words = value.split(' ');
    let first = words.next().unwrap_or_default().to_lowercase();
    let count = text[range.end..]
        .strip_prefix(' ')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    (value.contains(' ') || count)
        && matches!(
            first.as_str(),
            "poste"
                | "band"
                | "grade"
                | "échelon"
                | "level"
                | "niveau"
                | "tier"
                | "statut"
                | "scale"
        )
        && words.all(|word| {
            let short = word.len() <= 4 && word.chars().all(|c| c.is_uppercase() || c.is_numeric());
            short || is_in_dictionary(word)
        })
}

/// "loi de Moore", "arrêt Blanco", "maladie de Lyme", "Moore's law": what
/// science, law and medicine call after somebody.
fn is_eponym(text: &str, range: &Range<usize>) -> bool {
    static NOTION: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(?:^|[^\p{L}])(?:loi|lois|principe|théorème|paradoxe|constante|équation|syndrome|maladie|effet|échelle|méthode|algorithme|diagramme|matrice|modèle|arrêt|amendement|rasoir|pyramide|courbe|indice|coefficient|test|nombre|suite|triangle|filtre",
            r"|law|principle|theorem|paradox|constant|equation|disease|effect|scale|method|algorithm|chart|matrix|number|curve)s? (?:de |d'|d’|du |des |of )?$"
        ))
        .ok()
    });
    const AFTER: &[&str] = &[
        "law",
        "principle",
        "theorem",
        "paradox",
        "constant",
        "equation",
        "syndrome",
        "disease",
        "effect",
        "scale",
        "method",
        "algorithm",
        "diagram",
        "chart",
        "matrix",
        "razor",
        "curve",
        "coefficient",
        "test",
        "amendment",
    ];
    let value = &text[range.clone()];
    let from = text.ceil_char_boundary(range.start.saturating_sub(40));
    // The models take "loi de Moore" whole, or "Moore".
    let name = value.rsplit(' ').next().unwrap_or(value);
    let notion = &text[from..range.end - name.len()];
    let before = NOTION.as_ref().is_some_and(|found| found.is_match(notion));
    let inside = !value.contains(' ') || value.starts_with(char::is_lowercase);
    let rest = text[range.end..]
        .trim_start_matches("'s")
        .trim_start_matches("’s");
    let after = rest.strip_prefix(' ').is_some_and(|rest| {
        let word = rest.split(|c: char| !c.is_alphabetic()).next();
        word.is_some_and(|word| AFTER.contains(&word))
    });
    // "le test de Marie", "Paul's method": a first name is somebody there.
    let lower = notion.to_lowercase();
    let learned = [
        "loi",
        "princip",
        "théorème",
        "theorem",
        "paradox",
        "syndrome",
        "arrêt",
        "law",
    ]
    .iter()
    .any(|word| lower.contains(word));
    inside && (before || after) && (learned || !is_given(name))
}

/// "firmó", "néant": one lowercase word that is nobody's name.
fn is_unknown_word(value: &str) -> bool {
    value.chars().count() >= 4
        && value.chars().all(char::is_lowercase)
        && value
            .chars()
            .any(|c| !c.is_ascii() || is_in_dictionary(value))
        && !is_given(value)
        && !is_family(value)
}

/// "bitte klingeln", next to an address: lowercase words, no number, no word
/// of streets, and no "in" before.
fn is_instruction(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let numbers = value
        .chars()
        .all(|c| c.is_ascii_digit() || c == ';' || c == ' ')
        && value.contains(';');
    let words = || value.split(|c: char| !c.is_alphabetic());
    // The cell of a table of numbers.
    let digit = |c: char| c.is_ascii_digit();
    let left = text[..range.start].strip_suffix(';');
    let right = text[range.end..].strip_prefix(';');
    let cell = value.chars().all(digit)
        && (left.is_some_and(|left| left.ends_with(digit))
            || right.is_some_and(|right| right.starts_with(digit)));
    numbers
        || cell
        || value.chars().any(char::is_alphabetic)
            && !value.contains(|c: char| c.is_uppercase() || c.is_ascii_digit())
            && !words().any(|word| ADDRESS_WORDS.contains(&word))
            && !follows_preposition(&text[..range.start])
            && text[..range.start].trim_end().ends_with(',')
}

/// Places that every town has.
fn is_anywhere(value: &str) -> bool {
    #[rustfmt::skip]
    const ANYWHERE: &[&str] = &[
        "car park", "parking", "nord", "sud", "est", "ouest", "nord-est", "nord-ouest", "sud-est", "sud-ouest", "north", "south", "east", "west", "city hall", "town hall", "village hall", "train station", "bus station", "bus stop", "main entrance", "reception", "city centre", "city center", "town centre", "high street", "swimming pool", "leisure centre", "hôtel de ville", "salle des fêtes", "centre-ville", "centre ville",
        "elizabeth line", "victoria line", "jubilee line", "canary wharf", "louvre", "le louvre", "the louvre", "musée du louvre", "eiffel tower", "tour eiffel", "colosseum", "colisée", "big ben", "buckingham palace", "times square", "central park", "versailles", "mont blanc", "everest", "mount everest", "sahara", "amazonie", "mont saint-michel", "stonehenge", "disneyland", "taj mahal", "machu picchu", "sagrada familia", "himalaya", "alpes", "pyrénées", "alps",
    ];
    ANYWHERE.contains(&value.to_lowercase().as_str())
}

/// Writers, painters, composers, scientists and rulers of the past, as lessons
/// and quizzes speak of them. Full names and surnames that stand alone.
#[rustfmt::skip]
const FAMOUS: &[&str] = &[
    "victor hugo", "hugo", "baudelaire", "charles baudelaire", "verlaine", "paul verlaine", "rimbaud", "arthur rimbaud", "molière", "racine", "jean racine", "corneille", "pierre corneille", "voltaire", "rousseau", "jean-jacques rousseau", "diderot", "denis diderot", "montaigne", "montesquieu", "balzac", "honoré de balzac", "flaubert", "gustave flaubert", "zola", "émile zola", "maupassant", "guy de maupassant", "proust", "marcel proust", "camus", "albert camus", "sartre", "jean-paul sartre", "simone de beauvoir", "simone veil", "apollinaire", "guillaume apollinaire", "prévert", "jacques prévert", "la fontaine", "jean de la fontaine", "stendhal", "jules verne", "saint-exupéry", "antoine de saint-exupéry", "george sand", "colette", "marguerite duras", "marguerite yourcenar", "boris vian", "alexandre dumas", "lamartine", "mallarmé", "éluard", "paul éluard", "aragon", "louis aragon",
    "shakespeare", "william shakespeare", "george eliot", "marin marais", "maya angelou", "toni morrison", "f scott fitzgerald", "louisa may alcott", "henry david thoreau", "ralph waldo emerson", "dr. seuss", "dr seuss", "roald dahl", "dickens", "charles dickens", "jane austen", "austen", "oscar wilde", "george orwell", "orwell", "virginia woolf", "james joyce", "mark twain", "hemingway", "ernest hemingway", "emily brontë", "charlotte brontë", "mary shelley", "agatha christie", "tolkien", "edgar allan poe", "emily dickinson", "walt whitman", "herman melville", "robert frost", "harper lee", "f. scott fitzgerald", "john steinbeck", "lewis carroll", "t.s. eliot", "wordsworth", "keats", "byron", "chaucer", "kafka", "franz kafka", "goethe", "schiller", "cervantes", "miguel de cervantes", "dante", "homer", "homère", "tolstoy", "tolstoï", "dostoevsky", "dostoïevski", "chekhov", "tchekhov",
    "marie curie", "pierre curie", "einstein", "albert einstein", "newton", "isaac newton", "galilée", "galileo", "galileo galilei", "darwin", "charles darwin", "louis pasteur", "pasteur", "ada lovelace", "alan turing", "turing", "nikola tesla", "thomas edison", "stephen hawking", "copernicus", "copernic", "kepler", "johannes kepler", "archimède", "archimedes", "pythagore", "pythagoras", "euclide", "euclid", "descartes", "rené descartes", "blaise pascal", "leibniz", "kant", "immanuel kant", "nietzsche", "hegel", "karl marx", "freud", "sigmund freud", "socrate", "socrates", "platon", "plato", "aristote", "aristotle", "grace hopper", "rosalind franklin", "michael faraday", "max planck", "niels bohr", "richard feynman", "alexander fleming", "ampère", "lavoisier",
    "mozart", "wolfgang amadeus mozart", "beethoven", "ludwig van beethoven", "bach", "johann sebastian bach", "chopin", "frédéric chopin", "debussy", "claude debussy", "ravel", "maurice ravel", "vivaldi", "antonio vivaldi", "wagner", "richard wagner", "verdi", "brahms", "schubert", "tchaikovsky", "tchaïkovski", "haendel", "handel", "berlioz", "bizet", "satie", "erik satie",
    "picasso", "pablo picasso", "monet", "claude monet", "manet", "édouard manet", "van gogh", "vincent van gogh", "rembrandt", "vermeer", "johannes vermeer", "léonard de vinci", "leonardo da vinci", "da vinci", "michel-ange", "michelangelo", "raphaël", "botticelli", "caravaggio", "le caravage", "cézanne", "paul cézanne", "renoir", "auguste renoir", "degas", "edgar degas", "gauguin", "paul gauguin", "matisse", "henri matisse", "dalí", "dali", "salvador dalí", "salvador dali", "frida kahlo", "andy warhol", "warhol", "klimt", "gustav klimt", "rodin", "auguste rodin", "camille claudel", "delacroix", "goya", "magritte", "rené magritte", "kandinsky", "mondrian", "le corbusier", "gaudí", "hokusai",
    "napoléon", "napoleon", "napoléon bonaparte", "napoleon bonaparte", "louis xiv", "louis xvi", "marie-antoinette", "marie antoinette", "jeanne d'arc", "joan of arc", "charlemagne", "clovis", "henri iv", "françois ier", "robespierre", "danton", "charles de gaulle", "de gaulle", "jean moulin", "jules césar", "jules cesar", "julius caesar", "caesar", "cléopâtre", "cleopatra", "alexander the great", "alexandre le grand", "christopher columbus", "christophe colomb", "magellan", "marco polo", "george washington", "abraham lincoln", "thomas jefferson", "benjamin franklin", "theodore roosevelt", "franklin d. roosevelt", "winston churchill", "churchill", "queen victoria", "henry viii", "elizabeth i", "martin luther king", "martin luther king jr.", "rosa parks", "gandhi", "mahatma gandhi", "nelson mandela", "mandela", "hitler", "adolf hitler", "staline", "stalin", "lenin", "lénine", "mussolini", "olympe de gouges", "pétain", "philippe pétain", "nivelle", "foch", "joffre", "clemenceau", "georges clemenceau", "jaurès", "jean jaurès", "verdun", "waterloo", "austerlitz", "bismarck", "garibaldi", "wellington", "nelson", "patton", "eisenhower", "rommel", "victor schœlcher", "jules ferry", "neil armstrong", "youri gagarine", "yuri gagarin", "amelia earhart", "anne frank",
    "harriet tubman", "frederick douglass", "sojourner truth", "susan b. anthony", "malcolm x", "john f. kennedy", "john adams", "alexander hamilton", "andrew jackson", "ulysses s. grant", "robert e. lee", "booker t. washington", "eleanor roosevelt", "richard nixon", "ronald reagan", "jimmy carter", "lyndon b. johnson",
    "rené lévesque", "jean lesage", "maurice duplessis", "robert bourassa", "pierre elliott trudeau", "lester b. pearson", "john a. macdonald", "louis riel", "samuel de champlain", "jacques cartier", "félix leclerc", "émile nelligan", "gabrielle roy", "margaret atwood",
    "françois mitterrand", "georges pompidou", "valéry giscard d'estaing", "jacques chirac", "léon blum", "pierre mendès france", "robert schuman", "jean monnet", "robert badinter", "simone weil", "aimé césaire", "léopold sédar senghor", "frantz fanon", "habib bourguiba", "thomas sankara", "patrice lumumba", "toussaint louverture", "margaret thatcher", "clement attlee", "florence nightingale", "emmeline pankhurst", "oliver cromwell", "konrad adenauer", "willy brandt",
    "agota kristof", "georges simenon", "jacques brel", "amin maalouf", "annie ernaux", "patrick modiano", "milan kundera", "umberto eco", "italo calvino", "primo levi", "elena ferrante", "gabriel garcía márquez", "jorge luis borges", "pablo neruda", "federico garcía lorca", "fernando pessoa", "stefan zweig", "thomas mann", "hermann hesse", "haruki murakami", "j.k. rowling", "stephen king", "ursula k. le guin", "isaac asimov", "ray bradbury", "sylvia plath", "jack kerouac", "j.d. salinger", "aldous huxley", "chinua achebe", "léonora miano", "frédéric dard",
    "charlie chaplin", "alfred hitchcock", "hitchcock", "stanley kubrick", "marilyn monroe", "édith piaf", "elvis presley", "john lennon", "bob marley", "david bowie",
];

/// "the film Amélie", "plays Chopin".
fn is_title_of_work(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].trim_end_matches([' ', '"', '«', '“', '\'', '\u{a0}', '*']);
    let mut words = before
        .rsplit(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase);
    let word = words.next().unwrap_or_default();
    let work = [
        "film", "movie", "novel", "roman", "album", "musical", "opera", "opéra", "sitcom", "série",
        "biopic",
    ];
    let performs = ["plays", "playing", "joue", "jouer", "du", "de", "by"];
    !crate::generic::is_private(text, range)
        && (work.contains(&word.as_str())
            || is_author_of_work(before)
            || is_famous(&text[range.clone()])
                && performs.contains(&word.as_str())
                && (word.starts_with("pla")
                    || word.starts_with("jou")
                    || words.next().is_some_and(|word| {
                        [
                            "joue", "jouer", "écouter", "écoute", "music", "musique", "nocturne",
                            "sonate",
                        ]
                        .contains(&word.as_str())
                    })))
}

/// "Tate" and "Lello", inside the name of a museum and of a bookshop that
/// everybody knows, unless the whole could be somebody.
fn is_in_public_name(text: &str, range: &Range<usize>) -> bool {
    let capital = |word: &str| word.starts_with(char::is_uppercase) && word.len() > 1;
    let before = text[..range.start].strip_suffix(' ').map(|before| {
        let word = before.rsplit([' ', '\n', '(']).next().unwrap_or_default();
        (before.len() - word.len(), word)
    });
    let after = text[range.end..].strip_prefix(' ').map(|after| {
        let word = after
            .split(|c: char| !(c.is_alphanumeric() || c == '-'))
            .next()
            .unwrap_or_default();
        (range.end + 1 + word.len(), word)
    });
    let start = before
        .filter(|(_, word)| capital(word))
        .map_or(range.start, |(at, _)| at);
    let end = after
        .filter(|(_, word)| capital(word))
        .map_or(range.end, |(at, _)| at);
    [
        range.start..range.end,
        start..range.end,
        range.start..end,
        start..end,
    ]
    .into_iter()
    .any(|whole| {
        let name = &text[whole.clone()];
        name.contains(' ')
            && !is_full_name(name)
            && crate::lexicon::is_public_name(&name.to_lowercase().replace('’', "'"))
            && !crate::generic::is_private(text, &whole)
    })
}

/// "the novel Les Noyers by", "le film Une Nuit de": a work with its title, then
/// who made it.
fn is_author_of_work(before: &str) -> bool {
    static WORK: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r#"(?:^|[^\p{L}])(?i:film|movie|novel|roman|album|song|chanson|livre|book|pièce|play|poem|poème|tableau|painting) (?:[«"“] ?[^»"”\n]{2,60}[»"”]|\p{Lu}[\p{L}'’-]*(?: [\p{L}\d'’-]+){0,5}),? (?:de|d'|d’|by|par|von|di)$"#).ok()
    });
    let line = before.rsplit('\n').next().unwrap_or_default();
    let line = &line[line.ceil_char_boundary(line.len().saturating_sub(120))..];
    WORK.as_ref().is_some_and(|work| work.is_match(line))
}

/// Nobody of today is called Jane Austen, nor Napoleon.
fn is_unmistakable(text: &str, range: &Range<usize>) -> bool {
    let lower = text[range.clone()].to_lowercase();
    // Names that people of today have too.
    let shared = [
        "robert frost",
        "harper lee",
        "james joyce",
        "mary shelley",
        "jean moulin",
    ];
    let before = text[..range.start]
        .trim_end()
        .rsplit(|c: char| c.is_whitespace())
        .next()
        .unwrap_or_default()
        .to_lowercase();
    // "a parcel for Victor Hugo, building C" is for a neighbour.
    let received = [
        "pour", "for", "to", "cc", "from", "with", "avec", "chez", "m.", "mr", "mr.", "mrs",
        "mrs.", "mme", "dr", "dr.", "client", "customer", "patient", ":", "de",
    ]
    .contains(&before.trim_start_matches('('))
        || before.ends_with(':')
        || text[range.end..].starts_with([',', '@', '<'])
        || range.start == 0 && text[range.end..].starts_with('\n');
    !received
        && (lower.contains(' ') && !shared.contains(&lower.as_str())
            || [
                "napoleon",
                "napoléon",
                "shakespeare",
                "mozart",
                "beethoven",
                "einstein",
                "picasso",
                "tchaikovsky",
                "dostoevsky",
                "nietzsche",
                "michelangelo",
                "molière",
                "baudelaire",
            ]
            .contains(&lower.as_str()))
}

fn is_famous(value: &str) -> bool {
    FAMOUS.contains(&value.to_lowercase().replace('’', "'").as_str())
}

/// Whether the text is a lesson, a quiz, a review or a guide: people who carry
/// these names today are customers and colleagues, not subjects.
fn is_about_culture(text: &str) -> bool {
    #[rustfmt::skip]
    const CULTURE: &[&str] = &[
        "president", "président", "présidente", "prime", "minister", "ministre", "election", "elections", "élection", "élections", "parliament", "parlement", "brexit", "politician", "politicians", "politique", "politics", "senator", "sénateur", "referendum", "référendum", "oscar", "oscars", "footballer", "footballeur", "singer", "chanteur", "chanteuse", "album", "albums", "lyrics", "biopic",
        "film", "films", "movie", "movies", "actor", "actress", "acteur", "actrice", "character", "characters", "personnage", "personnages", "sequel", "trilogy", "trilogie",
        "poem", "poems", "poet", "poets", "poème", "poèmes", "poète", "poètes", "poésie", "poetry", "novel", "novels", "roman", "romans", "romancier", "writer", "writers", "author", "authors", "auteur", "auteurs", "écrivain", "écrivains", "écrivaine", "literature", "littérature", "littéraire", "playwright", "dramaturge", "tragédie", "tragedy", "comédie", "fable", "fables", "sonnet", "sonnets", "citation", "citations", "stanza",
        "painter", "painters", "painting", "paintings", "peintre", "peintres", "peinture", "peintures", "tableau", "tableaux", "sculptor", "sculpteur", "museum", "musée", "exhibition", "exposition", "artist", "artiste", "artistes", "composer", "composers", "compositeur", "compositeurs", "symphony", "symphonie", "sonata", "sonate", "concerto", "opera", "opéra", "nocturne", "requiem",
        "scientist", "scientists", "scientifique", "scientifiques", "physicist", "physicien", "physicienne", "chemist", "chimiste", "mathematician", "mathématicien", "philosopher", "philosophers", "philosophe", "philosophes", "philosophie", "philosophy", "discovery", "découverte", "découvertes", "discovered", "invented", "inventor", "inventeur", "theory", "théorie", "theorem", "théorème", "nobel",
        "matchs", "league", "ligue", "championnat", "championship", "coupe", "joueur", "joueuse", "entraîneur", "olympics", "olympiques", "tournoi", "tournament",
        "battle", "bataille", "war", "guerre", "history", "histoire", "historical", "historique", "century", "siècle", "siècles", "king", "queen", "roi", "reine", "emperor", "empereur", "empire", "revolution", "révolution", "biography", "biographie", "quiz", "lesson", "leçon", "élèves", "pupils", "essay", "dissertation", "exposé", "baccalauréat", "gcse", "brevet", "homework", "devoir",
    ];
    words_of(text)
        .iter()
        .any(|word| CULTURE.contains(&word.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(text: &str, value: &str, entity: &'static str) -> Option<String> {
        let start = text.find(value).unwrap_or_default();
        let mut findings = vec![Finding {
            range: start..start + value.len(),
            entity,
            score: 0.8,
        }];
        drop(text, &mut findings);
        findings.first().map(|f| text[f.range.clone()].to_owned())
    }

    #[test]
    fn samples_bodies_and_lessons_stay_in_clear() {
        for (text, value, entity) in [
            (
                "\"password\":{\"type\":\"string\"}",
                ":{\"type\":\"string\"}",
                "PASSWORD",
            ),
            ("50667 Köln, bitte klingeln", "bitte klingeln", "LOCATION"),
            ("{\"name\": \"John Doe\"}", "John Doe", "PERSON"),
            ("send to test@test.test", "test@test.test", "EMAIL_ADDRESS"),
            ("refusé par l'ADRI hier", "l'ADRI", "PERSON"),
            ("Does our DPA cover that?", "DPA", "ORGANIZATION"),
            ("sujet poste de DAF, merci", "poste de DAF", "ORGANIZATION"),
            ("Explique la loi de Moore", "Moore", "PERSON"),
            ("Un poème de Baudelaire", "Baudelaire", "PERSON"),
            (
                "A : souffle fonctionnel discret",
                "souffle fonctionnel discret",
                "PERSON",
            ),
            ("LockedTime: 20251118093012Z", "20251118093012Z", "PASSWORD"),
            ("C2 1 250,00", "1 250,00", "BANK_ACCOUNT"),
        ] {
            assert_eq!(kept(text, value, entity), None, "{text}");
        }
    }

    #[test]
    fn people_companies_and_secrets_stay_masked() {
        for (text, value, entity) in [
            (
                "colis pour Victor Hugo, bâtiment C",
                "Victor Hugo",
                "PERSON",
            ),
            ("Notre client KPMG attend", "KPMG", "ORGANIZATION"),
            ("societe;ville\nKPMG;Lyon", "KPMG", "ORGANIZATION"),
            ("les résultats du test de Karim", "Karim", "PERSON"),
            ("rappeler rose martel", "rose martel", "PERSON"),
            ("write to john@mail.com", "john@mail.com", "EMAIL_ADDRESS"),
        ] {
            assert_eq!(kept(text, value, entity).as_deref(), Some(value), "{text}");
        }
    }

    #[test]
    fn a_secret_stops_at_the_next_parameter() {
        let text = "mysql://h/shop?user=app&password=abc&useSSL=true";
        assert_eq!(
            kept(text, "abc&useSSL=true", "PASSWORD").as_deref(),
            Some("abc")
        );
        let text = "PASSWORD=abc&useSSL=true";
        assert_eq!(
            kept(text, "abc&useSSL=true", "PASSWORD").as_deref(),
            Some("abc&useSSL=true")
        );
    }
}
