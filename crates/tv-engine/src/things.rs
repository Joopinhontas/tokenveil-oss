//! Words of programs and common nouns that the models take for names.
//!
//! `elif`, `nokogiri` and "les pages de manuel" name nobody. The vocabulary of
//! software tells the first two; the third is a common noun after
//! an article, in a text that writes its capitals.

use std::ops::Range;
use std::sync::LazyLock;

use crate::pattern::Regex;

use crate::lexicon::{is_family, is_given};
use crate::technical::{is_known, is_of_every_program};
use crate::words::is_in_dictionary;

/// Words of every language of programming that are also first names.
#[rustfmt::skip]
const KEYWORDS: &[&str] = &["elif", "max", "mark", "bill", "will", "rose", "art", "grant", "ray", "dom", "val", "eli", "link", "chase", "tag", "case", "cast", "mod", "dot", "ari", "ada", "ruby", "jade", "pat", "sol"];

/// First names that are common nouns as well, in lowercase.
#[rustfmt::skip]
const HOMOGRAPHS: &[&str] = &[
    "manuel", "manuels", "pierre", "rose", "marine", "olive", "violette", "marguerite", "iris", "aurore", "constance", "prudence", "clémence", "patience", "espérance", "victoire", "ambre", "jade", "perle", "blanche", "claire", "noël", "carmin", "romain", "basile", "grant", "mark", "bill", "art", "will", "faith", "hope", "grace", "joy", "dawn", "summer", "autumn", "lance", "chance", "robin", "pearl", "ruby", "amber", "ivy", "lily", "holly", "chase", "trace", "page", "drew", "guy", "rob", "sue", "pat", "jack", "gene", "major", "dean", "earl", "duke", "king", "prince", "herb", "cliff", "brook", "glen", "heath", "dale", "ray", "sunny", "rusty",
];

fn is_in_code(text: &str, range: &Range<usize>) -> bool {
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |at| range.end + at);
    text[start..end].contains(['(', '{', '=', ';', '[', '`'])
}

/// A word of programs that is neither a first name nor a surname.
pub(crate) fn is_program(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let lower = value.to_lowercase();
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let line = &text[start..range.start];
    // `<family>Comic Neue</family>`, `font-family: "Work Sans"`
    if line.ends_with("<family>") || line.contains("font-family:") || line.contains("font_family") {
        return true;
    }
    if value.len() < 3 || !value.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    let signal = value
        .strip_prefix("SIG")
        .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase()));
    if signal {
        return true;
    }
    if is_given(&lower) || is_family(&lower) {
        // `elif self.check()`: a name there would be a person of the chat.
        return value == lower && KEYWORDS.contains(&value) && is_in_code(text, range);
    }
    if value == lower {
        return is_known(&lower);
    }
    // "Avahi": the same word is a command or a package elsewhere in the text.
    let inner = value.chars().skip(1).any(char::is_uppercase) && value != value.to_uppercase();
    // "Will" stays a person, whatever the text says with "will".
    inner && is_known(&lower)
        || !is_in_dictionary(&lower)
            && (is_of_every_program(&lower) || is_known(&lower) && is_word_of(text, &lower))
}

/// Whether `word` stands alone somewhere in the text.
fn is_word_of(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let edge = |c: char| !c.is_alphanumeric() && c != '@';
        text[..at].chars().next_back().is_none_or(edge)
            && text[at + word.len()..].chars().next().is_none_or(edge)
    })
}

/// "les pages de manuel": a common noun in lowercase, after an article,
/// where the text gives names their capital.
pub(crate) fn is_common_noun(text: &str, range: &Range<usize>, careful: impl Fn() -> bool) -> bool {
    static ARTICLE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[^\p{L}])(?:le|les|un|des?|du|ce|cet|cette|la|une|aux?|the|an?|this|each)\s+$").ok()
    });
    let value = &text[range.clone()];
    let from = text.ceil_char_boundary(range.start.saturating_sub(32));
    value.chars().all(char::is_lowercase)
        && HOMOGRAPHS.contains(&value)
        && ARTICLE
            .as_ref()
            .is_some_and(|article| article.is_match(&text[from..range.start]))
        && careful()
}

/// Whether the sentences of a text begin with a capital.
pub(crate) fn writes_capitals(text: &str) -> bool {
    static SENTENCE: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"[\p{Ll}\p{N})][.!?]\s+(\p{L})").ok());
    let Some(sentence) = SENTENCE.as_ref() else {
        return false;
    };
    let (mut capitals, mut others) = (0, 0);
    for found in sentence.captures_iter(text).take(200) {
        match found[1].starts_with(char::is_uppercase) {
            true => capitals += 1,
            false => others += 1,
        }
    }
    capitals >= 2 && capitals >= 4 * others
}

