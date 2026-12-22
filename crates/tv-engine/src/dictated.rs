//! Values spelled aloud: plates, passwords, mailboxes and names letter by
//! letter. Numbers alone are read by `spoken.rs`.

use std::ops::Range;

use std::sync::LazyLock;

use crate::pattern::Regex;

use crate::generic::is_country;
use crate::lexicon::{is_family, is_given, is_large_town};
use crate::words::is_in_dictionary;

/// Words that stand for a digit, a number or a letter.
#[rustfmt::skip]
const SPELLED: &[&str] = &[
    "zero", "oh", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "thirty", "forty", "fifty", "sixty", "seventy",
    "eighty", "ninety", "hundred", "double", "triple", "zéro", "un", "deux", "trois", "quatre", "cinq", "sept", "huit", "neuf", "dix", "onze", "douze", "treize", "quatorze", "quinze", "seize", "vingt", "trente", "quarante", "cinquante", "soixante", "septante",
    "huitante", "nonante", "cent", "cents", "alpha", "alfa", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet", "juliett", "kilo", "lima", "mike", "november", "oscar", "papa", "quebec", "romeo", "sierra", "tango", "uniform",
    "victor", "whiskey", "whisky", "xray", "x-ray", "yankee", "zulu", "cero", "uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve", "null", "eins", "zwei", "drei", "vier", "fünf", "sechs", "sieben", "acht", "neun",
];

/// Words that stand for a sign, or tell how a letter is written.
#[rustfmt::skip]
const SIGNS: &[&str] = &[
    "capital", "uppercase", "lowercase", "majuscule", "minuscule", "dash", "hyphen", "tiret", "underscore", "dot", "point", "slash", "hash", "hashtag", "dièse", "diese", "star", "asterisk", "étoile", "etoile", "exclamation", "question", "mark", "dollar",
    "sign", "percent", "pourcent", "ampersand", "esperluette", "plus", "arobase", "at", "underscore", "bas", "space", "espace", "caps",
];

struct Patterns {
    announced: Regex,
    mailbox: Regex,
    letters: Regex,
    number: Regex,
    birth: Regex,
    called: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let word = r"[\p{L}\p{N}]+";
    let sign = r"(?:point|dot|punto|punkt|tiret(?: du (?:bas|six|huit))?|dash|hyphen|underscore|moins|minus|bindestrich|guion(?: bajo)?|plus)";
    let digits = SPELLED.join("|");
    Some(Patterns {
        announced: Regex::new(
            r"(?i)(?-u:\b)(?:(plates?|plaques?|immat(?:riculation)?|registration|reg|rego|licen[cs]e plate|numberplate|matrícula|kennzeichen)|(passwords?|passcode|mot de passe|mdp|passphrase|contraseña|passwort|safe|alarm|alarme|coffre|cadenas|padlock|combination|combinaison))(?-u:\b)[^.,;:\n]{0,50}?(?-u:\b)(?:is|c'est|est|it's|was|says|ist|es|reads|dit)(?-u:\b)[ :,]+",
        )
        .ok()?,
        mailbox: Regex::new(&format!(
            r"(?i)(?-u:\b){word}(?: {sign} {word})*(?: (?:{digits}))* (?:arobase|arrobase|arobaze|arobas|chez|at|klammeraffe|arroba) {word}(?: {word})?(?: (?:{sign} {word})){{1,3}}(?-u:\b)"
        ))
        .ok()?,
        letters: Regex::new(r"(?i)(?:^|[^\p{L}\p{N}'’.])(\p{L}(?:[ -]\p{L}){3,20})(?:$|[^\p{L}\p{N}'’])").ok()?,
        number: Regex::new(&format!(
            r"(?i)(?-u:\b)(?:{digits})(?:(?: (?:dash|tiret|hyphen|slash|barre|and|et))? (?:{digits})){{6,30}}(?-u:\b)"
        ))
        .ok()?,
        birth: Regex::new(&format!(
            r"(?i)(?-u:\b)(?:born|birth|birthday|dob)(?-u:\b)[^.,;\n]{{0,25}}?(?-u:\b)(?P<v>(?:january|february|march|april|may|june|july|august|september|october|november|december) (?:the )?(?:\p{{L}}+(?:st|nd|rd|th)|{digits})(?: \p{{L}}+(?:st|nd|rd|th))?(?:,? (?:{digits}|thousand|and)){{1,5}})(?-u:\b)"
        ))
        .ok()?,
        called: Regex::new(
            r"(?i)(?-u:\b)(?:s'appelle|je m'appelle|m'appelle|se nomme|nommée?|my name is|his name is|her name is|name's|is called|named|me llamo|se llama|heißt|prénommée?)(?-u:\b) (?:(?:mr|mrs|ms|mme|madame|monsieur|m\.) )?(\p{Ll}{3,20})(?-u:\b)",
        )
        .ok()?,
    })
});

