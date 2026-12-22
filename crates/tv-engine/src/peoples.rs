//! Peoples and languages: "a French phone number", "auf Englisch".
//!
//! The models take the capital of these adjectives for the one of a name. They
//! name somebody only next to a first name or a title, or when the text gives
//! the same surname after a first name elsewhere.

use std::ops::Range;

use crate::lexicon::is_given;

/// Adjectives and names of peoples and languages. Those that are first of all
/// the name of somebody ("Norman", "Roman", "Breton", "Picard", "Dan") are left
/// out.
#[rustfmt::skip]
const PEOPLES: &[&str] = &[
    // English
    "afghan", "albanian", "algerian", "american", "arab", "arabic", "argentine", "argentinian", "armenian", "asian", "african", "australian", "austrian", "azerbaijani", "bangladeshi", "basque", "belarusian", "belgian", "bengali", "bolivian", "bosnian",
    "brazilian", "british", "bulgarian", "burmese", "cambodian", "cameroonian", "canadian", "cantonese", "catalan", "chilean", "chinese", "colombian", "congolese", "croatian", "cuban", "cypriot", "czech", "danish", "dutch", "ecuadorian", "egyptian", "emirati",
    "english", "estonian", "ethiopian", "european", "farsi", "filipino", "finnish", "flemish", "french", "gaelic", "galician", "georgian", "german", "ghanaian", "greek", "gujarati", "haitian", "hebrew", "hindi", "hungarian", "icelandic", "indian", "indonesian", "iranian",
    "iraqi", "irish", "israeli", "italian", "ivorian", "jamaican", "japanese", "jordanian", "kazakh", "kenyan", "khmer", "korean", "kurdish", "kuwaiti", "latin", "latvian", "lebanese", "libyan", "lithuanian", "luxembourgish", "macedonian", "malagasy", "malay", "malaysian",
    "maltese", "mandarin", "maori", "marathi", "mexican", "moldovan", "mongolian", "moroccan", "nepali", "nigerian", "norwegian", "pakistani", "palestinian", "panamanian", "paraguayan", "persian", "peruvian", "polish", "portuguese", "punjabi", "qatari", "romanian",
    "russian", "rwandan", "saudi", "scottish", "senegalese", "serbian", "singaporean", "slovak", "slovakian", "slovene", "slovenian", "somali", "spanish", "sudanese", "swahili", "swedish", "swiss", "syrian", "taiwanese", "tamil", "tanzanian", "telugu", "thai",
    "tunisian", "turkish", "ugandan", "ukrainian", "urdu", "uruguayan", "uzbek", "venezuelan", "vietnamese", "welsh", "yoruba", "zambian", "zimbabwean", "zulu", "québécois", "quebecois", "scandinavian", "slavic", "nordic", "germanic", "cyrillic", "anglophone", "francophone",
    "americans", "australians", "belgians", "brazilians", "canadians", "europeans", "germans", "indians", "italians", "russians", "mexicans", "africans", "asians", "arabs", "greeks", "czechs", "koreans", "egyptians", "norwegians", "ukrainians", "romanians", "hungarians", "austrians",
    "englishman", "frenchman", "dutchman", "irishman",
    // French
    "afghane", "africain", "africaine", "albanais", "albanaise", "algérien", "algérienne", "allemand", "allemande", "allemands", "américain", "américaine", "américains", "anglais", "anglaise", "arabe", "arabes", "argentin", "arménien", "arménienne", "asiatique", "australien", "australienne",
    "autrichien", "autrichienne", "belge", "belges", "biélorusse", "bosniaque", "brésilien", "brésilienne", "britannique", "britanniques", "bulgare", "camerounais", "camerounaise", "canadien", "canadienne", "catalane", "chilien", "chilienne", "chinois", "chinoise", "chypriote", "colombien",
    "colombienne", "congolais", "congolaise", "coréen", "coréenne", "corse", "croate", "cubain", "danois", "danoise", "écossais", "écossaise", "égyptien", "égyptienne", "espagnol", "espagnole", "espagnols", "estonien", "estonienne", "éthiopien", "européen", "européenne", "européens", "finlandais",
    "finlandaise", "finnois", "flamand", "flamande", "français", "francais", "française", "françaises", "francaise", "gallois", "galloise", "géorgien", "géorgienne", "grec", "grecque", "haïtien", "haïtienne", "hébreu", "hollandais", "hollandaise", "hongrois", "hongroise", "indien", "indienne",
    "indonésien", "indonésienne", "irakien", "irakienne", "iranien", "iranienne", "irlandais", "irlandaise", "islandais", "islandaise", "israélien", "israélienne", "italien", "italienne", "italiens", "ivoirien", "ivoirienne", "japonais", "japonaise", "kurde", "letton", "lettone", "libanais",
    "libanaise", "lituanien", "lituanienne", "luxembourgeois", "luxembourgeoise", "macédonien", "malgache", "maltais", "marocain", "marocaine", "mexicain", "mexicaine", "moldave", "mongol", "néerlandais", "néerlandaise", "népalais", "nigérian", "nigériane", "norvégien", "norvégienne", "occitan", "pakistanais",
    "pakistanaise", "palestinien", "palestinienne", "persan", "péruvien", "péruvienne", "polonais", "polonaise", "portugais", "portugaise", "québécoise", "roumain", "roumaine", "russe", "russes", "sénégalais", "sénégalaise", "serbe", "slovaque", "slovène", "somalien", "soudanais", "suédois",
    "suédoise", "suisse", "suisses", "syrien", "syrienne", "tchèque", "thaïlandais", "thaïlandaise", "tunisien", "tunisienne", "turc", "turque", "ukrainien", "ukrainienne", "vénézuélien", "vietnamien", "vietnamienne",
    // German
    "deutsch", "deutsche", "deutschen", "deutscher", "deutsches", "englisch", "englische", "englischen", "englischer", "französisch", "französische", "französischen", "französischer", "spanisch", "spanische", "spanischen", "italienisch", "italienische", "italienischen", "portugiesisch",
    "portugiesische", "niederländisch", "niederländische", "niederländischen", "polnisch", "polnische", "polnischen", "tschechisch", "tschechische", "türkisch", "türkische", "türkischen", "russisch", "russische", "russischen", "schweizer", "schweizerisch", "schweizerische", "österreichisch", "österreichische",
    "österreichischen", "dänisch", "dänische", "schwedisch", "schwedische", "norwegisch", "norwegische", "finnisch", "finnische", "ungarisch", "ungarische", "rumänisch", "rumänische", "bulgarisch", "griechisch", "griechische", "arabisch", "arabische", "chinesisch", "chinesische", "japanisch", "japanische",
    "koreanisch", "amerikanisch", "amerikanische", "amerikanischen", "britisch", "britische", "britischen", "belgisch", "belgische", "europäisch", "europäische", "europäischen", "kroatisch", "serbisch", "slowakisch", "slowenisch", "ukrainisch", "ukrainische", "hebräisch", "indisch", "indische",
    // Spanish
    "español", "española", "españoles", "espanol", "inglés", "inglesa", "francés", "francesa", "alemán", "alemana", "italiano", "italiana", "portugués", "portuguesa", "holandés", "holandesa", "neerlandés", "polaco", "polaca", "ruso", "rusa", "chino", "japonés", "japonesa", "coreano", "árabe",
    "griego", "turco", "turca", "sueco", "sueca", "danés", "noruego", "finlandés", "húngaro", "rumano", "rumana", "checo", "ucraniano", "ucraniana", "suizo", "belga", "austríaco", "estadounidense", "mexicano", "mexicana", "argentino", "argentina", "colombiano", "colombiana", "chileno", "chilena",
    "peruano", "peruana", "venezolano", "venezolana", "brasileño", "brasileña", "catalán", "gallego", "vasco", "castellano", "marroquí", "británico", "británica", "europeo", "europea", "latinoamericano",
    // Italian
    "inglese", "inglesi", "francese", "francesi", "tedesco", "tedesca", "tedeschi", "spagnolo", "spagnola", "portoghese", "olandese", "polacco", "polacca", "russo", "russa", "cinese", "giapponese", "arabo", "araba", "greco", "svedese", "danese", "norvegese", "finlandese", "ungherese", "rumeno",
    "rumena", "ceco", "ucraino", "ucraina", "svizzero", "svizzera", "austriaco", "austriaca", "americano", "americana", "britannico", "italiani", "italiane",
    // Portuguese
    "inglês", "francês", "alemão", "alemã", "espanhol", "espanhola", "português", "holandês", "polonês", "polonesa", "chinês", "japonês", "grego", "romeno", "tcheco", "suíço", "suíça", "brasileiro", "brasileira", "angolano", "moçambicano", "europeu", "europeia", "britânico",
    // Dutch
    "nederlands", "nederlandse", "engels", "engelse", "duits", "duitse", "frans", "franse", "spaans", "spaanse", "italiaans", "italiaanse", "portugees", "portugese", "pools", "poolse", "turks", "turkse", "grieks", "zweeds", "zweedse", "deens", "deense", "noors", "noorse", "fins",
    "hongaars", "roemeens", "tsjechisch", "vlaams", "vlaamse", "zwitsers", "oostenrijks", "marokkaans", "marokkaanse", "amerikaans", "amerikaanse", "brits", "britse", "europees", "europese", "chinees", "japans", "japanse",
    // Polish
    "polski", "polska", "polskie", "polskiego", "angielski", "angielska", "niemiecki", "niemiecka", "francuski", "hiszpański", "włoski", "rosyjski", "ukraiński", "czeski", "słowacki", "szwedzki",
    // Scandinavian, by their own name
    "svenska", "svensk", "dansk", "danske", "norsk", "norske", "engelsk", "engelska", "tysk", "tyska", "fransk", "franska", "spansk", "spanska", "finska", "suomi", "íslenska", "magyar", "română", "türkçe", "čeština", "hrvatski", "srpski", "slovenčina", "slovenščina", "eesti", "latviešu", "lietuvių",
];

