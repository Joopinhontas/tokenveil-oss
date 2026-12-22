//! Numbers written in words, as dictation and voice assistants give them:
//! telephones, codes, dates of birth and house numbers.
//!
//! A count is one number ("three hundred and twelve"). An identifier is read
//! piece by piece, so it is a run of several numbers. French, English, Spanish
//! and German.

use std::ops::Range;

use crate::rule::contains_word;

/// How a word takes part in a number.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// 0 to 9.
    Digit(u32),
    /// 10 to 19, and other numbers that nothing of the tens can follow.
    Teen(u32),
    /// A number in digits, with how many.
    Written(u32, usize),
    Ten(u32),
    Hundred,
    Thousand,
    /// "double seven", "triple oh".
    Repeat(u32),
    /// A letter spelled alone.
    Letter,
    /// "and", "et", "y", "und".
    And,
}

#[rustfmt::skip]
const WORDS: &[(&str, Part)] = &[
    // English
    ("zero", Part::Digit(0)), ("oh", Part::Digit(0)), ("nought", Part::Digit(0)), ("one", Part::Digit(1)), ("two", Part::Digit(2)),
    ("three", Part::Digit(3)), ("four", Part::Digit(4)), ("five", Part::Digit(5)), ("six", Part::Digit(6)), ("seven", Part::Digit(7)),
    ("eight", Part::Digit(8)), ("nine", Part::Digit(9)), ("ten", Part::Teen(10)), ("eleven", Part::Teen(11)), ("twelve", Part::Teen(12)),
    ("thirteen", Part::Teen(13)), ("fourteen", Part::Teen(14)), ("fifteen", Part::Teen(15)), ("sixteen", Part::Teen(16)),
    ("seventeen", Part::Teen(17)), ("eighteen", Part::Teen(18)), ("nineteen", Part::Teen(19)), ("twenty", Part::Ten(20)),
    ("thirty", Part::Ten(30)), ("forty", Part::Ten(40)), ("fourty", Part::Ten(40)), ("fifty", Part::Ten(50)), ("sixty", Part::Ten(60)),
    ("seventy", Part::Ten(70)), ("eighty", Part::Ten(80)), ("ninety", Part::Ten(90)), ("hundred", Part::Hundred), ("thousand", Part::Thousand),
    ("double", Part::Repeat(2)), ("triple", Part::Repeat(3)), ("treble", Part::Repeat(3)), ("and", Part::And),
    // French
    ("zéro", Part::Digit(0)), ("un", Part::Digit(1)), ("une", Part::Digit(1)), ("deux", Part::Digit(2)), ("trois", Part::Digit(3)),
    ("quatre", Part::Digit(4)), ("cinq", Part::Digit(5)), ("sept", Part::Digit(7)), ("huit", Part::Digit(8)), ("neuf", Part::Digit(9)),
    ("dix", Part::Teen(10)), ("onze", Part::Teen(11)), ("douze", Part::Teen(12)), ("treize", Part::Teen(13)), ("quatorze", Part::Teen(14)),
    ("quinze", Part::Teen(15)), ("seize", Part::Teen(16)), ("vingt", Part::Ten(20)), ("vingts", Part::Ten(20)), ("trente", Part::Ten(30)),
    ("quarante", Part::Ten(40)), ("cinquante", Part::Ten(50)), ("soixante", Part::Ten(60)), ("septante", Part::Ten(70)),
    ("huitante", Part::Ten(80)), ("octante", Part::Ten(80)), ("nonante", Part::Ten(90)), ("cent", Part::Hundred), ("cents", Part::Hundred),
    ("mille", Part::Thousand), ("mil", Part::Thousand), ("et", Part::And),
    // Spanish
    ("cero", Part::Digit(0)), ("uno", Part::Digit(1)), ("dos", Part::Digit(2)), ("tres", Part::Digit(3)), ("cuatro", Part::Digit(4)),
    ("cinco", Part::Digit(5)), ("seis", Part::Digit(6)), ("siete", Part::Digit(7)), ("ocho", Part::Digit(8)), ("nueve", Part::Digit(9)),
    ("diez", Part::Teen(10)), ("once", Part::Teen(11)), ("doce", Part::Teen(12)), ("quince", Part::Teen(15)), ("veinte", Part::Ten(20)),
    ("treinta", Part::Ten(30)), ("cuarenta", Part::Ten(40)), ("cincuenta", Part::Ten(50)), ("sesenta", Part::Ten(60)), ("setenta", Part::Ten(70)),
    ("ochenta", Part::Ten(80)), ("noventa", Part::Ten(90)), ("cien", Part::Hundred), ("ciento", Part::Hundred), ("y", Part::And),
    // German
    ("null", Part::Digit(0)), ("eins", Part::Digit(1)), ("zwei", Part::Digit(2)), ("zwo", Part::Digit(2)), ("drei", Part::Digit(3)),
    ("vier", Part::Digit(4)), ("fünf", Part::Digit(5)), ("sechs", Part::Digit(6)), ("sieben", Part::Digit(7)), ("acht", Part::Digit(8)),
    ("neun", Part::Digit(9)), ("zehn", Part::Teen(10)), ("elf", Part::Teen(11)), ("zwölf", Part::Teen(12)), ("zwanzig", Part::Ten(20)),
    ("dreißig", Part::Ten(30)), ("vierzig", Part::Ten(40)), ("fünfzig", Part::Ten(50)), ("doppel", Part::Repeat(2)),
];