/// Calls `found` with each value and its category.
pub(crate) fn find(text: &str, mut found: impl FnMut(Range<usize>, &'static str)) {
    let Some(patterns) = PATTERNS.as_ref() else {
        return;
    };
    for m in patterns.announced.captures_iter(text) {
        let Some(whole) = m.get(0) else { continue };
        let plate = m.get(1).is_some();
        if let Some(range) = spelled(text, whole.end(), plate) {
            found(range, if plate { "LICENSE_PLATE" } else { "PASSWORD" });
        }
    }
    for m in patterns.mailbox.find_iter(text) {
        // "look at the point": the domain is never one of these words.
        let host = m
            .as_str()
            .split(' ')
            .skip_while(|word| !is_at(word))
            .nth(1)
            .unwrap_or_default()
            .to_lowercase();
        let sure = m.as_str().split(' ').any(|word| {
            is_at(word) && !word.eq_ignore_ascii_case("at") && !word.eq_ignore_ascii_case("chez")
        });
        let ending = m
            .as_str()
            .rsplit(' ')
            .next()
            .unwrap_or_default()
            .to_lowercase();
        let domain = matches!(
            ending.as_str(),
            "fr" | "com"
                | "org"
                | "net"
                | "uk"
                | "be"
                | "ch"
                | "ca"
                | "de"
                | "es"
                | "it"
                | "eu"
                | "io"
                | "example"
                | "edu"
                | "gov"
                | "au"
                | "ie"
                | "nz"
                | "lu"
                | "nl"
                | "pt"
                | "test"
        );
        let article = matches!(
            host.as_str(),
            "the" | "a" | "this" | "that" | "le" | "la" | "les" | "un" | "une"
        );
        if sure || domain && !article {
            found(m.range(), "EMAIL_ADDRESS");
        }
    }
    for m in patterns.letters.captures_iter(text) {
        let Some(m) = m.get(1) else { continue };
        let word: String = m
            .as_str()
            .chars()
            .filter(|c| c.is_alphabetic())
            .flat_map(char::to_lowercase)
            .collect();
        let mut sorted: Vec<char> = word.chars().collect();
        sorted.dedup();
        if word.starts_with("abc") || sorted.len() < 3 {
            continue;
        }
        found(m.range(), "PERSON");
        // "nkulu n k u l u"
        let before = text[..m.start()].trim_end_matches([' ', ',', ':']);
        for last in before.split(' ').rev().take(3) {
            let plain = last.trim_matches(|c: char| !c.is_alphabetic());
            if plain.to_lowercase() == word {
                let start = plain.as_ptr() as usize - text.as_ptr() as usize;
                found(start..start + plain.len(), "PERSON");
            }
        }
    }
    for m in patterns.number.find_iter(text) {
        let dashes = m
            .as_str()
            .split(' ')
            .filter(|w| matches!(*w, "dash" | "tiret" | "hyphen" | "slash" | "barre"));
        if dashes.count() >= 1 {
            found(m.range(), "CUSTOMER_REF");
        }
    }
    for m in patterns.birth.captures_iter(text) {
        if let Some(date) = m.name("v") {
            found(date.range(), "DATE_OF_BIRTH");
        }
    }
    for m in patterns.called.captures_iter(text) {
        let Some(name) = m.get(1) else { continue };
        let value = name.as_str();
        if crate::generic::is_thing_named(&text[..m.get(0).map_or(0, |m| m.start())], value) {
            continue;
        }
        let known = is_given(value) || is_family(value);
        let place = is_country(value) || is_large_town(value) && !known;
        let code = text[name.end()..].starts_with(['_', '(', '.', '/', '-'])
            && !text[name.end()..].starts_with(". ");
        if !is_in_dictionary(value) && !place && !code && !crate::names::TECHNOLOGY.contains(&value)
        {
            found(name.range(), "PERSON");
        }
    }
}

fn is_at(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "arobase" | "arrobase" | "arobaze" | "arobas" | "chez" | "at" | "klammeraffe" | "arroba"
    )
}

