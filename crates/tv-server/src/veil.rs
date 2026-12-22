//! What must be masked for a user: the detection engine, the terms of the
//! organisation, and the categories an administrator switched off.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use fancy_regex::{Regex, RegexBuilder};
use ring::digest;
use tv_core::{
    Anonymized, DetectOptions, Detected, Engine, EngineError, EntityType, Session, SessionError,
    Span,
};

use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use crate::store::{Result as DbResult, Store};

const DISABLED: &str = "disabled_entities";
/// Category of the terms added without a label.
pub const DEFAULT_LABEL: &str = "CUSTOM_TERM";
/// Keeps a hostile or clumsy pattern from blocking the server.
const BACKTRACK_LIMIT: usize = 200_000;

/// Categories that an administrator may switch off.
pub const CATEGORIES: &[&str] = &[
    "PERSON",
    "EMAIL_ADDRESS",
    "PHONE_NUMBER",
    "IP_ADDRESS",
    "MAC_ADDRESS",
    "HOSTNAME",
    "CUSTOMER_REF",
    "LOCATION",
    "ORGANIZATION",
    "IBAN_CODE",
    "CREDIT_CARD",
    "US_SSN",
    "LOG_IDENTITY",
    "API_SECRET",
    "PASSWORD",
    "PRIVATE_KEY",
    "TRANSACTION_AMOUNT",
    "SYSTEM_USER",
    "IP_INTERNAL",
    "FR_NIR",
    "LICENSE_PLATE",
    "NATIONAL_ID",
    "DATE_OF_BIRTH",
    "BANK_ACCOUNT",
    "COMPANY_ID",
    "COMMON_PASSWORD",
];

impl Store {
    /// What the administrator chose, or the categories that are off until he
    /// chooses.
    pub fn disabled_entities(&self) -> DbResult<BTreeSet<EntityType>> {
        let chosen = self.setting(DISABLED)?;
        Ok(chosen.unwrap_or_else(DetectOptions::off_by_default))
    }

    pub fn save_disabled_entities(&self, disabled: &BTreeSet<EntityType>) -> DbResult<()> {
        // Read again once it is written: a text masked in between with the
        // older choice was sent before this call ended.
        self.save_setting(DISABLED, disabled)?;
        self.rules.forget();
        Ok(())
    }
}

/// Compiles a term written as a regular expression. Case is ignored, like for
/// plain terms.
pub fn compile(pattern: &str) -> Result<Regex, Box<fancy_regex::Error>> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .map_err(Box::new)
}

/// Turns what a person typed into the visible part of a token.
pub fn label(text: &str) -> EntityType {
    let mut name: String = crate::protected::folded(text.trim())
        .to_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(40)
        .collect();
    name = name.trim_matches('_').to_owned();
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert_str(0, "TERM_");
    }
    let custom = || EntityType::new(DEFAULT_LABEL).unwrap_or_else(|_| EntityType::literal());
    EntityType::new(name)
        .ok()
        // Literal tokens have a meaning of their own in the core.
        .filter(|entity| *entity != EntityType::literal())
        .unwrap_or_else(custom)
}

/// Marks the custom terms that are regular expressions. Keeping them among the
/// detection options makes every cache of results notice a change.
const PATTERN: &str = "\u{0}pattern:";
/// Compiled patterns kept in memory.
const COMPILED: usize = 1024;

/// What is masked for somebody, ready to use for many texts.
pub struct Rules {
    pub options: DetectOptions,
    /// Digest of the options, for the keys of the caches: there may be tens of
    /// thousands of terms, and a message has many texts.
    digest: Digest,
}

impl Rules {
    pub fn new(options: DetectOptions) -> Arc<Self> {
        let digest = digest_of([format!("{options:?}")]);
        Arc::new(Self { options, digest })
    }

    /// Whether the same things are masked.
    pub fn same_as(&self, other: &Self) -> bool {
        self.digest == other.digest
    }
}

/// Terms kept in memory, all rules together.
const CACHED_TERMS: usize = 200_000;

/// Rules already read. The terms are sealed in the database: opening tens of
/// thousands of them for each message would be felt.
#[derive(Default)]
pub struct RulesCache {
    /// Counts the changes.
    version: AtomicU64,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    version: u64,
    rules: HashMap<String, Arc<Rules>>,
}