#[rustfmt::skip]
const ORDINALS: &[&str] = &[
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "eleventh", "twelfth", "thirteenth", "fourteenth",
    "fifteenth", "sixteenth", "seventeenth", "eighteenth", "nineteenth", "twentieth", "thirtieth", "premier", "primero",
];

#[rustfmt::skip]
const MONTHS: &[&str] = &[
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
    "janvier", "février", "fevrier", "mars", "avril", "mai", "juin", "juillet", "août", "aout", "septembre", "octobre", "novembre", "décembre", "decembre",
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre",
    "januar", "februar", "märz", "juni", "juli", "oktober", "dezember",
];

/// Words about birth, searched for before a date.
#[rustfmt::skip]
const BIRTH: &[&str] = &["born", "birth", "birthday", "dob", "né", "née", "naissance", "anniversaire", "nacimiento", "nací", "geboren", "geburtstag"];

/// Words of streets that come first, and those that come last.
#[rustfmt::skip]
const STREETS_FIRST: &[&str] = &[
    "rue", "avenue", "boulevard", "place", "chemin", "impasse", "allée", "allee", "route", "quai", "cours", "square", "passage", "ruelle", "sentier", "esplanade", "calle", "via", "rua",
];
#[rustfmt::skip]
const STREETS_LAST: &[&str] = &[
    "street", "road", "avenue", "close", "lane", "drive", "way", "court", "place", "terrace", "crescent", "gardens", "row", "grove", "boulevard", "mews", "square", "parade", "highway", "circuit",
];
/// Words that end the name of a street in speech.
#[rustfmt::skip]
const AFTER_STREET: &[&str] = &[
    "et", "mais", "au", "à", "a", "il", "elle", "je", "on", "c'est", "pour", "avec", "troisième", "deuxième", "premier", "quatrième", "cinquième", "dernier", "rez", "étage", "son", "sa", "ses", "mon", "ma", "y",
    "bâtiment", "code", "porte", "appartement", "tu", "vous", "nous", "qui", "dans", "en", "sur", "pas", "donc", "euh", "voilà", "merci", "entre", "vers", "près", "un", "une", "deux", "trois",
];
#[rustfmt::skip]
const ARTICLES: &[&str] = &["de", "du", "des", "la", "le", "les", "l", "d"];

/// Digits said in a row that make an identifier.
const DIGITS: usize = 6;
/// The same after a word about the code of a door.
const CODE: usize = 4;
/// The same when some of them are written in digits.
const MIXED: usize = 8;

#[rustfmt::skip]
const CODES: &[&str] = &["code", "codes", "pin", "passcode", "digicode", "combination", "combinaison", "código", "clave", "geheimzahl"];
/// How far on the left a word about birth is searched for, in bytes.
const CONTEXT: usize = 90;

struct Word<'t> {
    text: &'t str,
    lower: String,
    range: Range<usize>,
    part: Option<Part>,
    /// Whether a full stop or another sign separates it from the word before.
    apart: bool,
    /// Whether a comma does.
    comma: bool,
}