/// Titles and greetings: the word after them is a surname.
#[rustfmt::skip]
const TITLES: &[&str] = &[
    "m", "mr", "mrs", "ms", "miss", "mme", "mlle", "madame", "monsieur", "mademoiselle", "dr", "docteur", "doctor", "prof", "maître", "sir", "frau", "herr", "señor", "señora", "sr", "sra", "signor", "signora", "sig", "dear", "cher", "chère", "dhr", "mevr", "pan", "pani",
];

/// Whether a range starts with a people and goes on with ordinary words or the
/// initials of a document: "Welsh road signs", "Romanian CNP".
pub(crate) fn is_thing_of_people(value: &str) -> bool {
    let mut words = value.split(' ');
    let mut rest = 0;
    words
        .next()
        .is_some_and(|word| PEOPLES.contains(&word.to_lowercase().as_str()))
        && words.all(|word| {
            rest += 1;
            let initials =
                (2..=5).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_uppercase());
            initials || word.chars().all(char::is_lowercase) && crate::words::is_in_dictionary(word)
        })
        && rest > 0
}

/// Whether a range only tells a people or a language: "French", "Franco
/// Belge", "Norwegian, Swedish". `names` are the ranges of the other people.
pub(crate) fn is_people<'a>(
    text: &str,
    range: &Range<usize>,
    mut names: impl Iterator<Item = &'a Range<usize>>,
) -> bool {
    let value = &text[range.clone()];
    let mut words = value
        .split(|c: char| !(c.is_alphabetic() || c == '\''))
        .filter(|word| !word.is_empty())
        .peekable();
    words.peek().is_some()
        && words.all(|word| PEOPLES.contains(&word.to_lowercase().as_str()))
        && !value.contains(|c: char| c.is_ascii_digit())
        && !follows_name(&text[..range.start])
        && !precedes_first_name(&text[range.end..])
        && !names.any(|other| {
            other != range
                && text[other.clone()]
                    .strip_suffix(value)
                    .is_some_and(|first| first.ends_with([' ', '-']))
        })
}