impl RulesCache {
    pub fn forget(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    /// The rules called `name`, or those that `read` gives.
    fn get(&self, name: &str, read: impl FnOnce() -> DbResult<Arc<Rules>>) -> DbResult<Arc<Rules>> {
        // Before reading: a change in between makes the result unused.
        let version = self.version.load(Ordering::SeqCst);
        {
            let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
            if known.version != version {
                *known = Known {
                    version,
                    rules: HashMap::new(),
                };
            }
            if let Some(rules) = known.rules.get(name) {
                return Ok(Arc::clone(rules));
            }
        }
        let rules = read()?;
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.version == version {
            // Those who declared nothing share the rules of everyone.
            let common = known.rules.get("").map(Arc::as_ptr);
            let weight = |rules: &Arc<Rules>| match common == Some(Arc::as_ptr(rules)) {
                true => 1,
                false => rules.options.custom_terms.len() + 100,
            };
            let held: usize = known.rules.values().map(weight).sum();
            if held + weight(&rules) > CACHED_TERMS {
                known.rules.clear();
            }
            known.rules.insert(name.to_owned(), Arc::clone(&rules));
        }
        Ok(rules)
    }
}

/// What is masked for everyone.
pub fn common_rules(store: &Store) -> DbResult<Arc<Rules>> {
    store.rules.get("", || {
        let mut options = DetectOptions {
            disabled: store.disabled_entities()?,
            ..DetectOptions::default()
        };
        let terms = &mut options.custom_terms;
        for list in store.listed_terms()? {
            for (category, listed) in list {
                let entity = label(&category);
                terms.extend(listed.into_iter().map(|term| (term, entity.clone())));
            }
        }
        // Chosen one by one: they win over a list.
        for term in store.common_terms()? {
            let entity = label(&term.label);
            terms.insert(written(term.is_regex, term.term), entity);
        }
        Ok(Rules::new(options))
    })
}

/// What is masked for a user, or for everyone when `username` is empty.
pub fn rules(store: &Store, username: &str) -> DbResult<Arc<Rules>> {
    with_own(store, &[username], false)
}

/// What is masked in a text that several people may read: the terms of the
/// organisation and those that only `people` declared. A token shows its
/// category, so the terms of one person get the same one as a term without a
/// label: nobody learns that a colleague protects a word.
pub fn joint_rules(store: &Store, people: &[&str]) -> DbResult<Arc<Rules>> {
    with_own(store, people, true)
}

fn with_own(store: &Store, people: &[&str], joint: bool) -> DbResult<Arc<Rules>> {
    let mut name = if joint { "joint" } else { "alone" }.to_owned();
    for person in people {
        name.push('\0');
        // As the database compares names: only A to Z ignore the case.
        name.push_str(&person.to_ascii_lowercase());
    }
    store.rules.get(&name, || {
        let mut own = Vec::new();
        for person in people {
            own.extend(store.own_terms(person)?);
        }
        let common = common_rules(store)?;
        // Most people have none: they share one copy.
        if own.is_empty() {
            return Ok(common);
        }
        let mut options = common.options.clone();
        for term in own {
            let written = written(term.is_regex, term.term);
            if joint {
                let hidden = || label(DEFAULT_LABEL);
                options.custom_terms.entry(written).or_insert_with(hidden);
            } else {
                options.custom_terms.insert(written, label(&term.label));
            }
        }
        Ok(Rules::new(options))
    })
}

/// A term as the detection options hold it.
fn written(is_regex: bool, term: String) -> String {
    if is_regex {
        format!("{PATTERN}{term}")
    } else {
        term
    }
}

/// Adds the regular expressions of the organisation to a detection engine.
pub struct PatternEngine {
    engine: Arc<dyn Engine>,
    compiled: Mutex<HashMap<String, Arc<Regex>>>,
}

impl PatternEngine {
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        Self {
            engine,
            compiled: Mutex::default(),
        }
    }

    fn compiled(&self, pattern: &str) -> Result<Arc<Regex>, EngineError> {
        let mut known = self.compiled.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(regex) = known.get(pattern) {
            return Ok(Arc::clone(regex));
        }
        let regex = compile(pattern)
            .map_err(|_| EngineError::Detection("a custom pattern is invalid".into()))?;
        let regex = Arc::new(regex);
        if known.len() >= COMPILED {
            known.clear();
        }
        known.insert(pattern.to_owned(), Arc::clone(&regex));
        Ok(regex)
    }
}

impl Engine for PatternEngine {
    fn version(&self) -> &str {
        self.engine.version()
    }