/// Calls `found` with each value and its category.
pub(crate) fn find(text: &str, mut found: impl FnMut(Range<usize>, &'static str)) {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let words = words(line, at);
        at += line.len();
        let mut i = 0;
        while i < words.len() {
            if !words[i].starts() {
                i += 1;
                continue;
            }
            let end = run(&words, i);
            // A comma ends a date and the number of a house, not a telephone.
            let piece = (i + 1..end).find(|at| words[*at].comma).unwrap_or(end);
            let written = words[i..piece]
                .iter()
                .all(|word| matches!(word.part, Some(Part::Written(..))));
            if let Some((range, entity)) = named(text, &words, i, end).filter(|_| !written) {
                found(range, entity);
                i = end.max(i + 1);
                continue;
            }
            if let Some((range, entity)) = date(text, &words, i, piece).filter(|_| !written) {
                found(range.clone(), entity);
                i = words.partition_point(|word| word.range.end <= range.end);
                continue;
            }
            if let Some(range) = address(&words, i, piece).filter(|_| !written) {
                found(range, "LOCATION");
            }
            let before = lower_before(text, words[i].range.start);
            let near = &before[before.ceil_char_boundary(before.len().saturating_sub(48))..];
            let code = CODES.iter().any(|word| contains_word(near, word))
                && !["error", "erreur", "exit", "status", "zip", "postal"]
                    .iter()
                    .any(|word| contains_word(&before, word));
            let least = if code { CODE } else { DIGITS };
            if let Some(range) = identifier(&words, i, end, least) {
                let phone = matches!(
                    words[i].part,
                    Some(Part::Digit(0) | Part::Written(0..=9, 2))
                ) || contains_word(&before, "phone");
                found(
                    range,
                    if phone {
                        "PHONE_NUMBER"
                    } else {
                        "CUSTOMER_REF"
                    },
                );
            }
            i = end.max(i + 1);
        }
    }
}

/// "unit four twelve", "le numéro quarante et un mille": one number is enough
/// after the word that says what it counts. "k comme kilo quarante deux n p s"
/// is the plate of a car.
fn named(
    text: &str,
    words: &[Word],
    from: usize,
    end: usize,
) -> Option<(Range<usize>, &'static str)> {
    const DOORS: &[&str] = &[
        "unit",
        "apartment",
        "apt",
        "flat",
        "suite",
        "room",
        "appartement",
        "chambre",
    ];
    const FILES: &[&str] = &[
        "numéro",
        "dossier",
        "file",
        "account",
        "reference",
        "référence",
    ];
    const PLATES: &[&str] = &[
        "plaque",
        "plate",
        "immatriculation",
        "registration",
        "matrícula",
        "kennzeichen",
    ];
    let run = words.get(from..end)?;
    let range = run.first()?.range.start..run.last()?.range.end;
    let numbers = numbers(run);
    let digits: usize = numbers.iter().map(|(_, digits)| digits).sum();
    let spelled = run.iter().filter(|w| w.part == Some(Part::Letter)).count();
    let before = lower_before(text, range.start);
    if spelled >= 3 && digits >= 2 && PLATES.iter().any(|word| contains_word(&before, word)) {
        return Some((range, "LICENSE_PLATE"));
    }
    let label = &words.get(from.checked_sub(1)?)?.lower;
    let near = !words[from].apart;
    if near && digits >= 3 && DOORS.contains(&label.as_str()) {
        return Some((range, "LOCATION"));
    }
    (near && digits >= 4 && numbers.len() >= 2 && FILES.contains(&label.as_str()))
        .then_some((range, "CUSTOMER_REF"))
}

fn lower_before(text: &str, at: usize) -> String {
    let from = text.ceil_char_boundary(at.saturating_sub(CONTEXT));
    text[from..at].to_lowercase()
}

impl Word<'_> {
    fn starts(&self) -> bool {
        !matches!(self.part, None | Some(Part::And)) || ORDINALS.contains(&self.lower.as_str())
    }

    fn is_number(&self) -> bool {
        !matches!(self.part, None | Some(Part::And | Part::Letter))
    }
}

