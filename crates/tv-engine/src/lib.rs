//! Finds sensitive data in text: credentials, identifiers, names.
//!
//! [`DefaultEngine`] combines declarative rules (see `rules/`), a parser for
//! `name = value` notations, and two small neural models for names. Rules run
//! on every reading of the text: as written, without invisible characters, and
//! after each level of escaping.
//!
//! `docs/detection.md` describes what is found, what is left in clear on
//! purpose, and the measurements behind each choice.

use std::path::PathBuf;
use std::sync::Arc;

use tv_core::{DetectOptions, Engine, EngineError, EntityType, Span};

mod checksum;
mod columns;
mod compound;
mod context;
mod cover;
mod dialogue;
mod dictated;
mod embedded;
mod evidence;
mod extent;
mod gate;
mod generic;
mod handles;
mod harmless;
mod hosts;
mod interface;
mod keyed;
mod keys;
mod known;
mod lexicon;
mod music;
mod names;
mod ner;
mod pattern;
mod peoples;
mod plausible;
mod referred;
mod roles;
mod rule;
mod rules;
#[cfg(test)]
mod samples;
mod scan;
mod scripts;
mod slots;
mod speakers;
mod spoken;
mod table;
mod technical;
mod terms;
mod things;
mod unexplained;
mod view;
mod whole;
mod words;
mod world;

use ner::cache::{random_secret, Cache, Key};
pub use ner::Level;
use ner::{Ner, Parts, Reading};
use scan::{Finding, Scanner};
use view::View;

/// Every category the engine can give to a value. The interface names them and
/// an administrator switches them off one by one, so none may be left out.
pub const CATEGORIES: &[&str] = &[
    "PERSON",
    "EMAIL_ADDRESS",
    "PHONE_NUMBER",
    "DATE_OF_BIRTH",
    "LOCATION",
    "ORGANIZATION",
    "NATIONAL_ID",
    "FR_NIR",
    "US_SSN",
    "COMPANY_ID",
    "CUSTOMER_REF",
    "LICENSE_PLATE",
    "SYSTEM_USER",
    "HOSTNAME",
    "IP_ADDRESS",
    "IP_INTERNAL",
    "MAC_ADDRESS",
    "BANK_ACCOUNT",
    "IBAN_CODE",
    "CREDIT_CARD",
    "TRANSACTION_AMOUNT",
    "API_SECRET",
    "PASSWORD",
    "COMMON_PASSWORD",
    "PRIVATE_KEY",
];

/// Changes with the rules, so that stored results of older rules are not used.
const RULES_VERSION: &str = concat!("rules-", env!("CARGO_PKG_VERSION"));

/// Positions are kept on 32 bits.
const MAX_TEXT: usize = u32::MAX as usize;

#[derive(Clone, Debug)]
pub struct EngineConfig {
    /// Directory with one folder per model, filled by `tools/models/fetch.sh`.
    pub models: PathBuf,
    /// Threads used for names by all requests together. Each one holds its
    /// own copy of the models.
    pub threads: usize,
    pub level: Level,
    /// Chunks of text whose names are remembered, about 1 KB of text each.
    /// 0 disables the cache.
    pub cached_chunks: usize,
}

impl EngineConfig {
    pub fn new(models: impl Into<PathBuf>) -> Self {
        Self {
            models: models.into(),
            threads: std::thread::available_parallelism().map_or(2, |n| n.get().min(8)),
            level: Level::default(),
            cached_chunks: 50_000,
        }
    }
}

/// Rules and models. Cheap to clone: clones share the models and the cache.
#[derive(Clone)]
pub struct DefaultEngine {
    shared: Arc<Shared>,
    /// Cache entries are separate for each scope.
    scope: Arc<str>,
}

struct Shared {
    scanner: Scanner,
    ner: Ner,
    cache: Option<Cache>,
    terms: terms::Compiled,
    secret: [u8; 32],
    version: String,
}

impl DefaultEngine {
    /// Loads the models and checks their files. Fails when one is missing or
    /// altered: running on rules alone would let names through silently.
    pub fn load(config: &EngineConfig) -> Result<Self, EngineError> {
        let unavailable = |error: String| EngineError::ModelUnavailable(error);
        // The expressions are ready long before the models.
        let (scanner, ner) = std::thread::scope(|scope| {
            let scanner = scope.spawn(Scanner::new);
            let ner = Ner::load(&config.models, config.level, config.threads.max(1));
            let scanner = match scanner.join() {
                Ok(scanner) => scanner,
                Err(panic) => std::panic::resume_unwind(panic),
            };
            (scanner, ner)
        });
        let scanner = scanner.map_err(|error| unavailable(error.to_string()))?;
        let ner = ner?;
        Ok(Self {
            shared: Arc::new(Shared {
                version: format!("{RULES_VERSION} {}", ner.version()),
                scanner,
                ner,
                cache: (config.cached_chunks > 0).then(|| Cache::new(config.cached_chunks)),
                terms: terms::Compiled::default(),
                secret: random_secret().map_err(|error| unavailable(error.to_string()))?,
            }),
            scope: "".into(),
        })
    }