    fn detect(&self, text: &str, options: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        // The engine takes the patterns for words that no text holds: giving
        // it a copy without them would cost more for each text.
        let mut spans = self.engine.detect(text, options)?;
        // From the mark on: a term written before terms had to be on one
        // line can sort before it.
        let terms = options.custom_terms.iter();
        let patterns = terms.skip_while(|(term, _)| term.as_str() < PATTERN);
        for (pattern, entity) in patterns.take_while(|(term, _)| term.starts_with(PATTERN)) {
            let regex = self.compiled(&pattern[PATTERN.len()..])?;
            for found in regex.find_iter(text) {
                let found = found.map_err(|_| {
                    EngineError::Detection("a custom pattern is too complex for this text".into())
                })?;
                if !found.range().is_empty() {
                    spans.push(Span {
                        start: found.start(),
                        end: found.end(),
                        entity: entity.clone(),
                        score: 1.0,
                    });
                }
            }
        }
        Ok(spans)
    }
}

/// Texts with the sensitive ranges found in them, ready to be masked inside a
/// transaction.
pub struct Findings {
    texts: Vec<String>,
    spans: Vec<Arc<Vec<Span>>>,
    /// Only with the categories that are off: masking reads nothing else.
    options: DetectOptions,
}

impl Findings {
    /// One masked text for each text that was analysed, in order.
    pub fn mask(&self, session: &mut Session) -> Result<Vec<Anonymized>, SessionError> {
        let batch: Vec<Detected<'_>> = self
            .texts
            .iter()
            .zip(&self.spans)
            .map(|(text, spans)| Detected {
                text,
                spans: spans.to_vec(),
            })
            .collect();
        session.anonymize(&batch, &self.options)
    }

    /// The ranges that were found in each text, as the engine gave them.
    pub fn detected(&self) -> impl Iterator<Item = &[Span]> {
        self.spans.iter().map(|spans| spans.as_slice())
    }

    /// Masks the only text with a mapping of its own.
    pub fn mask_alone(&self, session: &mut Session) -> Result<Anonymized, SessionError> {
        self.mask(session)?.pop().ok_or(SessionError::InvalidSpan)
    }
}

type Digest = [u8; 32];

/// Remembers where sensitive values are in recent texts: a message is often
/// previewed and then sent, and editors send their whole history every time.
/// Holds positions and digests, never a text.
#[derive(Default)]
pub struct SpanCache(Mutex<Generations>);

#[derive(Default)]
struct Generations {
    recent: HashMap<Digest, Arc<Vec<Span>>>,
    older: HashMap<Digest, Arc<Vec<Span>>>,
}

const GENERATION: usize = 2048;

impl SpanCache {
    fn get(&self, key: &Digest) -> Option<Arc<Vec<Span>>> {
        let cache = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        cache.recent.get(key).or(cache.older.get(key)).cloned()
    }

    fn insert(&self, key: Digest, spans: Arc<Vec<Span>>) {
        let mut cache = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.recent.len() >= GENERATION {
            cache.older = std::mem::take(&mut cache.recent);
        }
        cache.recent.insert(key, spans);
    }
}

/// What the analysis of a text is remembered under.
fn span_key(engine: &dyn Engine, rules: &Rules, said: &Said) -> Digest {
    digest_of([
        engine.version().as_bytes(),
        &rules.digest,
        said.previous.as_bytes(),
        said.text.as_bytes(),
    ])
}

fn digest_of<P: AsRef<[u8]>>(parts: impl IntoIterator<Item = P>) -> Digest {
    let mut context = digest::Context::new(&digest::SHA256);
    for part in parts {
        let part = part.as_ref();
        context.update(&part.len().to_be_bytes());
        context.update(part);
    }
    let mut key = Digest::default();
    key.copy_from_slice(context.finish().as_ref());
    key
}

/// A text to analyse, with what was said just before it: "the password?"
/// tells what the answer is.
#[derive(Clone)]
pub(crate) struct Said {
    pub text: String,
    /// Empty when nothing is known. Never masked here: it is context only.
    previous: String,
    /// Not searched: the whole text is the name of somebody.
    is_name: bool,
}

impl Said {
    pub fn alone(text: String) -> Self {
        Self {
            text,
            previous: String::new(),
            is_name: false,
        }
    }

