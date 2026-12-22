//! People told by what they do in the sentence.
//!
//! "Will", "Fleur" and "Sunny" are words, and the models rarely dare to call
//! them names. But only somebody says, forgets, is on leave, or is asked: a
//! capitalised first name in that place is a person, whatever else it means.

use std::ops::Range;
use std::sync::LazyLock;

use crate::pattern::Regex;

use crate::generic::{is_common_body, is_country, is_household};
use crate::lexicon::{is_family, is_given, is_large_town};
use crate::names::TECHNOLOGY;
use crate::words::is_in_dictionary;

const NAME: &str = r"\p{Lu}[\p{L}’'-]*\p{Ll}(?: \p{Lu}\.)?";

struct Roles {
    /// What only somebody does, right after the name.
    acts: Regex,
    /// What is done to somebody, right before.
    receives: Regex,
    /// "his sister is called Dune": a name, whatever else the word means.
    kin: Regex,
    /// Lists of people: "Excusés : ".
    roll: Regex,
    /// "Summer, Autumn and Dawn"
    list: Regex,
    /// Lowercase names with an act that leaves no doubt.
    lower: Regex,
}

static ROLES: LazyLock<Option<Roles>> = LazyLock::new(|| {
    let acts = concat!(
        r"(?:(?:has |had |is |was |'s |would |will |also |just |a |est |n'est |ne |nous a |m'a |t'a |vous a |lui a )?(?:said|says|saying|asked|asks|wants|wanted|thinks|thought|told|tells|called|calls|emailed|phoned|replied|replies|confirmed|confirms|forgot|promised|agreed|refuses|refused|owes|signed|signs|apologi[sz]ed|complained|complains|resigned|insists|booked|suggested|suggests|noticed|volunteered",
        r"|off sick|off today|off until|on leave|on holiday|out sick|out until|out today|sick|late again|away|unwell|coming|covering|chairing|joining|bringing|taking over",
        r"|dit|dis|demandé|demande|veut|voulait|pense|relance|rappelle|rappelé|appelle|appelé|écrit|répondu|répond|confirme|confirmé|propose|proposé|signale|signalé|prévient|prévenu|oublié|signé|accepté|refusé|refuse|commande|vient|viendra|arrive|arrivé|arrivée|passe|passera|apporte|ramène|s'occupe|s'en occupe|gère|anime|souhaite|insiste|râle|absente?|malade|en congés?|en arrêt|en retard|au téléphone|d'accord|pas d'accord|pas là|pas le candidat|pas la candidate|ouvre|remplace)(?-u:\b)",
        r"|(?:will|can|could|should|must|may|might|to|doit|peut|va|devrait) (?:be|bring|book|call|check|chase|circulate|contact|cover|do|draft|email|finish|follow|get|go|have|help|join|lead|look|make|need|order|organi[sz]e|own|pick|prepare|present|price|print|review|run|see|send|share|sign|speak|take|talk|turn|update|write|appeler|apporter|commander|contacter|envoyer|faire|finir|gérer|passer|préparer|prendre|prévenir|rappeler|relancer|relire|rendre|rédiger|venir|vérifier|voir|être)(?-u:\b))"
    );
    let receives = concat!(
        r"(?:^|[^\p{L}\p{N}])(?i:with|w/|ask|asked|asking|tell|told|telling|remind|reminded|thank|thanks|email|emailed|phone|call|called|invite|warn|meet|met|behalf of|per|spoke (?:to|with)|talk(?:ed)? (?:to|with)|write to|wrote to|reply to|assigned to|belongs to|passed (?:it |this |the \p{L}+ )?to|give (?:it |this |the \p{L}+ )?to|from|for|not|and|mum|dad|brother|sister|wife|husband|son|daughter|cousin|neighbou?r|colleague|boss|chair",
        r"|avec|chez|dis à|dire à|demande à|demander à|demandé à|préviens|prévenir|prévenez|appelle|appeler|rappeler|rappelle|relancer|vu avec|vois avec|voir avec|remercier|invite|inviter|réponds à|répondre à|écrire à|donné à|donner à|confié à|remettre à|pouvoir à|c'est|par|sœur|frère|femme|mari|fils|fille|voisine?|collègue|copine|copain|petite?|excusée?|absente?|présente?|ni|et|à|a) ?:? ?$",
        r"|(?i:your|our|my|the|votre|notre|mon|ma|le|la) (?i:driver|courier|technician|plumber|waiter|waitress|nurse|agent|rep|advisor|cleaner|babysitter|chauffeur|livreur|technicien|technicienne|conseiller|conseillère|plombier|infirmière|serveur|serveuse|nounou) \($",
    );
    let roll = r"(?im)(?-u:\b)(?:present|attendees|attending|apologies|absent|absences?|regrets|participants|excusée?s?|présente?s?|absente?s?|en copie|cc|crew|on call|d'astreinte|équipe du jour|inscrits|invités|invitées|guests|who|qui|assigned|owners?|chair|secretary|treasurer|président|présidente|trésori[eè]re?|secrétaire)(?: de séance)? ?: ?([^\n.;]{2,160})";
    Some(Roles {
        acts: Regex::new(&format!(r"^ {acts}|^ \((?:chair|sick|absente?|excusée?|host|lead|stagiaire|intern)\)")).ok()?,
        receives: Regex::new(receives).ok()?,
        kin: Regex::new(r"(?i)(?-u:\b)(?:sœur|soeur|frère|fils|fille|bébé|femme|mari|sister|brother|son|daughter|baby|wife|husband|hermana?|hij[oa]|tochter|sohn)(?: aînée?| cadette?)?(?: (?:c'est|s'appelle|se prénomme|is called|is named|se llama|heißt)|'s name is) $").ok()?,
        roll: Regex::new(roll).ok()?,
        list: Regex::new(&format!(r"(?-u:\b){NAME}(?:(?:, (?:and |et )?| and | et | & | \+ ){NAME}){{1,9}}")).ok()?,
        lower: Regex::new(r"(?:^|\n|[.!?,] )(\p{Ll}{3,14}) (?:au téléphone|a appelé|a rappelé|called|rang|just called|on the phone|out sick|est malade|est absente?|on the \p{Ll}+, )").ok()?,
    })
});