/// What opens a message, in the languages of our users.
#[rustfmt::skip]
const SALUTATIONS: &[&str] = &[
    "bonjour", "bonsoir", "salut", "coucou", "cher", "chère", "chers", "rebonjour", "re-bonjour", "bjr", "bsr", "slt", "merci", "bienvenue", "enchanté", "désolé", "désolée", "pardon", "félicitations", "bravo", "courage", "cordialement",
    "hello", "hi", "hey", "hiya", "howdy", "greetings", "welcome", "thanks", "cheers", "sorry", "congratulations", "regards", "good morning", "good afternoon", "good evening", "good day", "morning", "evening", "thank you", "happy birthday",
    "hallo", "moin", "servus", "grüezi", "grüß gott", "guten tag", "guten morgen", "guten abend", "danke", "vielen dank", "willkommen", "entschuldigung", "moien", "gudde moien", "addi", "äddi",
    "hola", "buenas", "buenos días", "buenos dias", "buenas tardes", "buenas noches", "gracias", "bienvenido", "bienvenida", "perdón", "bon dia", "bona tarda", "gràcies", "kaixo", "egun on", "demat",
    "ciao", "buongiorno", "buon giorno", "buonasera", "buona sera", "salve", "grazie", "benvenuto", "benvenuta", "scusa",
    "olá", "ola", "oi", "bom dia", "boa tarde", "boa noite", "obrigado", "obrigada", "bem-vindo", "desculpe",
    "hoi", "goedemorgen", "goedemiddag", "goedenavond", "goedendag", "goeiedag", "goeiemorgen", "dag", "beste", "bedankt", "dank je", "dank u", "welkom", "sorry",
    "hej", "hei", "hejsan", "tjena", "god morgon", "god morgen", "god dag", "goddag", "tack", "takk", "tak", "moi", "terve", "kiitos", "hyvää päivää",
    "cześć", "dzień dobry", "dobry wieczór", "witam", "witaj", "dziękuję", "ahoj", "dobrý den", "děkuji", "dobrý deň", "ďakujem", "szia", "helló", "jó napot", "köszönöm", "bună", "bună ziua", "mulțumesc", "zdravo", "dobar dan", "hvala", "здравей", "добър ден", "tere", "sveiki", "labas",
    "привет", "здравствуйте", "добрый день", "доброе утро", "спасибо", "привіт", "добрий день", "дякую", "γεια", "γεια σας", "καλημέρα", "καλησπέρα", "ευχαριστώ",
    "merhaba", "selam", "selamlar", "günaydın", "iyi günler", "teşekkürler", "salam", "salaam", "salam alaykoum", "salam aleykoum", "namaste", "namaskar", "vanakkam", "mbote", "nanga def", "jambo", "habari", "sannu", "selamat pagi", "halo", "kumusta", "xin chào", "aloha", "shalom", "مرحبا", "السلام عليكم", "שלום", "नमस्ते", "こんにちは", "你好", "안녕하세요",
];

/// Those that are first names as well.
const FIRST_NAMES: &[&str] = &[
    "dag",
    "ola",
    "halo",
    "selam",
    "salam",
    "salve",
    "bienvenido",
    "bienvenida",
];

/// "Bonjour, Claire Morel n'arrive plus à...": a greeting that the name after
/// it, or the list of surnames, makes a person of. `Hallo, Petra` after a label
/// or in a list of people stays a name.
pub(crate) fn is_salutation(text: &str, range: &Range<usize>) -> bool {
    static ROW: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?m)^\p{Lu}[\p{L}'-]+, ?\p{Lu}[\p{L}-]+[ \t]*(?:$|[;,|(\t])").ok()
    });
    // The models also take one word of two: "Boa tarde", "Dobrý den".
    let edge = |c: char| ",!.?:\n…，、([\"«“*>".contains(c);
    let head = text[..range.start].rfind(edge).map_or(0, |at| {
        at + text[at..].chars().next().map_or(1, char::len_utf8)
    });
    let tail = text[range.end..]
        .find(edge)
        .map_or(text.len(), |at| range.end + at);
    let phrase = text[head..tail].trim();
    let value = &text[range.clone()];
    let known = |words: &str| {
        words.len() <= 40
            && SALUTATIONS.contains(&words.to_lowercase().replace('\u{a0}', " ").as_str())
    };
    if !known(phrase) && !known(value) {
        return false;
    }
    let range = match known(phrase) {
        true => head..tail,
        false => range.clone(),
    };
    let after = &text[range.end..];
    // A cell of a row is followed by its comma alone.
    let closed = after.is_empty()
        || after.starts_with(['!', '.', '\n', ' ', '…', ':', '，', '、'])
        || after.starts_with(", ")
        || after.starts_with(",\n");
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let before =
        text[start..range.start].trim_end_matches([' ', '"', '«', '“', '\'', '*', '>', '\u{a0}']);
    let opens = match before.strip_suffix(':') {
        // "Nom : Salut" and "Lucas: Salut, Anna".
        Some(label) => crate::keys::kind_of(label.trim()).is_none(),
        None => before.is_empty() || before.ends_with(['.', '!', '?', '-', ']', ')', '(']),
    };
    // "Dag, Ola and Kari": a first name is dropped only before a whole name.
    let named = FIRST_NAMES.contains(&value.to_lowercase().as_str())
        && !after
            .trim_start_matches([',', ' '])
            .split(' ')
            .take(2)
            .all(|word| word.starts_with(char::is_uppercase));
    let listed = || {
        ROW.as_ref()
            .is_some_and(|row| row.find_iter(text).take(2).count() >= 2)
    };
    let shouted = value.chars().count() > 3 && value.chars().all(char::is_uppercase);
    closed && opens && !named && !shouted && !listed()
}