fn words(line: &str, at: usize) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut end_of_last = 0;
    for piece in line.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’') {
        if piece.is_empty() {
            continue;
        }
        let start = piece.as_ptr() as usize - line.as_ptr() as usize;
        let lower = piece.to_lowercase();
        let mut part = WORDS
            .iter()
            .find(|(word, _)| *word == lower)
            .map(|(_, part)| *part);
        if part.is_none() && piece.len() == 1 && piece.bytes().all(|b| b.is_ascii_alphabetic()) {
            part = Some(Part::Letter);
        }
        // "06 douze 45 trente"
        if part.is_none() && piece.len() <= 5 {
            part = piece
                .parse()
                .ok()
                .map(|value| Part::Written(value, piece.len()));
        }
        let gap = &line[end_of_last..start];
        words.push(Word {
            text: piece,
            lower,
            range: at + start..at + start + piece.len(),
            part,
            apart: gap.contains(|c: char| !matches!(c, ' ' | '-' | ',')),
            comma: gap.contains(','),
        });
        end_of_last = start + piece.len();
    }
    // "k comme kilo"
    for at in 2..words.len() {
        let spelling = matches!(
            words[at - 1].lower.as_str(),
            "comme" | "like" | "for" | "wie" | "como"
        );
        if spelling
            && words[at - 2].part == Some(Part::Letter)
            && words[at].lower.starts_with(&words[at - 2].lower)
        {
            words[at - 1].part = Some(Part::And);
            words[at].part = Some(Part::And);
        }
    }
    words
}

/// End of the numbers and letters said in a row from `from`.
fn run(words: &[Word], from: usize) -> usize {
    let mut end = from + 1;
    while words
        .get(end)
        .is_some_and(|word| word.part.is_some() && !word.apart)
    {
        end += 1;
    }
    while end > from + 1 && words[end - 1].part == Some(Part::And) {
        end -= 1;
    }
    end
}

/// The numbers of a run, each with its number of digits: "thirty nine" is one.
fn numbers(words: &[Word]) -> Vec<(u32, usize)> {
    let mut numbers: Vec<(u32, usize)> = Vec::new();
    let mut last: Option<Part> = None;
    let mut repeat = 1;
    for word in words {
        let Some(part) = word.part else { continue };
        match part {
            Part::And => continue,
            Part::Letter => {}
            Part::Written(value, digits) => numbers.push((value, digits)),
            Part::Repeat(times) => {
                repeat = times;
                last = None;
                continue;
            }
            Part::Digit(digit) => match (last, numbers.last_mut()) {
                // "trente neuf", "forty two"
                (Some(Part::Ten(_)), Some(number)) if digit > 0 => {
                    number.0 += digit;
                    last = Some(part);
                    continue;
                }
                _ => {
                    for _ in 0..repeat {
                        numbers.push((digit, 1));
                    }
                }
            },
            Part::Teen(value) => match (last, numbers.last_mut()) {
                // "soixante douze", "quatre vingt dix"
                (Some(Part::Ten(60 | 80)), Some(number))
                    if word.text.len() > 2 && is_french(word) =>
                {
                    number.0 += value;
                    last = if value == 10 {
                        Some(Part::Ten(0))
                    } else {
                        Some(part)
                    };
                    continue;
                }
                // "dix sept"
                _ => numbers.push((value, 2)),
            },
            Part::Ten(value) => match (last, numbers.last_mut()) {
                (Some(Part::Digit(4)), Some(number)) if value == 20 && is_french(word) => {
                    *number = (80, 2);
                    last = Some(Part::Ten(80));
                    continue;
                }
                _ => numbers.push((value, 2)),
            },
            Part::Hundred | Part::Thousand => match numbers.last_mut() {
                Some(number) if last.is_some() => {
                    number.1 = if part == Part::Hundred { 3 } else { 4 }
                }
                _ => numbers.push((0, 3)),
            },
        }
        repeat = 1;
        last = Some(part);
    }
    numbers
}

fn is_french(word: &Word) -> bool {
    matches!(
        word.lower.as_str(),
        "vingt" | "vingts" | "dix" | "onze" | "douze" | "treize" | "quatorze" | "quinze" | "seize"
    )
}

