//! Values given as the answer to a question: `the code?` and, on the same
//! line or in one of the next turns, `2080B`.
//!
//! The question tells what the value is, the answer only has to have the
//! shape of it. A question that does not ask for the value itself ("how long
//! is the code?") is left alone.

use std::ops::Range;

use crate::pattern::Regex;

use crate::context::{is_word_and_number, passphrase, SENTENCE_WORDS};
use crate::handles::is_unknown_account;
use crate::plausible::{
    is_numbered_phrase, is_reference, is_strong_password, looks_like_password, TECHNICAL,
};
use crate::scan::COMMON_PASSWORD;
use crate::words::is_ordinary;

/// What a question asks for.
#[derive(Clone, Copy, PartialEq)]
enum Topic {
    BirthDate,
    PostalCode,
    /// A password, or the account that goes with it.
    Password,
    Login,
    Code,
    Number(&'static str),
    Phone,
    Name,
    City,
}

/// Topics from the most precise to the least: the first one found is kept.
const TOPICS: &[(Topic, &str)] = &[
    (
        Topic::BirthDate,
        r"dates? (?:de|of) (?:naissance|birth)|birth ?da(?:y|te)|\bdob\b|\bddn\b|anniversaire|(?:when|what day|what year).{0,24}\bborn|quand.{0,20}\bn[ée]e?\b|n[ée]e? (?:quand|le combien)|fecha de nacimiento|geburtsdatum|geboortedatum|data di nascita|data de nascimento",
    ),
    (
        Topic::PostalCode,
        r"code postal|post ?code|postal code|\bzip\b|\bplz\b|postleitzahl",
    ),
    (
        Topic::Code,
        r"\b(?:last|first|derniers?|premiers?) (?:four|three|six|4|3|6|quatre|trois)\b|\b(?:4|6|quatre|six) (?:derniers|premiers)\b",
    ),
    (
        Topic::Number("NATIONAL_ID"),
        r"num[ée]ro (?:de |d')?(?:s[ée]cu|fiscal|passeport|carte d'identit|permis|national)|s[ée]curit[ée] sociale|\bs[ée]cu\b|\bnir\b|social security|\bssn\b|passe?port|carte d'identit|\bid (?:number|card)|national (?:id|insurance)|permis de conduire|driv(?:er'?s?|ing) licen[cs]e|\bnhs\b|tax (?:id|number)|\b(?:bsn|dni|nie|pesel|cpf|avs|ahv|niss|curp)\b",
    ),
    (
        Topic::Number("CREDIT_CARD"),
        r"num[ée]ro de (?:la |ta |votre )?(?:carte(?: bancaire| bleue)?|cb)\b|card number|credit card|\bcv[vc]2?\b|cryptogramme",
    ),
    (
        Topic::Number("BANK_ACCOUNT"),
        r"\biban\b|\brib\b|num[ée]ro de compte|account number|routing number|sort code",
    ),
    (
        Topic::Number("CUSTOMER_REF"),
        r"(?:num[ée]ro|n°|r[ée]f[ée]rence) (?:de |d'|du |client)?(?:contrat|badge|client|adh[ée]rent|soci[ée]taire|dossier|police|allocataire|abonn[ée]|patient)?\b|(?:policy|contract|customer|member(?:ship)?|patient|claim|case|badge|employee|staff|subscriber) (?:number|no\b|id\b|ref|#)|\bmatricule\b",
    ),
    (
        Topic::Phone,
        r"t[ée]l[ée]phone|tel[ée]fon|m[óo]vil|handynummer|cellulare|\bt[ée]l\b|phone|\bportable\b|\bgsm\b|whatsapp|(?:ton|votre|your|son|his|her) (?:num[ée]ro|number|num|mobile|cell)\b|(?:joindre|reach|call) (?:you|te|vous)",
    ),
    (
        Topic::Password,
        r"question secr[èe]te|(?:security|secret) (?:question|answer)|pass ?(?:word|phrase|wd)|\bmdp\b|mots? de passe|\bpwd\b|kennwort|passwort|contrase[ñn]a|wachtwoord|\bsenha\b|(?:cl[ée]|key|code|pass).{0,12}wi-?fi|wi-?fi (?:key|code|pass)",
    ),
    (
        Topic::Code,
        r"\bcodes?\b|\bpin\b|digicode|passcode|\botp\b|combinaison|combination|\bcombo\b|\balarme?\b|\binterphone\b|\bcadenas\b|\bpadlock\b|\bkey ?pad\b|\bschl[üu]ssel\b|\bcodice\b|c[óo]digo",
    ),
    (
        Topic::Login,
        r"\blog-?in\b|identifiant|user ?name|nom d'utilisateur|nom de compte|account name|\bpseudo\b|\bhandle\b|credentials?|\bcreds\b",
    ),
    (
        Topic::Name,
        r"nom de (?:famille|jeune fille|naissance)|maiden name|surname|(?:last|first|full|family|given|legal) name|pr[ée]nom|(?:votre|ton|son|leur) nom\b|nom (?:complet|et pr[ée]nom)|(?:your|his|her|their|'s|s') (?:\w+ )?name\b|(?:t'appelles|vous appelez|s'appelle|tu t'appelle)|who (?:are you|am i (?:talking|speaking))|qui [êe]tes-vous|\bnom du (?:patient|client|titulaire|salari[ée]|locataire|m[ée]decin)",
    ),
    (
        Topic::City,
        r"(?:quelle|which|what) (?:ville|city|town)|(?:ville|city|town|lieu|place) (?:de|of) (?:naissance|birth|r[ée]sidence)|(?:o[ùu]|where).{0,16}(?:habite|\bliv(?:e|ing)\b|\bvis\b|\bviv|\bn[ée]e?\b|\bborn\b)",
    ),
];

/// Codes and numbers that identify nobody.
const PUBLIC_CODE: &str = r"(?i)(?:error|status|exit|return|response|country|area|source|review|discount|promo|qr|bar|http|color|colou?r|product|state|iso|morse|zip|dial(?:ling)?|clean|dress|civil|penal|language) ?codes?|codes? (?:editor|base|block|snippet|example|style|coverage|quality|generat\w*)|codes? (?:(?:de la |de |of )?(?:couleur|colou?r)|(?:for|of|pour|de) (?:this|these|cet(?:te)?|ce)\b|d'erreur|erreur|http|retour|de retour|de sortie|couleur|source|promo|pays|iso|review|barre|qr|civil|p[ée]nal|du travail|de statut)";

/// Numbered things that belong to nobody.
const PUBLIC_NUMBER: &str = r"(?i)\b(?:version|port|issue|ticket|pull request|\bpr\b|ligne|line|page|build|commit|suivi|tracking|commande|order|facture|invoice|chapitre|salle|room|serial|s[ée]rie)\b";

/// Questions about the thing, not asking for it.
const ABOUT: &str = r"(?i)^(?:how|why|where (?:did|do|is|are|can|should)|is|are|was|were|did|does|do i|do we|has|have|should|must|which format|what (?:is|are) an? |what does|what format|comment (?:choisir|changer|faire|r[ée]initialiser|g[ée]n[ée]rer|cr[ée]er|stocker|modifier|r[ée]cup[ée]rer|utiliser|on |je )|pourquoi|o[ùu] (?:est|sont|se|puis|trouver|as|avez|ranger|mettre)|combien|est-ce|faut-il|doit-on|a-t-|as-tu (?:chang|modif)|tu as (?:chang|modif)|c'est quoi un|qu'est-ce qu|quelle? (?:est la|longueur|format|taille|type)(?: longueur| format| taille| dur[ée]e)?\b.{0,12}(?:longueur|format|taille|dur[ée]e))";

/// "How are you, and what's your number?"
const ASKED_TOO: &str = r"(?i)(?:\b(?:et|and|also|aussi)\b|,).{0,12}(?:c'est quoi|quel(?:le)? est|what(?:'s| is)|give me|donne)";

/// A request without a question mark, whose answer comes on another line.
const REQUEST: &str = r"(?i)\b(?:enter|type|provide|tell me|give me|send me|confirm|share|saisi(?:r|s|ssez)|entre[zr]|tape[zr]|donne[zr]?(?:-moi)?|indique[zr]|renseigne[zr]|communique[zr]|pr[ée]cise[zr]|rappelle[zr]?-moi|envoie[zr]?|envoye[zr]|quel(?:le)? (?:est|[ée]tait)?|what(?:'?s| is| was)|(?:where|who)(?:'?s)|which (?:one|is)|(?:do |did )?(?:you|u|ya) (?:got|have|know|remember|get)|c'est quoi|s'il (?:vous|te) pla[iî]t|svp|stp|please|pls|plz|any(?:one|body) (?:has|got|have|knows?|remembers?)|someone (?:has|got|knows?)|quelqu'un (?:a|conna[iî]t|sait)|thx|merci de|remind me|il me (?:faut|faudrait)|besoin d(?:e|')|(?:i|we|i'll|we'll|will) need|(?:may|can|could) i (?:have|get|take)|puis-je avoir|could you|can you|peux-tu|pouvez-vous|tu peux)\b";

/// Who speaks and when, quotation marks and bullets of a chat line.
const SPEAKER: &str = r"^[ \t]*(?:(?:>|[-*•]|[QRA][.)])[ \t]+)*(?:(?:\[[^\]\n]{1,24}\]|\(?\d{1,2}[:h]\d{2}(?::\d{2})?\)?)[ \t]*)?(?:<[^>\n]{1,32}>[ \t]*|(?:\*\*)?[\p{L}\p{N}_.@()' -]{1,32}(?:\*\*)?[ \t]*(?:[\[(][^\])\n]{1,16}[\])])?[ \t]*:(?:\*\*)?(?:[ \t]+|$))?";

/// Words that come before the value in an answer.
const OPENING: &str = r"(?i)^(?:(?:oui|non|no|nope|nan|ouais|s[íi]|es|el|è|il|ist|das|mi|mein|pas de souci|no problem|yes|yeah|yep|sure|ok(?:ay)?|alors|euh|bah|ben|well|so|hi|hello|bonjour|of course|bien s[ûu]r|certainly|right|donc|and|et|voici|voil[àa]|here (?:it is|you go)|c'est|it's|its|it is|it was|this is|that's|je suis|je m'appelle|i am|i'm|my name is|name is|i live in|j'habite|moi|le|la|les|the|mon|ma|my|un|une|à|a|in|en|at|on|est|is|num[ée]ro|number|no\.|n°|code|toujours|still|normalement|essaie|try|chang(?:ed|[ée]e?)|modifi[ée]e?|new one|le nouveau|la nouvelle|maintenant|now|probably|maybe|sans doute)(?:[ \t,.:;!]+|$)|l')*";

/// A question about what was asked just before.
const AGAIN: &str = r"(?i)^(?:(?:et|and|und|y|e) (?:celui|celle|ceux|the one|pour|for|the|le|la|that of)(?-u:\b)|(?:et |and |so |donc )?(?:is it|it's|its|c'est|ça a|[çc]a|il a|elle a|est-ce|same|still|toujours|encore|pareil|le m[êe]me|la m[êe]me|noch|sigue|has it|did it|did they)(?-u:\b)[^\n]*(?-u:\b)(?:still|same|toujours|encore|chang\w*|pareil|m[êe]me|noch|mismo|sigue)(?-u:\b))";

const DATE: &str = r"(?i)\b(?:\d{4}[-/. ]\d{1,2}[-/. ]\d{1,2}|\d{1,2}[-/. ]\d{1,2}[-/. ]\d{2,4}|\d{1,2}(?:er|st|nd|rd|th|\.)?[ -](?:de |of )?\p{L}{3,10}\.?,?[ -](?:de |of )?\d{2,4}|\p{L}{3,10}\.? (?:the )?\d{1,2}(?:st|nd|rd|th)?,? \d{4}|\d{8})\b";

const NUMBER: &str =
    r"\b(?:[A-Z]{1,6}[ .-]?)?[A-Z0-9]*\d[A-Z0-9]*(?:[ ./-][A-Z0-9]*\d[A-Z0-9]*){0,9}\b";

/// What a counted number is followed by: "4500 lines".
pub(crate) const COUNTED: &[&str] = &[
    "lines",
    "lignes",
    "characters",
    "caractères",
    "chars",
    "digits",
    "chiffres",
    "bytes",
    "octets",
    "bits",
    "minutes",
    "min",
    "seconds",
    "secondes",
    "hours",
    "heures",
    "jours",
    "days",
    "comments",
    "commentaires",
    "users",
    "utilisateurs",
    "people",
    "personnes",
    "fois",
    "times",
    "euros",
    "eur",
    "dollars",
    "ms",
    "kb",
    "mb",
    "gb",
    "ko",
    "mo",
    "go",
    "files",
    "fichiers",
    "tests",
];

/// Words before a number that points somewhere: "line 4500".
#[rustfmt::skip]
const PLACES_OF_NUMBERS: &[&str] = &[
    "line", "ligne", "lines", "lignes", "page", "port", "version", "step", "étape", "chapter", "chapitre", "section", "article", "issue",
    "ticket", "build", "commit", "room", "salle", "http", "error", "erreur", "since", "depuis", "rfc", "iso",
];

/// Words that answer a question without giving the value.
const EVASIONS: &[&str] = &[
    "oui",
    "non",
    "yes",
    "no",
    "nope",
    "yep",
    "ok",
    "okay",
    "merci",
    "thanks",
    "thank",
    "sorry",
    "désolé",
    "pardon",
    "aucun",
    "aucune",
    "none",
    "nothing",
    "rien",
    "unknown",
    "inconnu",
    "private",
    "privé",
    "confidentiel",
    "confidential",
    "secret",
    "later",
    "demain",
    "hier",
    "done",
    "fait",
    "expired",
    "expiré",
    "idk",
    "dunno",
    "celui",
    "bitwarden",
    "keepass",
    "vaultwarden",
    "lastpass",
    "dashlane",
    "vault",
    "maybe",
    "peut",
    "exact",
    "correct",
    "parfait",
    "évidemment",
    "pareil",
    "idem",
    "same",
    "default",
    "défaut",
    "attends",
    "wait",
    "quoi",
    "what",
    "lequel",
    "laquelle",
    "which",
    "perdu",
    "lost",
    "oublié",
    "forgotten",
    "facultatif",
    "optional",
    "obligatoire",
    "required",
];

/// Turns read after a question, for values that are recognisable.
const TURNS: usize = 3;
/// A value is given early in an answer. Further it is told about.
const EARLY: usize = 90;

/// Beginning of a turn in which the answer to the previous one is read.
const ANSWER: usize = 600;

pub(crate) struct Dialogue {
    topics: Vec<(Topic, Regex)>,
    public_code: Regex,
    public_number: Regex,
    about: Regex,
    asked_too: Regex,
    request: Regex,
    time: Regex,
    speaker: Regex,
    again: Regex,
    opening: Regex,
    date: Regex,
    number: Regex,
}

impl Dialogue {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        Ok(Self {
            topics: TOPICS
                .iter()
                .map(|(topic, words)| Ok((*topic, Regex::new(&format!("(?i){words}"))?)))
                .collect::<Result<_, crate::pattern::Error>>()?,
            public_code: Regex::new(PUBLIC_CODE)?,
            public_number: Regex::new(PUBLIC_NUMBER)?,
            about: Regex::new(ABOUT)?,
            asked_too: Regex::new(ASKED_TOO)?,
            request: Regex::new(REQUEST)?,
            time: Regex::new(r"(?i)^\s*[\[(]?\d{1,2}[:h]\d{2}(?::\d{2})?(?: ?[ap]m)?[\])]?$")?,
            speaker: Regex::new(SPEAKER)?,
            opening: Regex::new(OPENING)?,
            again: Regex::new(AGAIN)?,
            date: Regex::new(DATE)?,
            number: Regex::new(NUMBER)?,
        })
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>, &'static str)) {
        let mut at = 0;
        // "what's the combo?", then "is it still 1937?"
        let mut before: Option<(Topic, usize)> = None;
        for (number, line) in text.split_inclusive('\n').enumerate() {
            let start = at;
            at += line.len();
            for (question, after) in questions(line) {
                let asked = self.topic(&line[question.clone()]);
                let again = || {
                    let (topic, _) = before.filter(|(_, at)| number - at <= TURNS)?;
                    let said = self.said(&line[question.clone()]);
                    let more = said.len() <= 80 && self.again.is_match(said);
                    more.then_some((topic, false))
                };
                if let Some((topic, about)) = asked.or_else(again) {
                    before = Some((topic, number));
                    self.answers(text, start + after, at, topic, about, &mut found);
                }
            }
            let spoken = line.trim_end();
            // "Q. Birthdate" then "A. 11 May 1968"
            let form = ["Q.", "Q:", "Q)"].iter().any(|q| spoken.starts_with(q));
            let asked = form
                || spoken.len() <= 80 && spoken.ends_with(['#', '°'])
                || spoken.len() <= 160 && self.request.is_match(spoken);
            if !spoken.ends_with('?') && asked {
                if let Some((topic, false)) = self.topic(spoken) {
                    self.answers(text, at, at, topic, false, &mut found);
                }
            }
        }
    }

