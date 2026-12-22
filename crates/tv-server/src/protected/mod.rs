//! Lists of terms to protect: what an administrator imports, and what the
//! directory knows. A term masks every text that holds it, so those that
//! ordinary sentences hold are set aside before they do harm.

pub mod directory;
mod lexicon;
mod table;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::Serialize;

pub use self::lexicon::{folded, Danger, Lexicon};
use crate::store::ListTerms;
use crate::veil::label;

/// Terms of one list.
pub const MAX_TERMS: usize = 100_000;
/// Shown of what was set aside. The rest is counted.
const SHOWN: usize = 500;

/// Legal forms that people leave out when they write.
const LEGAL_FORMS: &[&str] = &[
    "sas",
    "sasu",
    "sarl",
    "eurl",
    "sa",
    "sci",
    "snc",
    "scop",
    "selarl",
    "gie",
    "gmbh",
    "ag",
    "kg",
    "ltd",
    "limited",
    "llc",
    "llp",
    "plc",
    "inc",
    "corp",
    "corporation",
    "bv",
    "nv",
    "srl",
    "spa",
    "sl",
    "ab",
    "oy",
    "as",
    "aps",
];

/// A term that is left out unless the administrator insists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetAside {
    pub term: String,
    pub reason: Danger,
}

/// What a list would protect.
#[derive(Debug, Default, Serialize)]
pub struct Preview {
    pub terms: usize,
    /// Number of terms of each category.
    pub categories: BTreeMap<String, usize>,
    pub duplicates: usize,
    /// Names without their legal form, added to the terms.
    pub short_forms: usize,
    pub set_aside: Vec<SetAside>,
    pub set_aside_count: usize,
    /// Columns of the file that are not used.
    pub ignored_columns: usize,
    /// The first terms, to check that the right column was read.
    pub examples: Vec<String>,
}

/// Reads a pasted text or a CSV file. `category` is that of the terms without
/// one, and `kept` the dangerous terms that the administrator wants.
pub fn read(text: &str, category: &str, kept: &HashSet<String>) -> (ListTerms, Preview) {
    let table = table::read(text);
    let lexicon = Lexicon::load();
    let mut list = Collector::default();
    list.preview.ignored_columns = table.ignored_columns;
    for row in table.rows {
        let own = row.category.as_deref().unwrap_or(category);
        let category = label(own).as_str().to_owned();
        // Only the first writing of a person counts as a line.
        let mut first = true;
        for name in row.names {
            let term = cleaned(&name);
            if term.is_empty() {
                continue;
            }
            list.add(&lexicon, &category, &term, kept, first);
            first = false;
            if let Some(short) = without_legal_form(&term) {
                let added = list.add(&lexicon, &category, &short, kept, false);
                list.preview.short_forms += usize::from(added);
            }
        }
    }
    list.finish()
}

#[derive(Default)]
struct Collector {
    terms: ListTerms,
    seen: HashSet<String>,
    preview: Preview,
}

impl Collector {
    /// Returns whether the term is new and protected.
    fn add(
        &mut self,
        lexicon: &Lexicon,
        category: &str,
        term: &str,
        kept: &HashSet<String>,
        counted: bool,
    ) -> bool {
        let folded = folded(term);
        let danger = lexicon.danger(term, &folded);
        // Two terms for "Zyntéa" and "Zyntea": the engine tells them apart.
        if !self.seen.insert(term.to_lowercase()) {
            self.preview.duplicates += usize::from(counted);
            return false;
        }
        if let Some(reason) = danger {
            // Nothing can be searched with these.
            let never = matches!(reason, Danger::TooLong | Danger::Empty);
            if never || !kept.contains(term) {
                self.preview.set_aside_count += 1;
                // A long one would fill the page.
                let term = term.chars().take(200).collect();
                self.preview.set_aside.push(SetAside { term, reason });
                return false;
            }
        }
        if self.preview.examples.len() < 5 {
            self.preview.examples.push(term.to_owned());
        }
        self.preview.terms += 1;
        let count = self.preview.categories.entry(category.to_owned());
        *count.or_default() += 1;
        let terms = self.terms.entry(category.to_owned()).or_default();
        terms.push(term.to_owned());
        true
    }