    /// The name of an author. It is masked whatever the engine thinks of it,
    /// and even where names of persons are not.
    pub fn name(name: String) -> Self {
        Self {
            is_name: true,
            ..Self::alone(name)
        }
    }

    /// Only the end of `previous` is kept.
    pub fn after(previous: &str, text: String) -> Self {
        Self {
            previous: DetectOptions::default().after(previous).previous_turn,
            ..Self::alone(text)
        }
    }

    /// The next message of a conversation, whose earlier ones are given with
    /// whether the user wrote them. It answers the last message of the other
    /// side, or goes on with what its author wrote since: a question may have
    /// got no reply.
    pub fn next<T: AsRef<str>>(past: &[(bool, T)], from_user: bool, text: String) -> Self {
        let author = |(user, _): &&(bool, T)| *user == from_user;
        let other = past.iter().rev().find(|message| !author(message));
        let since = past.iter().rev().take_while(author).take(SAME_AUTHOR);
        let mut previous = String::new();
        // What matters most goes last: the beginning is what gets cut.
        for (_, said) in since.chain(other) {
            previous.push_str(said.as_ref());
            previous.push('\n');
        }
        Self::after(&previous, text)
    }
}

fn whole_name(name: &str) -> Result<Span, EngineError> {
    let entity = EntityType::new("PERSON");
    Ok(Span {
        start: 0,
        end: name.len(),
        entity: entity.map_err(|error| EngineError::Detection(error.to_string()))?,
        score: 1.0,
    })
}

/// Messages without a reply that are read again with the next one.
const SAME_AUTHOR: usize = 3;