/// People of `text` that their place in the sentence tells.
pub(crate) fn people(text: &str) -> Vec<Range<usize>> {
    let Some(roles) = ROLES.as_ref() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (word, at) in words(text) {
        if !is_name(text, word, at) {
            continue;
        }
        let (before, after) = (around_left(text, at), &text[at + word.len()..]);
        let acts = roles.acts.is_match(after);
        // "Content-Type: text" and "ValueError: bad" are written the same way.
        let speaks = is_given(word) && !word.contains('-') && {
            let mut next = after.chars();
            next.next() == Some(':')
                && next.next() == Some(' ')
                && next.next().is_some_and(char::is_lowercase)
        };
        // "will" is grammar before it is a name, so it is in no list.
        let given = is_given(word) || word == "Will";
        // After the start of a sentence a capital proves nothing, so the act
        // must be there. In its middle, being asked or told is enough.
        let receives = given && !starts_sentence(text, at) && roles.receives.is_match(before);
        if acts && (given || !is_in_dictionary(&word.to_lowercase()))
            || receives
            || speaks
            || roles.kin.is_match(before)
        {
            found.push(at..at + word.len());
        }
    }
    for list in roles.list.find_iter(text) {
        let names: Vec<(&str, usize)> = words(list.as_str()).collect();
        let people = names
            .iter()
            .filter(|(word, at)| {
                word.len() > 1 && is_name(text, word, list.start() + at) && is_given(word)
            })
            .count();
        let all = names
            .iter()
            .filter(|(word, _)| word.chars().count() > 1)
            .count();
        if people >= 2 && people == all {
            for (word, at) in names {
                found.push(list.start() + at..list.start() + at + word.len());
            }
        }
    }
    for roll in roles.roll.captures_iter(text) {
        let Some(list) = roll.get(1) else { continue };
        for entry in list.as_str().split([',', ';', '(', ')']) {
            let entry = entry.trim();
            let start = entry.as_ptr() as usize - text.as_ptr() as usize;
            let words: Vec<&str> = entry.split(' ').collect();
            let person = !entry.is_empty()
                && words.len() <= 4
                && words.iter().all(|word| {
                    word.starts_with(char::is_uppercase)
                        && !word.contains(|c: char| c.is_ascii_digit())
                })
                && words.iter().all(|word| {
                    let lower = word.to_lowercase();
                    !is_thing(word)
                        && (!is_in_dictionary(&lower) || is_given(word) || is_family(word))
                })
                && entry.chars().skip(1).any(char::is_lowercase);
            if person {
                found.push(start..start + entry.len());
            }
        }
    }
    for name in roles.lower.captures_iter(text) {
        if let Some(name) = name.get(1).filter(|name| is_given(name.as_str())) {
            found.push(name.range());
        }
    }
    found
}

/// Capitalised words, with where they start.
fn words(text: &str) -> impl Iterator<Item = (&str, usize)> {
    text.split(|c: char| !c.is_alphabetic() && c != '-')
        .filter(|word| word.starts_with(char::is_uppercase))
        .map(|word| {
            let word = word.trim_end_matches('-');
            (word, word.as_ptr() as usize - text.as_ptr() as usize)
        })
}

fn around_left(text: &str, at: usize) -> &str {
    let from = text.ceil_char_boundary(at.saturating_sub(40));
    text[from..at].rsplit('\n').next().unwrap_or_default()
}