    fn finish(mut self) -> (ListTerms, Preview) {
        // Those that may be a real name first: they are the ones to look at.
        self.preview
            .set_aside
            .sort_by_key(|aside| match aside.reason {
                Danger::CommonWord | Danger::FirstName | Danger::Place => 0,
                Danger::Technical | Danger::PublicDomain => 1,
                _ => 2,
            });
        self.preview.set_aside.truncate(SHOWN);
        (self.terms, self.preview)
    }
}

/// A term as it is searched: one line, no invisible character, and the name
/// of the site for an address.
fn cleaned(text: &str) -> String {
    let visible: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}' | '\u{2060}'))
        .collect();
    let words: Vec<&str> = visible.split_whitespace().collect();
    let line = words.join(" ");
    let around = ['"', '«', '»', '“', '”', ' ', ',', ';'];
    let line = line.trim_matches(around);
    site(line).unwrap_or(line).to_owned()
}

/// `novalys.example` for `https://www.novalys.example/contact`.
fn site(line: &str) -> Option<&str> {
    if line.contains(' ') {
        return None;
    }
    let (scheme, rest) = line.split_once("://").unwrap_or(("", line));
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.split(':').next()?;
    let bare = host.strip_prefix("www.").unwrap_or(host);
    let is_address = !scheme.is_empty() || bare.len() < host.len();
    (is_address && bare.contains('.') && !bare.contains('@')).then_some(bare)
}

fn without_legal_form(term: &str) -> Option<String> {
    let mut words: Vec<&str> = term.split(' ').collect();
    let is_form = |word: &&str| {
        let word: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
        LEGAL_FORMS.contains(&word.to_lowercase().as_str())
    };
    let count = words.len();
    // "SARL Batirec" and "Batirec SARL", never a name that is only a form.
    if words.len() > 1 && words.last().is_some_and(is_form) {
        words.pop();
    }
    if words.len() > 1 && words.first().is_some_and(is_form) {
        words.remove(0);
    }
    let short = words.join(" ");
    let short = short.trim_end_matches([',', '.', ' ']);
    (words.len() < count && !short.is_empty()).then(|| short.to_owned())
}

/// Both orders of a name: directories and spreadsheets use one, sentences the
/// other.
fn both_orders(given: &str, family: &str) -> Vec<String> {
    vec![format!("{given} {family}"), format!("{family} {given}")]
}