/// Stops an analysis when the one who asked for it is gone.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl ServerState {
    /// Looks for what is sensitive for a user.
    pub(crate) async fn find_sensitive(
        &self,
        username: &str,
        said: Vec<Said>,
    ) -> ApiResult<Findings> {
        let reader = username.to_owned();
        let options = self.run(move |store| rules(store, &reader)).await?;
        let said = said.into_iter();
        let said = said.map(|said| (said, Arc::clone(&options))).collect();
        self.find_with(username, said).await
    }

    /// A pass for the analysis of the texts that were never analysed with
    /// these rules. Waits in a blocking thread; [`Busy`](tv_core::Busy) when
    /// the server has too many large analyses already.
    async fn admit(
        &self,
        said: Vec<(Said, Arc<Rules>)>,
    ) -> ApiResult<(Vec<(Said, Arc<Rules>)>, tv_core::Pass)> {
        let state = self.clone();
        let (said, pass) = tokio::task::spawn_blocking(move || {
            let engine = state.engine();
            let new_bytes: usize = said
                .iter()
                .filter(|(said, rules)| {
                    !said.is_name
                        && state
                            .span_cache()
                            .get(&span_key(engine, rules, said))
                            .is_none()
                })
                .map(|(said, _)| said.text.len())
                .sum();
            let pass = state.admission().admit(new_bytes);
            (said, pass)
        })
        .await
        .map_err(|_| ApiError::from(EngineError::Detection("the engine crashed".into())))?;
        Ok((said, pass?))
    }

    /// Looks for sensitive values, with what must be masked in each text. An
    /// error means that nothing may be sent.
    ///
    /// When the request is dropped, the analysis stops before its next text.
    /// Until the current one ends, it keeps its place and its turn: requests
    /// that were given up never pile up.
    pub(crate) async fn find_with(
        &self,
        username: &str,
        said: Vec<(Said, Arc<Rules>)>,
    ) -> ApiResult<Findings> {
        let place = self.analysing().place(username).await;
        // Before the turn: a large analysis that waits for its pass holds no
        // turn of the light ones.
        let (said, pass) = self.admit(said).await?;
        let turn = self.analysing().turn(&place).await;
        let stop = Arc::new(AtomicBool::new(false));
        let _stop = StopOnDrop(Arc::clone(&stop));
        let state = self.clone();
        tokio::task::spawn_blocking(move || {
            let _held = (place, pass, turn);
            let engine = state.engine();
            let mut spans = Vec::with_capacity(said.len());
            // The rules of the last text, with what was said before the text:
            // a copy for each text would cost more than most analyses.
            let mut current: Option<(&Arc<Rules>, DetectOptions)> = None;
            for (said, rules) in &said {
                if stop.load(Ordering::Relaxed) {
                    return Err(EngineError::Detection("nobody waits any more".into()));
                }
                let text = &said.text;
                if said.is_name {
                    spans.push(Arc::new(vec![whole_name(text)?]));
                    continue;
                }
                let key = span_key(engine, rules, said);
                if let Some(known) = state.span_cache().get(&key) {
                    spans.push(known);
                    continue;
                }
                let (mut options, of) = match current.take() {
                    Some((of, options)) if Arc::ptr_eq(of, rules) => (options, of),
                    _ => (rules.options.clone(), rules),
                };
                options.previous_turn.clone_from(&said.previous);
                let found = Arc::new(Detected::detect(engine, text, &options)?.spans);
                current = Some((of, options));
                state.span_cache().insert(key, Arc::clone(&found));
                spans.push(found);
            }
            drop(current);
            // The same for every text: those of the organisation.
            let mut options = DetectOptions::default();
            if let Some((_, rules)) = said.last() {
                options.disabled.clone_from(&rules.options.disabled);
            }
            Ok(Findings {
                texts: said.into_iter().map(|(said, _)| said.text).collect(),
                spans,
                options,
            })
        })
        .await
        .map_err(|_| ApiError::from(EngineError::Detection("the engine crashed".into())))?
        .map_err(|error: EngineError| ApiError::from(error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_of_the_engine_can_be_switched_off() {
        for category in tv_engine::CATEGORIES {
            assert!(CATEGORIES.contains(category), "{category} is missing");
        }
    }

    #[test]
    fn every_category_has_a_name_in_every_language() {
        for (language, labels) in [
            ("fr", include_str!("../../../web/src/lib/i18n/fr.ts")),
            ("en", include_str!("../../../web/src/lib/i18n/en.ts")),
            ("de", include_str!("../../../web/src/lib/i18n/de.ts")),
            ("es", include_str!("../../../web/src/lib/i18n/es.ts")),
            ("it", include_str!("../../../web/src/lib/i18n/it.ts")),
            ("nl", include_str!("../../../web/src/lib/i18n/nl.ts")),
            ("pt", include_str!("../../../web/src/lib/i18n/pt.ts")),
        ] {
            for category in CATEGORIES {
                assert!(
                    labels.contains(&format!("\n    {category}: \"")),
                    "{category} has no name in {language}"
                );
            }
        }
    }

    #[test]
    fn labels_are_always_valid_token_names() {
        for (typed, expected) in [
            ("projet x", "PROJET_X"),
            ("  ", DEFAULT_LABEL),
            ("_été_", "ETE"),
            ("société", "SOCIETE"),
            ("42 rue", "TERM_42_RUE"),
            ("literal", DEFAULT_LABEL),
        ] {
            assert_eq!(label(typed).as_str(), expected, "{typed}");
        }
        assert!(label(&"A".repeat(200)).as_str().len() <= 48);
    }

    #[test]
    fn a_pattern_that_explodes_is_an_error_and_not_a_miss() {
        struct Nothing;
        impl Engine for Nothing {
            fn version(&self) -> &str {
                "nothing"
            }
            fn detect(&self, _: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
                Ok(Vec::new())
            }
        }
        let engine = PatternEngine::new(Arc::new(Nothing));
        let detect = |pattern: &str, text: &str| {
            let mut options = DetectOptions::default();
            options
                .custom_terms
                .insert(format!("{PATTERN}{pattern}"), label("x"));
            engine.detect(text, &options)
        };
        let text = "a".repeat(60) + "!";
        assert!(detect(r"(?=(a+)+$)\1b", &text).is_err());
        assert!(detect("(", &text).is_err());
        let spans = detect(r"ref-(?!0)\d+", "REF-12 REF-01");
        assert_eq!(spans.unwrap().len(), 1);
    }

    /// Written before terms had to be on one line: it must not hide the
    /// expressions that sort after it.
    #[test]
    fn an_older_term_with_an_invisible_mark_does_not_switch_the_patterns_off() {
        struct Nothing;
        impl Engine for Nothing {
            fn version(&self) -> &str {
                "nothing"
            }
            fn detect(&self, _: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
                Ok(Vec::new())
            }
        }
        let engine = PatternEngine::new(Arc::new(Nothing));
        let mut options = DetectOptions::default();
        let terms = &mut options.custom_terms;
        terms.insert("\u{0}abc".into(), label("x"));
        terms.insert(format!("{PATTERN}REF-\\d+"), label("x"));
        assert_eq!(engine.detect("REF-12", &options).unwrap().len(), 1);
    }
}