/// The pieces said in a row from `from`: letters, numbers, signs, and for a
/// password the words between them.
fn spelled(text: &str, from: usize, plate: bool) -> Option<Range<usize>> {
    let line = text[from..].split('\n').next().unwrap_or_default();
    let mut end = 0;
    let (mut letters, mut numbers, mut signs, mut plain) = (0, 0, 0, 0);
    let mut pending = 0;
    for word in line.split_inclusive(' ') {
        let start = word.as_ptr() as usize - line.as_ptr() as usize;
        let core = word.trim_matches(|c: char| !c.is_alphanumeric());
        let lower = core.to_lowercase();
        if core.is_empty() {
            break;
        }
        if core.chars().count() == 1 && core.chars().all(char::is_alphabetic) {
            letters += 1;
        } else if SPELLED.contains(&lower.as_str()) || core.bytes().all(|b| b.is_ascii_digit()) {
            numbers += 1;
        } else if !plate && SIGNS.contains(&lower.as_str()) {
            signs += 1;
        } else if !plate
            && pending < 2
            && !matches!(
                lower.as_str(),
                "and"
                    | "et"
                    | "but"
                    | "mais"
                    | "so"
                    | "donc"
                    | "please"
                    | "merci"
                    | "for"
                    | "pour"
                    | "dont"
                    | "don't"
                    | "then"
                    | "puis"
                    | "he"
                    | "she"
                    | "il"
                    | "elle"
                    | "i"
                    | "je"
                    | "with"
                    | "avec"
            )
        {
            // A word of the password, if something spelled follows it.
            plain += 1;
            pending += 1;
            continue;
        } else {
            break;
        }
        pending = 0;
        end = start
            + core.len()
            + (word.len()
                - word
                    .trim_start_matches(|c: char| !c.is_alphanumeric())
                    .len());
        if word.trim_end().ends_with(['.', ',', ';', '!', '?']) {
            break;
        }
    }
    // "tournesol trente deux", when nothing follows that the number counts.
    let rest = text[from + end..].trim_start_matches(' ');
    let phrase = !plate
        && (plain <= 3 && numbers >= 3 || (1..=3).contains(&plain) && numbers >= 1)
        && pending == 0
        && (rest.is_empty() || rest.starts_with(['\n', '.', ',', ';', '!']));
    let enough = match plate {
        true => letters + numbers >= 4 && numbers >= 1,
        false => letters + numbers + signs >= 3 && (signs > 0 || letters >= 2) || phrase,
    };
    (enough && end > 0).then(|| from..from + end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        let mut values = Vec::new();
        find(text, |range, _| values.push(&text[range]));
        values
    }

    #[test]
    fn what_is_spelled_is_one_value() {
        for (text, values) in [
            ("y dit que la plaque c'est f quarante deux k b r pis que", &["f quarante deux k b r"][..]),
            ("the plate is seven kilo lima mike two four nine it was", &["seven kilo lima mike two four nine"]),
            (
                "password for the laptop is capital g grace four two seven exclamation point and brother",
                &["capital g grace four two seven exclamation point"],
            ),
            ("mon mail c'est jean tiret marc point dubreuil arobase postelibre point example tout", &["jean tiret marc point dubreuil arobase postelibre point example"]),
            ("email is dana underscore ortiz eighty two at mailbox dot example thanks", &["dana underscore ortiz eighty two at mailbox dot example"]),
            ("il s'appelle nkulu n k u l u il attend", &["n k u l u", "nkulu", "nkulu"]),
            ("social is four one two dash five five dash zero one nine three", &["four one two dash five five dash zero one nine three"]),
            ("date of birth may third nineteen eighty four", &["may third nineteen eighty four"]),
        ] {
            assert_eq!(found(text), values, "{text}");
        }
    }

    #[test]
    fn speech_is_left_alone() {
        for text in [
            "the password is wrong and i dont know why",
            "mon mot de passe c'est le même que hier",
            "le mot de passe est valable trente jours",
            "the plate is broken in two",
            "look at the decimal point again, at some point",
            "on se retrouve chez le coiffeur au point de rendez-vous",
            "vitamins a b c d and e",
            "a function named frobnicate and a named tuplet",
            "elle s'appelle comment, la fonction s'appelle parse_row",
            "one two three four five six seven eight",
        ] {
            assert_eq!(found(text), [""; 0], "{text}");
        }
    }
}