/// A telephone or a code: several numbers said one after the other.
/// `least` is the number of digits from which it is one.
fn identifier(words: &[Word], from: usize, end: usize, least: usize) -> Option<Range<usize>> {
    // Letters at both ends belong to the sentence unless several were spelled:
    // "a one", "plan b".
    let mut start = from;
    let letters = |range: Range<usize>| {
        words[range]
            .iter()
            .filter(|w| w.part == Some(Part::Letter))
            .count()
    };
    if letters(from..end) < 2 {
        while start < end && words[start].part == Some(Part::Letter) {
            start += 1;
        }
    }
    let run = words.get(start..end)?;
    let numbers = numbers(run);
    let digits: usize = numbers.iter().map(|(_, digits)| digits).sum();
    let spelled = letters(start..end);
    // "one two three four" is a count, not a code.
    let counting = numbers.len() >= 3 && numbers.windows(2).all(|pair| pair[1].0 == pair[0].0 + 1);
    // Numbers in digits are the matter of the other rules, unless the same
    // telephone mixes them with words. "two, three chairs" is a list, unless
    // it is as long as a telephone.
    let is_written = |word: &Word| matches!(word.part, Some(Part::Written(..)));
    let written = run.iter().any(is_written);
    let said_one = run.iter().any(|word| word.is_number() && !is_written(word));
    let telephone = digits >= MIXED
        && said_one
        && (run[0].text.starts_with('0') || run[0].part == Some(Part::Digit(0)));
    if (written || run.iter().skip(1).any(|word| word.comma)) && !telephone {
        return None;
    }
    let said = numbers.len() >= 4 && digits + spelled >= least
        // "trente-sept B douze"
        || least == CODE && numbers.len() >= 2 && spelled >= 1 && digits >= CODE
        || numbers.len() == 3 && digits >= DIGITS && numbers[0].0 == 0;
    (said && !counting).then(|| run[0].range.start..run[run.len() - 1].range.end)
}

/// "the third of july nineteen eighty four", after a word about birth.
fn date(
    text: &str,
    words: &[Word],
    from: usize,
    end: usize,
) -> Option<(Range<usize>, &'static str)> {
    let ordinal = words[from..end.max(from + 1)]
        .iter()
        .all(|word| word.is_number() || ORDINALS.contains(&word.lower.as_str()));
    let mut month = end;
    // "twenty third"
    if words
        .get(month)
        .is_some_and(|w| ORDINALS.contains(&w.lower.as_str()))
    {
        month += 1;
    }
    while words
        .get(month)
        .is_some_and(|w| matches!(w.lower.as_str(), "of" | "de" | "day"))
    {
        month += 1;
    }
    let is_month = words
        .get(month)
        .is_some_and(|word| MONTHS.contains(&word.lower.as_str()));
    let mut year = month + 1;
    while words
        .get(year)
        .is_some_and(|w| matches!(w.lower.as_str(), "de" | "of" | "in"))
    {
        year += 1;
    }
    let is_said = |word: &&Word| word.is_number() && !matches!(word.part, Some(Part::Written(..)));
    let last = words.get(year).filter(is_said);
    let before = lower_before(text, words[from].range.start);
    let birth = BIRTH.iter().any(|word| contains_word(&before, word));
    if !(ordinal && is_month && birth && last.is_some()) {
        return None;
    }
    let stop = run(words, year);
    Some((
        words[from].range.start..words[stop - 1].range.end,
        "DATE_OF_BIRTH",
    ))
}