    /// Values of `text`, given the turn before it.
    pub(crate) fn find_answer(
        &self,
        previous: &str,
        text: &str,
        mut found: impl FnMut(Range<usize>, &'static str),
    ) {
        let mut end = text.len().min(ANSWER);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let asks = previous.contains('?') || self.request.is_match(previous);
        for line in previous.lines() {
            let line = line.trim();
            let item = asks && line.starts_with(['-', '*', '•']) && line.len() <= 80;
            let sentences = sentences(line);
            let last = sentences.len().saturating_sub(1);
            for (i, sentence) in sentences.into_iter().enumerate() {
                let asked = sentence.ends_with('?') || self.request.is_match(sentence);
                if !asked && !(item && i == last) {
                    continue;
                }
                let question = sentence.trim_end_matches(['.', '!', ':', '?', ' ', '*']);
                let joined = format!("{question} ?\n{}", &text[..end]);
                let start = joined.len() - end;
                self.find(&joined, |range, entity| {
                    if range.start >= start {
                        found(range.start - start..range.end - start, entity);
                    }
                });
            }
        }
    }

    /// What a question asks for, and whether it is only about it.
    fn topic(&self, question: &str) -> Option<(Topic, bool)> {
        let question = self.said(question);
        let (topic, _) = self
            .topics
            .iter()
            .find(|(_, words)| words.is_match(question))?;
        let about = self.about.is_match(question) && !self.asked_too.is_match(question);
        let public = match topic {
            Topic::Code => self.public_code.is_match(question),
            Topic::Number("CUSTOMER_REF") => self.public_number.is_match(question),
            _ => false,
        };
        (!public).then_some((*topic, about))
    }

    /// Whether a question about a phone is first about a code.
    fn code_first(&self, question: &str) -> bool {
        let words = self
            .topics
            .iter()
            .filter(|(topic, _)| *topic == Topic::Code);
        let codes = words.filter_map(|(_, words)| words.find(question));
        !self.public_code.is_match(question) && codes.count() > 0
    }

    /// A line without its speaker.
    fn said<'t>(&self, line: &'t str) -> &'t str {
        let speaker = self.speaker.find(line).map_or(0, |m| m.end());
        line[speaker..].trim_start()
    }

    /// Reads the rest of the line of the question, then the turns below it.
    fn answers(
        &self,
        text: &str,
        same_line: usize,
        next_line: usize,
        topic: Topic,
        about: bool,
        found: &mut impl FnMut(Range<usize>, &'static str),
    ) {
        let rest = text.get(same_line..next_line).unwrap_or_default();
        let below = text[next_line..].split_inclusive('\n');
        let turns = std::iter::once(rest)
            .chain(below.take(4 * TURNS))
            .map(|line| line.trim_end())
            .filter(|line| line.contains(char::is_alphanumeric))
            .collect::<Vec<_>>();
        // "Inès", "10:42", then what she says: the first two are no answer.
        let is_time = |line: &&str| self.time.is_match(line);
        let turns = turns
            .iter()
            .enumerate()
            .filter(|(i, line)| !is_time(line) && !turns.get(i + 1).is_some_and(is_time))
            .map(|(_, line)| *line)
            .take(TURNS);
        for (turn, line) in turns.enumerate() {
            let line = line.trim_start_matches(['?', '!', '"', '»', '”', ' ']);
            let said = self.said(line);
            let said = said.trim_start_matches(['"', '«', '“', ' ', '>', '#', '-']);
            let opening = self.opening.find(said).map_or(0, |m| m.end());
            let answer = &said[opening..];
            let offset = answer.as_ptr() as usize - text.as_ptr() as usize;
            let mut end = answer.len().min(EARLY);
            while !answer.is_char_boundary(end) {
                end -= 1;
            }
            let mut values = self.values(topic, answer, &answer[..end], turn == 0, about);
            if values.is_empty() && topic == Topic::Phone {
                // "the code sent to your phone"
                let question = &text[..same_line];
                let question = &question[question.rfind('\n').map_or(0, |at| at + 1)..];
                let question = match question.is_empty() {
                    true => text[..next_line].trim_end().rsplit('\n').next(),
                    false => Some(question),
                };
                if question.is_some_and(|question| self.code_first(question)) {
                    values = self.values(Topic::Code, answer, &answer[..end], turn == 0, about);
                }
            }
            for (range, entity) in &values {
                found(offset + range.start..offset + range.end, entity);
            }
            if !values.is_empty() || line.ends_with('?') {
                return;
            }
        }
    }

    /// Values of an answer, whose beginning is `early`.
    fn values(
        &self,
        topic: Topic,
        answer: &str,
        early: &str,
        first: bool,
        about: bool,
    ) -> Vec<(Range<usize>, &'static str)> {
        let range = |part: &str| {
            let start = part.as_ptr() as usize - answer.as_ptr() as usize;
            start..start + part.len()
        };
        let secrets = |weak: bool| -> Vec<(Range<usize>, &'static str)> {
            tokens(early)
                .enumerate()
                .filter(|(i, token)| {
                    let shaped = is_strong_password(token)
                        || weak && (is_word_and_number(token) || is_numbered_phrase(token))
                        || weak && *i < 2 && looks_like_password(token);
                    shaped && !is_reference(token)
                })
                .map(|(_, token)| (range(token), "PASSWORD"))
                .collect()
        };
        match topic {
            Topic::BirthDate => {
                let dates = self.date.find_iter(early);
                dates.map(|m| (m.range(), "DATE_OF_BIRTH")).collect()
            }
            _ if about => match topic {
                Topic::Password | Topic::Login => secrets(false),
                _ => Vec::new(),
            },
            Topic::Number(entity) => self.numbers(early, 5, entity),
            Topic::Phone => self.numbers(early, 8, "PHONE_NUMBER"),
            Topic::PostalCode => {
                let first = self.numbers(early, 2, "LOCATION").into_iter().take(1);
                first
                    .filter(|(range, _)| (4..=8).contains(&range.len()))
                    .collect()
            }
            Topic::Code => {
                let codes = self.numbers(early, 3, "PASSWORD").into_iter();
                let mut codes: Vec<_> = codes
                    .filter(|(range, _)| {
                        let decimal = answer[range.clone()].contains('.');
                        (4..=14).contains(&range.len()) && !decimal
                    })
                    .collect();
                // "try Marmotte1999#" is an answer too.
                codes.extend(secrets(true));
                codes.dedup_by(|b, a| b.0.start < a.0.end);
                codes
            }
            Topic::Password | Topic::Login => {
                let mut values = secrets(true);
                if let (true, true) = (values.is_empty(), first) {
                    if let Some(phrase) = passphrase(answer, 0) {
                        return vec![(phrase, "PASSWORD")];
                    }
                    values.extend(
                        only_word(answer)
                            .filter(|_| topic == Topic::Password)
                            .map(|word| (range(word), COMMON_PASSWORD)),
                    );
                }
                if topic == Topic::Login && first {
                    let name = tokens(early).next().filter(|name| is_unknown_account(name));
                    values.extend(name.map(|name| (range(name), "SYSTEM_USER")));
                }
                values
            }
            Topic::Name | Topic::City if first => {
                let entity = match topic {
                    Topic::Name => "PERSON",
                    _ => "LOCATION",
                };
                proper_words(answer)
                    .map(|name| vec![(range(name), entity)])
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        }
    }

    /// Numbers of at least `least` digits that count nothing.
    fn numbers(
        &self,
        answer: &str,
        least: usize,
        entity: &'static str,
    ) -> Vec<(Range<usize>, &'static str)> {
        self.number
            .find_iter(answer)
            .filter(|m| {
                let digits = m.as_str().bytes().filter(u8::is_ascii_digit).count();
                let next = answer[m.end()..].trim_start();
                let next = next.split(|c: char| !c.is_alphabetic()).next();
                let counted =
                    next.is_some_and(|word| COUNTED.contains(&word.to_lowercase().as_str()));
                let joined = answer[m.end()..].starts_with(['_', '(', '%', '€', '$', '°']);
                let previous = answer[..m.start()].trim_end();
                let previous = previous.rsplit(|c: char| !c.is_alphabetic()).next();
                let located = previous
                    .is_some_and(|word| PLACES_OF_NUMBERS.contains(&word.to_lowercase().as_str()));
                digits >= least && !counted && !joined && !located
            })
            .map(|m| (m.range(), entity))
            .collect()
    }
}

/// The sentences of a line that end with a question mark, each with the
/// position where its answer can start.
fn questions(line: &str) -> Vec<(Range<usize>, usize)> {
    let mut questions = Vec::new();
    let mut start = 0;
    for (i, c) in line.char_indices() {
        let next = line[i + c.len_utf8()..].chars().next();
        let closes = next.is_none_or(|c| c.is_whitespace() || "\"'»)*?!".contains(c));
        match c {
            '?' if closes => {
                questions.push((start..i, i + 1));
                start = i + 1;
            }
            '.' | '!' if next == Some(' ') => start = i + 1,
            _ => {}
        }
    }
    questions
}

fn sentences(line: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut start = 0;
    for (i, _) in line.match_indices(['.', '!', '?']) {
        if line[i + 1..].starts_with(' ') {
            sentences.push(line[start..=i].trim());
            start = i + 1;
        }
    }
    sentences.push(line[start..].trim());
    sentences.retain(|sentence| !sentence.is_empty());
    sentences
}

/// Words of an answer, without the punctuation around them.
fn tokens(answer: &str) -> impl Iterator<Item = &str> {
    answer
        .split_whitespace()
        .map(|word| {
            word.trim_start_matches(['"', '\'', '`', '(', '«', '“', '*'])
                .trim_end_matches(['"', '\'', '`', ')', '»', '”', ',', ';', ':', '.'])
        })
        .filter(|word| word.contains(char::is_alphanumeric))
}

/// The word of an answer made of a single one: a password as plain as "tulip".
fn only_word(answer: &str) -> Option<&str> {
    let mut words = tokens(answer);
    let word = words.next().filter(|_| words.next().is_none())?;
    let lower = word.to_lowercase();
    let fits = word.chars().count() >= 4 && word.chars().all(char::is_alphanumeric);
    (fits
        && !EVASIONS.contains(&lower.as_str())
        && !SENTENCE_WORDS.contains(&lower.as_str())
        && !TECHNICAL.contains(&lower.as_str()))
    .then_some(word)
}

/// An answer of one to four words that are not all in the dictionary.
fn proper_words(answer: &str) -> Option<&str> {
    let end = answer
        .find(['.', ',', '!', '?', ';', '(', '\n'])
        .unwrap_or(answer.len());
    let name = answer[..end].trim();
    let words: Vec<&str> = name.split([' ', '-']).collect();
    let spelled = words.iter().all(|word| {
        let lower = word.to_lowercase();
        word.chars().all(|c| c.is_alphabetic() || "'’".contains(c))
            && !EVASIONS.contains(&lower.as_str())
            && !SENTENCE_WORDS.contains(&lower.as_str())
    });
    let unknown = words.iter().any(|word| {
        word.chars().count() >= 3
            && (word.starts_with(char::is_uppercase) || !is_ordinary(&word.to_lowercase()))
    });
    (words.len() <= 4 && spelled && unknown).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(String, &'static str)> {
        let mut values = Vec::new();
        Dialogue::new().unwrap().find(text, |range, entity| {
            values.push((text[range].to_owned(), entity));
        });
        values
    }

    #[test]
    fn answers_have_the_kind_of_their_question() {
        for (text, value, entity) in [
            (
                "date de naissance ? 20/11/2001",
                "20/11/2001",
                "DATE_OF_BIRTH",
            ),
            (
                "Bot: when were you born?\nMe: May 3rd, 1990",
                "May 3rd, 1990",
                "DATE_OF_BIRTH",
            ),
            (
                "[10:02] lea: le code du local ?\n[10:03] tom: 2080B mais bon",
                "2080B",
                "PASSWORD",
            ),
            ("Enter the code we sent you\n551 208", "551 208", "PASSWORD"),
            (
                "le mdp ?\nalors c'est grenouille",
                "grenouille",
                "COMMON_PASSWORD",
            ),
            (
                "What is your policy number?\n> sure, 88213407",
                "88213407",
                "CUSTOMER_REF",
            ),
            ("ton identifiant ?\nmbelkac77", "mbelkac77", "SYSTEM_USER"),
            (
                "quel est votre nom de famille ?\nbelkacem",
                "belkacem",
                "PERSON",
            ),
            ("which city do you live in?\nin leeds", "leeds", "LOCATION"),
            ("le code ?\nje cherche\ntrouvé, 6631C", "6631C", "PASSWORD"),
        ] {
            assert!(found(text).contains(&(value.to_owned(), entity)), "{text}");
        }
    }

    #[test]
    fn the_previous_turn_tells_what_an_answer_is() {
        let dialogue = Dialogue::new().unwrap();
        let answer = |previous: &str, text: &str| {
            let mut values = Vec::new();
            dialogue.find_answer(previous, text, |range, _| {
                values.push(text[range].to_owned());
            });
            values
        };
        for (previous, text, value) in [
            (
                "Quel est le mot de passe ?",
                "c'est Biscuit2002$",
                "Biscuit2002$",
            ),
            (
                "I can't log in. Could you give me the password for crm? I will retry then.",
                "tortue77",
                "tortue77",
            ),
            (
                "J'ai besoin de :\n- l'hôte\n- **le code du portail**",
                "2080B",
                "2080B",
            ),
            (
                "Please provide your date of birth.",
                "12/03/1984",
                "12/03/1984",
            ),
        ] {
            assert_eq!(answer(previous, text), [value], "{previous}");
        }
        for (previous, text) in [
            ("Quel est le code d'erreur ?", "5020"),
            (
                "I changed the password.",
                "ok merci, la version 2024 marche",
            ),
            ("The password is checked in login.rs.", "run cargo test"),
        ] {
            assert_eq!(answer(previous, text), Vec::<String>::new(), "{previous}");
        }
    }

    #[test]
    fn questions_about_things_give_nothing() {
        for text in [
            "What's the error code?\n5020",
            "How many lines of code?\n4500",
            "How long is the code?\n6 digits",
            "Is the password encrypted?\nYes, with bcrypt and 12 rounds",
            "Tu as changé le mot de passe ?\nOui, hier soir",
            "Where did you put the password?\nvault",
            "What is your name?\nI'd rather not say",
            "quelle ville choisir ?\nune ville calme",
            "What's the release date?\n12/03/2025",
            "Le code ?\n4500 lignes",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }
}