fn starts_sentence(text: &str, at: usize) -> bool {
    text[..at]
        .trim_end_matches([' ', '"', '«', '“', '-', '*', '\u{a0}'])
        .chars()
        .next_back()
        .is_none_or(|c| matches!(c, '.' | '!' | '?' | '\n' | ':'))
}

fn is_name(text: &str, word: &str, at: usize) -> bool {
    let after = &text[at + word.len()..];
    let glued = text[..at].ends_with(|c: char| c.is_alphanumeric() || "_@/\\.#$-'’".contains(c))
        || after.starts_with(|c: char| c.is_alphanumeric() || "_@/\\($=[".contains(c));
    let count = word.chars().count();
    // `EncodeConfig` and "Dual-licensed" are written like no name.
    let parts = || word.split('-');
    let code = parts().any(|part| {
        let humps = part.chars().skip(1).filter(|c| c.is_uppercase()).count();
        let celtic = ["Mc", "Mac", "De", "Di", "Le", "La", "Fitz", "Van", "Du"]
            .iter()
            .any(|start| part.starts_with(start));
        humps > 0 && !celtic && part.chars().any(char::is_lowercase)
    }) || parts().count() == 2
        && parts()
            .next_back()
            .is_some_and(|part| part.starts_with(char::is_lowercase) && is_in_dictionary(part));
    !code
        && (2..=20).contains(&count)
        && word.chars().skip(1).any(char::is_lowercase)
        && !glued
        && !is_thing(word)
        && (count >= 3 || is_given(word))
}

/// Days, months, towns, products, and the words a sentence starts with.
fn is_thing(word: &str) -> bool {
    #[rustfmt::skip]
    const NOT_PEOPLE: &[&str] = &[
        "i", "he", "she", "it", "we", "you", "they", "who", "what", "that", "this", "there", "these", "those", "which", "everyone", "everybody", "someone", "somebody", "nobody", "anyone", "one", "all", "both", "each", "please", "can", "could",
        "the", "a", "an", "my", "your", "his", "her", "our", "their", "and", "or", "but", "if", "when", "then", "just", "also", "still", "do", "did", "is", "are", "was", "not", "no", "yes", "ok",
        "je", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "ça", "cela", "ceci", "qui", "que", "tout", "tous", "toutes", "personne", "chacun", "le", "la", "les", "un", "une", "des", "mon", "ma", "ton", "ta", "son", "sa", "ce", "cette",
        "et", "ou", "mais", "si", "quand", "alors", "non", "oui", "rien", "quelqu'un", "merci", "bonjour", "salut", "madame", "monsieur", "mister", "sir", "madam", "client", "customer", "manager", "director", "patient", "agent",
        "mum", "dad", "mom", "papa", "maman", "god", "dieu", "siri", "alexa", "claude", "gemini", "copilot", "cortana", "santa", "bug", "france", "angular", "maven", "jupiter", "venus", "mars", "mercury", "saturn", "neptune", "pluto",
        "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
        "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche", "janvier", "février", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre", "noël", "pâques", "easter", "christmas",
    ];
    let lower = word.to_lowercase();
    NOT_PEOPLE.contains(&lower.as_str())
        || TECHNOLOGY.contains(&lower.as_str())
        || is_country(word)
        || is_large_town(word)
        || is_common_body(word)
        || is_household(&lower) && !is_given(word)
        || crate::keys::kind_of(word).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = people(text).into_iter().map(|r| &text[r]).collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    #[test]
    fn who_acts_or_is_asked_is_a_person() {
        for (text, names) in [
            (
                "Need a card. Will will be 50 and Grace thinks so",
                &["Grace", "Will"][..],
            ),
            (
                "\"Sunny to check signage, Rich to price editors\"",
                &["Rich", "Sunny"],
            ),
            ("« Désiré n'est pas le candidat désiré »", &["Désiré"]),
            ("victoire au téléphone : oui", &["victoire"]),
            ("keys to clubhouse w/ Tadhg, then", &["Tadhg"]),
            ("ouverture 14h05. excusé : Reto. la régie", &["Reto"]),
            (
                "Summer, Autumn and Dawn share a flat",
                &["Autumn", "Dawn", "Summer"],
            ),
            ("du coup c'est Aurore qui ouvre", &["Aurore"]),
            ("Colombe relance le notaire", &["Colombe"]),
        ] {
            assert_eq!(found(text), names, "{text}");
        }
    }

    #[test]
    fn things_do_nothing() {
        for text in [
            "Will you check the Rich Text editor?",
            "May will be busy, Friday is off",
            "Grafana will send alerts with Docker and Redis",
            "He said the Customer wants a refund",
            "Summer is hot. Hope is a feeling. Mark as read",
            "Paris et Lyon, London and Berlin",
            "Présents : Direction, Comptabilité",
            "Votre rendez-vous avec Madame la maire",
        ] {
            assert_eq!(found(text), [""; 0], "{text}");
        }
    }
}