/// "douze rue des tanneurs", "twenty seven birch avenue".
fn address(words: &[Word], from: usize, end: usize) -> Option<Range<usize>> {
    let mut start = from;
    // The house number ends the run: "at four thirty twelve birch avenue" keeps
    // too much rather than too little.
    while start < end && words[start].part == Some(Part::Letter) {
        start += 1;
    }
    if start == end
        || !words[start..end]
            .iter()
            .all(|w| w.is_number() || w.part == Some(Part::And) || w.part == Some(Part::Letter))
    {
        return None;
    }
    let mut next = end;
    if words
        .get(next)
        .is_some_and(|w| matches!(w.lower.as_str(), "bis" | "ter"))
    {
        next += 1;
    }
    // "une place jeudi", "un cours de danse"
    if end == start + 1 && matches!(words[start].lower.as_str(), "un" | "une" | "one") {
        return None;
    }
    let near = |i: usize| words.get(i).filter(|word| !word.apart);
    if near(next).is_some_and(|w| STREETS_FIRST.contains(&w.lower.as_str()))
        && near(next + 1).is_some()
    {
        let mut last = next;
        let mut proper = 0;
        while let Some(word) = near(last + 1) {
            let article = ARTICLES.contains(&word.lower.as_str())
                || word.lower.starts_with("l'")
                || word.lower.starts_with("d'");
            if proper == 3
                || !article && AFTER_STREET.contains(&word.lower.as_str())
                || word.is_number()
            {
                break;
            }
            proper += usize::from(!ARTICLES.contains(&word.lower.as_str()));
            last += 1;
            // "rue des tanneurs troisième": one name after its article.
            if proper >= 1
                && near(last + 1).is_some_and(|w| !ARTICLES.contains(&w.lower.as_str()))
                && !words[last].text.starts_with(char::is_uppercase)
            {
                let follows = near(last + 1).map(|w| w.lower.as_str()).unwrap_or_default();
                if AFTER_STREET.contains(&follows) || crate::words::is_in_dictionary(follows) {
                    break;
                }
            }
        }
        return (proper > 0).then(|| words[start].range.start..words[last].range.end);
    }
    // One to three words, then "street".
    let last = (next + 1..=next + 3)
        .take_while(|i| near(*i).is_some())
        .find(|i| STREETS_LAST.contains(&words[*i].lower.as_str()))?;
    let named = near(next).is_some()
        && words[next..last].iter().all(|w| {
            !matches!(
                w.lower.as_str(),
                "in" | "on"
                    | "at"
                    | "the"
                    | "a"
                    | "by"
                    | "to"
                    | "of"
                    | "from"
                    | "is"
                    | "people"
                    | "cars"
            )
        });
    let start = match start.checked_sub(1).map(|i| &words[i]) {
        Some(before)
            if matches!(before.lower.as_str(), "number" | "flat" | "unit" | "house")
                && !words[start].apart =>
        {
            before.range.start
        }
        _ => words[start].range.start,
    };
    named.then(|| start..words[last].range.end)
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
    fn dictated_values_are_found() {
        assert_eq!(
            found("rappelle le 06 quinze 48 trente 11 ce soir"),
            ["06 quinze 48 trente 11"]
        );
        assert_eq!(
            found("zéro sept, cinquante et un, douze, quarante, zéro neuf, merci"),
            ["zéro sept, cinquante et un, douze, quarante, zéro neuf"]
        );
        assert_eq!(
            found("en 2017, 68 374 591 et 12 voix, trois absents"),
            [""; 0]
        );
        for (text, value) in [
            (
                "mon portable zéro six douze quatre vingt onze zéro trois vingt deux merci",
                "zéro six douze quatre vingt onze zéro trois vingt deux",
            ),
            (
                "call five five five oh one six eight about it",
                "five five five oh one six eight",
            ),
            (
                "ring oh seven nine double oh nine hundred two one three ta",
                "oh seven nine double oh nine hundred two one three",
            ),
            (
                "plate k a zero three m x four one one eight he",
                "k a zero three m x four one one eight",
            ),
            (
                "né le quatre mars deux mille onze, il",
                "quatre mars deux mille onze",
            ),
            (
                "my birthday is the second of may nineteen ninety one and",
                "second of may nineteen ninety one",
            ),
            (
                "chez elle neuf rue des lilas troisième étage",
                "neuf rue des lilas",
            ),
            (
                "behind number sixteen fern close ring",
                "number sixteen fern close",
            ),
            (
                "at thirty two b kauri street her",
                "thirty two b kauri street",
            ),
            (
                "es seis uno dos tres cuatro cinco cinco cero uno nueve y llego",
                "seis uno dos tres cuatro cinco cinco cero uno nueve",
            ),
        ] {
            assert_eq!(found(text), [value], "{text}");
        }
    }

    #[test]
    fn counts_and_times_are_left_alone() {
        for text in [
            "one two three four five six, testing",
            "pas plus de six mille deux cents euros",
            "pick up zoe at four thirty and buy two or three things",
            "il y a vingt deux chaises et trois tables",
            "three hundred and twelve people on the street",
            "one or two people in the way",
            "le pédiatre a une place jeudi matin",
            "the first of may two thousand nineteen was a Wednesday",
            "plan a or plan b, one of the two",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }
}