    /// The same engine for one tenant, which shares no cache entry with the
    /// others: response times tell a tenant nothing about what another sent.
    pub fn for_tenant(&self, tenant: &str) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            scope: tenant.into(),
        }
    }

    /// What the models say of a text, and of the same text with a capital on
    /// the words that look like a name written in lowercase.
    fn read(
        &self,
        text: &str,
        cache: Option<(&Cache, &Key)>,
    ) -> Result<(Reading, Reading), EngineError> {
        let ner = &self.shared.ner;
        let (capitalised, changed) = words::with_capitals(text);
        let passages = gate::around(text, &changed, &gate::WIDE);
        let passages = Parts::passages(&capitalised, &passages);
        let first = match ner.skips() {
            true => Parts::passages(text, &gate::unplain(text)),
            false => Parts::whole(text),
        };
        let [mut reading, mut again] = ner.read([first, passages], cache)?;
        if ner.reads_again() {
            let doubtful = gate::doubtful(text, &reading);
            let strange = gate::capitalised(&capitalised, &changed);
            let texts = [
                Parts::passages(text, &doubtful),
                Parts::passages(&capitalised, &strange),
            ];
            let separate = cache.map(|(cache, key)| (cache, key.other()));
            let separate = separate.as_ref().map(|(cache, key)| (*cache, key));
            let [more, more_again] = ner.read_again(texts, separate)?;
            reading.add(more);
            // A third doubt about a word in lowercase adds more common nouns
            // than names: only what this model is sure of counts.
            again.hits.extend(more_again.hits);
        }
        Ok((reading, again))
    }

    fn findings(&self, text: &str) -> Result<Vec<Finding>, EngineError> {
        let folded = View::folded(text);
        let decoded = folded.decoded();
        let mut findings = self.shared.scanner.scan(&folded, &decoded);
        compound::repeat(text, &mut findings);
        let clearest = decoded.last().unwrap_or(&folded);

        let key = Key::new(&self.shared.secret, &[&self.scope, &self.shared.version]);
        let cache = self.shared.cache.as_ref().map(|cache| (cache, &key));
        let (reading, again) = self.read(&clearest.text, cache)?;
        let (mut hits, mut doubts) = (reading.hits, reading.doubts);
        hits.retain(|hit| !names::is_ordinary(&clearest.text[hit.range.clone()]));
        names::drop_labels(&clearest.text, &mut hits);
        let written = &clearest.text;
        doubts.extend(again.doubts);
        let lowercase = again.hits.into_iter();
        hits.extend(lowercase.filter(|hit| names::is_lowercase_name(written, hit)));
        let from_addresses = names::from_addresses(&clearest.text, &findings, text);
        let mut known = Vec::new();
        for hit in &hits {
            let Some(range) = names::finding(&clearest.text, hit) else {
                continue;
            };
            if hit.name == ner::Name::Person {
                known.push(range.clone());
            }
            findings.push(Finding {
                range: clearest.origin(range),
                entity: hit.name.entity(),
                score: names::score(&clearest.text, hit),
            });
        }
        let supported = evidence::people(&clearest.text, &doubts, &known);
        findings.extend(supported.into_iter().map(|person| Finding {
            range: clearest.origin(extent::extend(
                &clearest.text,
                person.range,
                ner::Name::Person,
            )),
            ..person
        }));
        let told = roles::people(&clearest.text)
            .into_iter()
            .chain(scripts::names(&clearest.text));
        findings.extend(told.map(|range| Finding {
            range: clearest.origin(extent::extend(&clearest.text, range, ner::Name::Person)),
            entity: "PERSON",
            score: 0.4,
        }));
        findings.extend(from_addresses.into_iter().map(|range| Finding {
            range: clearest.origin(range),
            entity: "PERSON",
            score: 0.9,
        }));
        let people = findings
            .iter()
            .filter(|finding| finding.entity == "PERSON")
            .map(|finding| finding.range.end)
            .collect();
        findings.extend(evidence::births(text, people));
        interface::drop(text, &mut findings);
        whole::complete(text, &mut findings);
        speakers::complete(text, &mut findings);
        known::spread(text, &mut findings);
        interface::drop(text, &mut findings);
        harmless::drop(text, &mut findings);
        Ok(findings)
    }
}

impl Engine for DefaultEngine {
    fn version(&self) -> &str {
        &self.shared.version
    }

    fn detect(&self, text: &str, options: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        if text.len() > MAX_TEXT {
            return Err(EngineError::Detection("text too large".to_owned()));
        }
        let mut spans = Vec::new();
        let mut findings = self.findings(text)?;
        if !options.previous_turn.is_empty() {
            findings.extend(self.shared.scanner.answer(&options.previous_turn, text));
        }
        for (range, entity) in known::distinct(text, &findings) {
            spans.push(Span {
                start: range.start,
                end: range.end,
                entity: EntityType::new(entity)?,
                score: Span::DISTINCT_SCORE,
            });
        }
        for finding in findings {
            let value = &text[finding.range.clone()];
            let start = finding.range.end - value.trim_start().len();
            let end = finding.range.start + value.trim_end().len();
            if start >= end {
                continue;
            }
            debug_assert!(CATEGORIES.contains(&finding.entity), "{}", finding.entity);
            spans.push(Span {
                start,
                end,
                entity: EntityType::new(finding.entity)?,
                score: finding.score,
            });
        }
        spans.extend(self.shared.terms.find(text, &options.custom_terms)?);
        spans.retain(|span| !options.disabled.contains(&span.entity));
        spans.sort_by(|a, b| {
            (a.start, a.end, &a.entity)
                .cmp(&(b.start, b.end, &b.entity))
                .then(b.score.total_cmp(&a.score))
        });
        spans.dedup_by(|b, a| (a.start, a.end, &a.entity) == (b.start, b.end, &b.entity));
        Ok(spans)
    }
}
