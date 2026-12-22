//! Lists of given names, surnames and large towns of the world.
//!
//! They prove nothing alone: "Rose", "Grant" and "Nice" are words too. They
//! weigh what the models, the spelling and the sentence say. Built by
//! `tools/models/names/build.py` from sources in the public domain.

use std::collections::HashSet;
use std::sync::LazyLock;

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

type Words = LazyLock<HashSet<&'static str>>;

static GIVEN: Words = LazyLock::new(|| include_str!("names-given.txt").lines().collect());
static FAMILY: Words = LazyLock::new(|| include_str!("names-family.txt").lines().collect());
static TOWNS: Words = LazyLock::new(|| include_str!("towns.txt").lines().collect());
/// Towns under 200 000 people that are the name of nobody.
static SMALLER: Words = LazyLock::new(|| include_str!("towns-smaller.txt").lines().collect());
/// Companies, programs, newspapers, bands, clubs and museums that many
/// encyclopedias describe, and the regions of the world.
static PUBLIC: Words = LazyLock::new(|| include_str!("public-names.txt").lines().collect());
static REGIONS: Words = LazyLock::new(|| include_str!("regions.txt").lines().collect());
/// Public figures whom at least thirty encyclopedias describe, and characters.
static PEOPLE: Words = LazyLock::new(|| include_str!("public-people.txt").lines().collect());
/// Towns from ten thousand people, rivers, mountains, islands and castles.
static PLACES: Words = LazyLock::new(|| include_str!("places.txt").lines().collect());

/// Lowercase without accents, as the lists of names are written.
pub(crate) fn fold(word: &str) -> String {
    let mut folded = String::with_capacity(word.len());
    for c in word.nfd().filter(|c| !is_combining_mark(*c)) {
        match c {
            'ø' | 'Ø' => folded.push('o'),
            'ł' | 'Ł' => folded.push('l'),
            'đ' | 'Đ' | 'ð' => folded.push('d'),
            'ı' => folded.push('i'),
            'ß' => folded.push_str("ss"),
            'æ' | 'Æ' => folded.push_str("ae"),
            'œ' | 'Œ' => folded.push_str("oe"),
            '’' => folded.push('\''),
            'þ' | 'Þ' => folded.push_str("th"),
            c => folded.extend(c.to_lowercase()),
        }
    }
    folded
}

/// Whether somebody somewhere is called so, as a first name.
pub(crate) fn is_given(word: &str) -> bool {
    let folded = fold(word);
    GIVEN.contains(folded.as_str())
        || folded.contains('-') && folded.split('-').all(|part| GIVEN.contains(part))
}

/// Whether a family has this name.
pub(crate) fn is_family(word: &str) -> bool {
    FAMILY.contains(fold(word).as_str())
}

/// Whether this is a town of 200 000 people or more, in one of the languages
/// of our users.
pub(crate) fn is_large_town(value: &str) -> bool {
    let value = value.to_lowercase();
    TOWNS.contains(value.trim_matches(|c: char| !c.is_alphanumeric()))
}

/// Whether a place is a region, or has a hundred thousand people: its name says
/// little when it stands alone.
pub(crate) fn is_town(value: &str) -> bool {
    let lower = value.to_lowercase();
    let name = lower.trim_matches(|c: char| !c.is_alphanumeric());
    is_large_town(value) || SMALLER.contains(name) || REGIONS.contains(name)
}

/// Whether the maps of every traveller show the place. Many are also the name
/// of somebody: only a text that names nobody may be read so.
pub(crate) fn is_on_the_map(value: &str) -> bool {
    let lower = value.to_lowercase().replace('’', "'");
    let name = lower.trim_matches(|c: char| !c.is_alphanumeric());
    is_town(value) || PLACES.contains(name)
}

/// Whether everybody knows the company or the thing that has this name.
pub(crate) fn is_public_name(lower: &str) -> bool {
    PUBLIC.contains(lower)
}

pub(crate) fn is_public_person(value: &str) -> bool {
    PEOPLE.contains(value.to_lowercase().replace('’', "'").as_str())
}

/// "Maupassant", "Badinter": the surname of a public figure, carried by few
/// enough people of today to be in no list of surnames.
pub(crate) fn is_public_surname(value: &str) -> bool {
    static SURNAMES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
        PEOPLE
            .iter()
            .filter_map(|name| name.rsplit([' ', '-']).next())
            .filter(|name| name.len() >= 5 && !is_family(name) && !is_given(name))
            .collect()
    });
    SURNAMES.contains(value.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_many_countries_are_known() {
        for name in [
            "Siobhán",
            "Ngozi",
            "Katarzyna",
            "José",
            "Jean-Baptiste",
            "Priya",
            "Søren",
        ] {
            assert!(is_given(name), "{name}");
        }
        for name in ["Nguyen", "Kowalski", "García", "Okafor", "Müller"] {
            assert!(is_family(name), "{name}");
        }
        assert!(!is_given("invoice") && !is_family("database"));
    }

    #[test]
    fn large_towns_are_known_in_several_languages() {
        for town in ["London", "Londres", "Barcelone", "Yokohama", "Lyon", "Wien"] {
            assert!(is_large_town(town), "{town}");
        }
        assert!(!is_large_town("Ludlow"));
    }
}