/// "un utilisateur avancé", "user namespaces": what follows describes the
/// users, or is a thing of theirs.
pub(crate) fn is_kind_of_user(text: &str, range: &Range<usize>) -> bool {
    static NOUN: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[^\p{L}])(un|une|chaque|tout|aucun|an?|any|each|every|no|another)\s+(?:utilisateur|utilisatrice|user|account|compte)\s+$").ok()
    });
    let value = &text[range.clone()];
    if !value.chars().all(char::is_lowercase) {
        return false;
    }
    let from = text.ceil_char_boundary(range.start.saturating_sub(40));
    let before = &text[from..range.start];
    let announced = before.ends_with("user ") || before.ends_with("utilisateur ");
    NOUN.as_ref().is_some_and(|noun| noun.is_match(before))
        || announced && value.ends_with('s') && is_of_every_program(value.trim_end_matches('s'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(text: &str, value: &str) -> Range<usize> {
        let at = text.find(value).unwrap();
        at..at + value.len()
    }

    #[test]
    fn words_of_programs_are_not_names() {
        for (text, value) in [
            ("token.value\n  elif self.check(a)", "elif"),
            ("later SIGTERM again", "SIGTERM"),
            ("<family>Pzhqyps Sans</family>", "Pzhqyps Sans"),
            ("If Avahi is missing, install avahi", "Avahi"),
        ] {
            assert!(is_program(text, &place(text, value)), "{text}");
        }
        for (text, value) in [
            ("ask Kowalik about it", "Kowalik"),
            ("ask max about it", "max"),
            ("If Avahi is missing", "Avahi"),
            ("Will said that he will come", "Will"),
        ] {
            assert!(!is_program(text, &place(text, value)), "{text}");
        }
    }

    #[test]
    fn common_nouns_follow_an_article() {
        let text = "Les pages de manuel. Elles sont lues. Puis fermées.";
        let range = place(text, "manuel");
        assert!(is_common_noun(text, &range, || writes_capitals(text)));
        let text = "demande à manuel. il est là. voilà";
        let range = place(text, "manuel");
        assert!(!is_common_noun(text, &range, || writes_capitals(text)));
        let text = "Les pages de manuel. elles sont lues. puis fermées.";
        assert!(!writes_capitals(text));
    }

    #[test]
    fn greetings_are_not_people() {
        for text in [
            "Bonjour, Claire Morel n'arrive plus à se connecter.",
            "Merci !\nSalut, Claire Morel est partie",
            "Guten Morgen, Petra Kowalik hat angerufen",
            "Buonasera, Claire Morel non risponde",
            "Lucas: Salut, Anna",
            "Dobrý den, Petra Kowalik",
        ] {
            let end = text.find([',']).unwrap();
            let start = text[..end].rfind(['\n', ':']).map_or(0, |at| at + 1);
            let start = end - text[start..end].trim_start().len();
            assert!(is_salutation(text, &(start..end)), "{text}");
        }
        for (text, value) in [
            ("Patient : Salut, Claire", "Salut"),
            ("SALUT, Claire", "SALUT"),
            ("Hallo, Petra\nWeber, Hans\n", "Hallo"),
            ("Morel, Claire", "Morel"),
            ("Dag, Ola and Kari", "Dag"),
            ("0419,Nowak,Ola,Logistics,T. Weber", "Ola"),
        ] {
            assert!(!is_salutation(text, &place(text, value)), "{text}");
        }
    }

    #[test]
    fn kinds_of_users_are_no_account() {
        for (text, value, kind) in [
            ("donne à un utilisateur aveugle un accès", "aveugle", true),
            ("sets the GID for user namespaces, the", "namespaces", true),
            ("connect as user kowalik now", "kowalik", false),
        ] {
            assert_eq!(is_kind_of_user(text, &place(text, value)), kind, "{text}");
        }
    }
}