/// Keeps what is safe among the terms of a source that nobody looks at.
pub fn safe_only(lexicon: &Lexicon, terms: Vec<(&'static str, String)>) -> ListTerms {
    let mut sorted: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut count = 0;
    for (category, term) in terms {
        let term = cleaned(&term);
        let safe = lexicon.danger(&term, &folded(&term)).is_none();
        if safe && count < MAX_TERMS && seen.insert(term.to_lowercase()) {
            count += 1;
            sorted.entry(category.to_owned()).or_default().insert(term);
        }
    }
    sorted
        .into_iter()
        .map(|(category, terms)| (category, terms.into_iter().collect()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import(text: &str) -> (ListTerms, Preview) {
        read(text, "client", &HashSet::new())
    }

    fn reasons(preview: &Preview) -> Vec<(&str, Danger)> {
        let aside = preview.set_aside.iter();
        aside.map(|one| (one.term.as_str(), one.reason)).collect()
    }

    #[test]
    fn one_name_a_line_is_enough() {
        let (terms, preview) =
            import("Novalys\r\n\r\n  Batirec   Ouest \nNOVALYS\nnovalys\nKervoal, Zyntéa & Fils\n");
        assert_eq!(
            terms["CLIENT"],
            ["Novalys", "Batirec Ouest", "Kervoal, Zyntéa & Fils"]
        );
        assert_eq!((preview.terms, preview.duplicates), (3, 2));
        assert!(preview.set_aside.is_empty());
        let (terms, preview) = import("Zyntéa\nzyntea\nZYNTÉA");
        assert_eq!(terms["CLIENT"], ["Zyntéa", "zyntea"]);
        assert_eq!(preview.duplicates, 1);
    }

    #[test]
    fn a_spreadsheet_with_categories_is_read_by_its_header() {
        let text = "\u{feff}Code;Raison sociale;Type\n\
                    001;\"Kervoal; Frères\";client\n\
                    002;Projet Astrolabe-9;projet\n\
                    003;Zyntéa;\n";
        let (terms, preview) = import(text);
        assert_eq!(terms["CLIENT"], ["Kervoal; Frères", "Zyntéa"]);
        assert_eq!(terms["PROJET"], ["Projet Astrolabe-9"]);
        assert_eq!(preview.ignored_columns, 1);
        assert_eq!(preview.categories["CLIENT"], 2);
    }

    #[test]
    fn a_second_column_is_a_category_only_when_it_repeats() {
        let (terms, _) =
            import("Novalys,société\nBatirec,société\nAstrolabe-9,projet\nKervoal,projet\n");
        assert_eq!(terms["SOCIETE"], ["Novalys", "Batirec"]);
        assert_eq!(terms["PROJET"], ["Astrolabe-9", "Kervoal"]);
        let (terms, preview) = import("Novalys,12 rue A\nBatirec,3 rue B\nKervoal,8 rue C\n");
        assert_eq!(terms["CLIENT"].len(), 3);
        assert_eq!(preview.ignored_columns, 1);
    }

    #[test]
    fn dangerous_terms_are_set_aside_with_the_reason() {
        let text = "Orange\nLa Poste\nPierre\nCarla\nLyon\nAB\n2024\ngithub.com\nNovalys";
        let (terms, preview) = import(text);
        assert_eq!(terms["CLIENT"], ["Novalys"]);
        let found = reasons(&preview);
        for (term, reason) in [
            ("Orange", Danger::CommonWord),
            ("La Poste", Danger::CommonWord),
            ("Pierre", Danger::FirstName),
            ("Carla", Danger::FirstName),
            ("Lyon", Danger::Place),
            ("AB", Danger::TooShort),
            ("2024", Danger::Number),
            ("github.com", Danger::PublicDomain),
        ] {
            assert!(found.contains(&(term, reason)), "{term}: {found:?}");
        }
        assert_eq!(preview.set_aside_count, 8);

        // The administrator decides.
        let kept = HashSet::from(["Orange".to_owned()]);
        let (terms, preview) = read(text, "client", &kept);
        assert_eq!(terms["CLIENT"], ["Orange", "Novalys"]);
        assert_eq!(preview.set_aside_count, 7);
    }

    #[test]
    fn legal_forms_and_addresses_are_not_needed_to_find_a_client() {
        let (terms, preview) = import(
            "Novalys SAS\nSARL Batirec\nOrange SA\nhttps://www.zyntea.example/contact?a=b\n\
             Kervoal Holding, Inc.",
        );
        let clients = &terms["CLIENT"];
        for term in [
            "Novalys SAS",
            "Novalys",
            "Batirec",
            "Orange SA",
            "zyntea.example",
            "Kervoal Holding",
        ] {
            assert!(
                clients.iter().any(|known| known == term),
                "{term}: {clients:?}"
            );
        }
        assert_eq!(preview.short_forms, 3);
        assert_eq!(reasons(&preview), [("Orange", Danger::CommonWord)]);
    }

    #[test]
    fn people_are_found_in_both_orders_and_never_by_their_first_name() {
        let (terms, _) = import("Nom;Prénom\nMartin;Pierre\nDumont;Carla\n");
        assert_eq!(
            terms["CLIENT"],
            [
                "Pierre Martin",
                "Martin Pierre",
                "Carla Dumont",
                "Dumont Carla"
            ]
        );
    }

    /// The mark of the regular expressions starts with an invisible character.
    #[test]
    fn a_list_cannot_bring_a_regular_expression() {
        let (terms, _) = import("\u{0}pattern:.*\nNovalys");
        assert!(terms["CLIENT"].iter().all(|term| !term.contains('\0')));
    }

    #[test]
    fn a_long_list_is_read_whole() {
        let line = |n| format!("Zyntea{n:05} SAS;client\n");
        let text: String = (0..50_000).map(line).collect();
        let (_, preview) = import(&text);
        assert_eq!((preview.terms, preview.short_forms), (100_000, 50_000));
    }
}