/// "Mr French", "Dawn French".
fn follows_name(before: &str) -> bool {
    let Some(word) = before
        .strip_suffix(' ')
        .and_then(|before| before.trim_end_matches('.').split([' ', '\n']).next_back())
    else {
        return false;
    };
    TITLES.contains(&word.to_lowercase().as_str())
        || word.starts_with(char::is_uppercase)
            && is_given(word)
            && !crate::words::is_in_dictionary(&word.to_lowercase())
}

/// "French, Dawn".
fn precedes_first_name(after: &str) -> bool {
    let word = after
        .strip_prefix(", ")
        .and_then(|after| after.split(|c: char| !c.is_alphabetic()).next())
        .unwrap_or_default();
    let lower = word.to_lowercase();
    word.starts_with(char::is_uppercase) && is_given(word) && !PEOPLES.contains(&lower.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people(text: &str, value: &str, others: &[&str]) -> bool {
        let at = |value: &str| {
            let start = text.find(value).unwrap_or_default();
            start..start + value.len()
        };
        let others: Vec<_> = others.iter().map(|other| at(other)).collect();
        let last = text.rfind(value).unwrap_or_default();
        is_people(text, &(last..last + value.len()), others.iter())
    }

    #[test]
    fn peoples_and_languages_are_nobody() {
        for (text, value) in [
            ("matches a French phone number", "French"),
            ("une plaque Italienne", "Italienne"),
            ("auf Englisch bitte", "Englisch"),
            ("formato Español", "Español"),
            ("Norwegian, Swedish and Danish", "Norwegian, Swedish"),
            ("in Nederlands", "Nederlands"),
        ] {
            assert!(people(text, value, &[]), "{text}");
        }
    }

    #[test]
    fn surnames_of_the_same_form_are_somebody() {
        for (text, value, others) in [
            ("Mr French will call", "French", &[] as &[&str]),
            ("ask Kenji French", "French", &[]),
            (
                "Irvine Welsh signed. Welsh wants it",
                "Welsh",
                &["Irvine Welsh"],
            ),
            ("Dawn French", "Dawn French", &[]),
            ("French, Dawn", "French", &[]),
        ] {
            assert!(!people(text, value, others), "{text}");
        }
    }
}
