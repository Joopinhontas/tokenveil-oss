use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::restore::{Escape, LastChar, RestorePolicy, Restored};
use crate::sweep::{self, Mode, Pattern};
use crate::token::{self, Found};
use crate::{DetectOptions, Detected, EngineError, EntityType, Span};

/// Why a text could not be anonymised. The caller blocks the request.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error("engine returned an invalid range")]
    InvalidSpan,
    #[error("known value search failed")]
    Sweep,
    /// The session reached [`Session::MAX_VALUES`] or
    /// [`Session::MAX_VALUE_BYTES`]. Start a new session: dropping old
    /// values would break restoration.
    #[error("session is full")]
    Full,
    #[error("stored session is inconsistent")]
    Corrupt,
}

/// One anonymised text.
#[derive(Clone, PartialEq, Eq)]
pub struct Anonymized {
    pub text: String,
    /// Number of replaced occurrences per category.
    pub counts: BTreeMap<EntityType, usize>,
}

impl fmt::Debug for Anonymized {
    // The text may still hold a value the engine missed: keep it out of logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Anonymized")
            .field("bytes", &self.text.len())
            .field("counts", &self.counts)
            .finish()
    }
}

/// A real value and the token that stands for it.
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    value: String,
    entity: EntityType,
    number: u32,
    /// Whether other occurrences of the value are searched for.
    sweep: bool,
    /// Whether the value was once masked while glued to other letters or
    /// digits. It is then searched for anywhere, not only as a whole word:
    /// that glued text must be masked again each time it is sent.
    #[serde(default)]
    glued: bool,
    /// Whether the value is a name and nothing else: see
    /// [`Span::DISTINCT_SCORE`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    distinct: bool,
}

/// What the session will know about a value once a batch is applied.
struct Known {
    entity: EntityType,
    glued: bool,
    distinct: bool,
}

impl Entry {
    /// How the value is searched for, `None` when it is not.
    fn mode(&self) -> Option<Mode> {
        sweep::mode(&self.value, &self.entity, self.glued).filter(|_| self.sweep)
    }
}

type TokenKey = (EntityType, u32);

/// What is stored. The lookup tables are rebuilt when loading.
#[derive(Serialize, Deserialize)]
struct State {
    entries: Vec<Entry>,
    reserved: BTreeSet<TokenKey>,
}

/// Reversible mapping between real values and tokens. Contains the real
/// values: encrypt the serialised form at rest and never log it.
///
/// The state only grows. A value keeps its token for the life of the
/// session, and two different values, case variants included, never share a
/// token: that is what makes restoration exact.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(try_from = "State", into = "State")]
pub struct Session {
    /// In order of first appearance, which fixes the serialised form.
    entries: Vec<Entry>,
    /// Token-shaped texts seen in an input before the token existed. Never
    /// issued, so the literal text can stay as it is.
    reserved: BTreeSet<TokenKey>,
    by_value: HashMap<String, usize>,
    by_token: HashMap<TokenKey, usize>,
    last_number: HashMap<EntityType, u32>,
    value_bytes: usize,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("values", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl TryFrom<State> for Session {
    type Error = SessionError;

    fn try_from(state: State) -> Result<Self, Self::Error> {
        let mut session = Session {
            reserved: state.reserved,
            ..Session::default()
        };
        for entry in state.entries {
            let key = (entry.entity.clone(), entry.number);
            if entry.number == 0
                || session.reserved.contains(&key)
                || session.by_token.contains_key(&key)
                || session.by_value.contains_key(&entry.value)
            {
                return Err(SessionError::Corrupt);
            }
            session.insert(entry);
        }
        if session.is_over(0, 0) {
            return Err(SessionError::Full);
        }
        Ok(session)
    }
}

impl From<Session> for State {
    fn from(session: Session) -> Self {
        State {
            entries: session.entries,
            reserved: session.reserved,
        }
    }
}

/// Where a text comes from, which decides what a token found in it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Origin {
    /// Written by a person, a file, a tool or a web page. A token found
    /// there is plain text: it is made inert and restores to itself. The
    /// safe choice whenever the origin is not certain.
    #[default]
    External,
    /// Written by the model in an earlier turn of this session. A token
    /// found there is one the model was given: it stays live, byte for
    /// byte, and still stands for its value.
    Model,
}

/// A token of this session found in a text written by the model.
struct Live {
    start: usize,
    end: usize,
    /// Index of the entry the token stands for.
    entry: usize,
}

/// What one batch changes: the ranges to replace in each text and the
/// values to remember besides.
struct Plan<'a> {
    steps: Vec<Vec<Step>>,
    learned: Vec<Learned<'a>>,
}

/// A detected value, with its category and whether it is distinct.
type Learned<'a> = (&'a str, EntityType, bool);

struct Step {
    start: usize,
    end: usize,
    entity: EntityType,
    sweep: bool,
    glued: bool,
}

/// One restoration pass over a text or over the pending part of a stream.
pub(crate) struct Pass<'a> {
    pub text: &'a str,
    pub found: &'a [Found],
    /// End of the part that can be released now.
    pub upto: usize,
    /// Whether the text ends at `upto` for good.
    pub finished: bool,
    pub escape: Escape,
    pub policy: &'a RestorePolicy,
}

/// A range to replace, before tokens are assigned.
#[derive(Clone)]
struct Range {
    start: usize,
    end: usize,
    entity: EntityType,
    /// Names the union when ranges overlap.
    rank: f32,
    sweep: bool,
    distinct: bool,
}

/// A literal token never names a merged range, a detection always does.
const LITERAL_RANK: f32 = -1.0;
const SWEEP_RANK: f32 = 0.0;

impl Session {
    /// Most values and reserved tokens one session can hold.
    pub const MAX_VALUES: usize = 100_000;
    /// Most bytes of real values one session can hold.
    pub const MAX_VALUE_BYTES: usize = 16 * 1024 * 1024;

    pub fn new() -> Self {
        Self::default()
    }

    /// Number of distinct values held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn value_bytes(&self) -> usize {
        self.value_bytes
    }

    /// Replaces every sensitive range of every text with a stable token.
    ///
    /// Pass all the texts of one request together: a value detected in one
    /// text is then masked in the others too, whatever their order. The call
    /// does no detection and is fast, so it can run inside
    /// [`crate::SessionStore::update`].
    ///
    /// - Overlapping ranges are merged, never dropped.
    /// - Values already known to the session are masked wherever they appear
    ///   as whole words, even where the engine did not detect them.
    /// - Token-shaped text in the input is made inert: see `docs/CONTRACTS.md`.
    /// - Values of `options.disabled` categories are not searched for.
    ///
    /// Every text is treated as [`Origin::External`]. On error the session
    /// is unchanged and nothing may be sent.
    pub fn anonymize(
        &mut self,
        batch: &[Detected<'_>],
        options: &DetectOptions,
    ) -> Result<Vec<Anonymized>, SessionError> {
        let batch: Vec<(Origin, &Detected<'_>)> =
            batch.iter().map(|d| (Origin::External, d)).collect();
        self.anonymize_batch(&batch, options)
    }

    /// [`Session::anonymize`] for a conversation history, where each text
    /// says where it comes from. Mark as [`Origin::Model`] only what the
    /// model wrote: in those texts the tokens of this session stay as they
    /// are, so the model reads its own words unchanged on the next turn.
    pub fn anonymize_with_origins(
        &mut self,
        batch: &[(Origin, Detected<'_>)],
        options: &DetectOptions,
    ) -> Result<Vec<Anonymized>, SessionError> {
        let batch: Vec<(Origin, &Detected<'_>)> = batch.iter().map(|(o, d)| (*o, d)).collect();
        self.anonymize_batch(&batch, options)
    }

    fn anonymize_batch(
        &mut self,
        batch: &[(Origin, &Detected<'_>)],
        options: &DetectOptions,
    ) -> Result<Vec<Anonymized>, SessionError> {
        let texts: Vec<&str> = batch.iter().map(|(_, d)| d.text).collect();
        let mut ranges: Vec<Vec<Range>> = Vec::with_capacity(batch.len());
        let mut live: Vec<Vec<Live>> = Vec::with_capacity(batch.len());
        let mut learned: Vec<Learned<'_>> = Vec::new();
        let mut reserve = BTreeSet::new();
        for (origin, detected) in batch {
            let mut found = Vec::new();
            let mut kept = Vec::new();
            for literal in token::scan(detected.text).0 {
                let key = (literal.entity, literal.number);
                match (self.by_token.get(&key), origin) {
                    (Some(&entry), Origin::Model) => kept.push(Live {
                        start: literal.start,
                        end: literal.end,
                        entry,
                    }),
                    (Some(_), Origin::External) => found.push(Range {
                        start: literal.start,
                        end: literal.end,
                        entity: EntityType::literal(),
                        rank: LITERAL_RANK,
                        sweep: false,
                        distinct: false,
                    }),
                    (None, _) if self.reserved.contains(&key) => {}
                    (None, _) => {
                        reserve.insert(key);
                    }
                }
            }
            let mut spans = Vec::new();
            for span in &detected.spans {
                carve(checked(detected.text, span)?, &kept, &mut spans);
            }
            spans.sort_by(order);
            learned.extend(
                spans
                    .iter()
                    .filter(|r| r.sweep)
                    .map(|r| (&detected.text[r.start..r.end], r.entity.clone(), r.distinct))
                    .filter(|(value, entity, _)| is_sweepable(value, entity, options)),
            );
            found.extend(spans);
            ranges.push(found);
            live.push(kept);
        }

        let plan = self.sweep_to_fixpoint(&texts, ranges, &live, &learned, options)?;

        let replaced = plan
            .steps
            .iter()
            .zip(&texts)
            .flat_map(|(steps, text)| steps.iter().map(|s| &text[s.start..s.end]));
        let fresh: HashSet<&str> = replaced
            .chain(plan.learned.iter().map(|(value, ..)| *value))
            .filter(|value| !self.by_value.contains_key(*value))
            .collect();
        let new_bytes = fresh.iter().map(|value| value.len()).sum();
        if self.is_over(fresh.len() + reserve.len(), new_bytes) {
            return Err(SessionError::Full);
        }

        self.reserved.extend(reserve);
        let done = plan
            .steps
            .iter()
            .zip(&texts)
            .map(|(steps, text)| self.replace(text, steps))
            .collect();
        // A detected value swallowed by a wider merged range is remembered
        // too, so that it is masked when it later appears on its own.
        for (value, entity, distinct) in plan.learned {
            self.remember(value, entity, true, false);
            if let Some(&at) = self.by_value.get(value) {
                self.entries[at].distinct |= distinct;
            }
        }
        Ok(done)
    }

    /// Detects then anonymises one text, for one-shot use. Detection can be
    /// slow: with a shared store, call [`Detected::detect`] first and
    /// [`Session::anonymize`] inside the update instead.
    pub fn anonymize_text(
        &mut self,
        engine: &dyn crate::Engine,
        text: &str,
        options: &DetectOptions,
    ) -> Result<Anonymized, SessionError> {
        let detected = Detected::detect(engine, text, options)?;
        let mut done = self.anonymize(&[detected], options)?;
        done.pop().ok_or(SessionError::InvalidSpan)
    }

    /// Puts real values back, for the categories `policy` allows at the place
    /// the text is going to. Tokens of other categories and unknown tokens
    /// are left exactly as they are.
    ///
    /// A value is only put back where the session would find it again: a
    /// name glued to other letters (`x<PERSON_1>y`) keeps its token, because
    /// the name could not be masked when that text comes back. Such tokens
    /// are counted in [`Restored::withheld`] too.
    ///
    /// Restoring gives the model's output the power to use values it never
    /// saw: read the threat model in `docs/CONTRACTS.md` before choosing
    /// [`RestorePolicy::everything`] for anything a machine executes.
    pub fn restore(&self, text: &str, escape: Escape, policy: &RestorePolicy) -> Restored {
        let (found, _) = token::scan(text);
        let mut restored = Restored::default();
        let pass = Pass {
            text,
            found: &found,
            upto: text.len(),
            finished: true,
            escape,
            policy,
        };
        self.restore_into(&pass, &mut LastChar::default(), &mut restored);
        restored
    }

    /// Appends the restored text to `out` and returns how much of the text
    /// was consumed: less than `pass.upto` when the decision for a token
    /// needs characters that have not arrived yet.
    pub(crate) fn restore_into(
        &self,
        pass: &Pass<'_>,
        last: &mut LastChar,
        out: &mut Restored,
    ) -> usize {
        let Pass { text, escape, .. } = *pass;
        let copy = |from: usize, to: usize, out: &mut Restored, last: &mut LastChar| {
            out.text.push_str(&text[from..to]);
            last.feed(escape, &text[from..to]);
        };
        let mut cursor = 0;
        for (index, token) in pass.found.iter().enumerate() {
            let Some(entry) = self.entry_of(token) else {
                continue;
            };
            if !pass.policy.allows(&entry.entity) {
                *out.withheld.entry(entry.entity.clone()).or_insert(0) += 1;
                continue;
            }
            copy(cursor, token.start, out, last);
            cursor = token.start;
            if entry.mode() == Some(Mode::WholeWord) {
                let Some(after) = self.char_after(pass, index) else {
                    return cursor;
                };
                if !sweep::fits(&entry.value, last.get(), after) {
                    *out.withheld.entry(entry.entity.clone()).or_insert(0) += 1;
                    continue;
                }
            }
            let written = out.text.len();
            escape.write(&entry.value, &mut out.text);
            last.feed(escape, &out.text[written..]);
            cursor = token.end;
        }
        copy(cursor, pass.upto, out, last);
        pass.upto
    }

    fn entry_of(&self, token: &Found) -> Option<&Entry> {
        let key = (token.entity.clone(), token.number);
        self.by_token.get(&key).map(|at| &self.entries[*at])
    }

    /// The character that will follow the value of token `index` in the
    /// output: `Some(None)` at the end of the text, `None` when it is not
    /// known yet.
    fn char_after(&self, pass: &Pass<'_>, index: usize) -> Option<Option<char>> {
        let end = pass.found[index].end;
        // A token that follows directly is assumed to be restored. If it is
        // not, its `<` stays there instead, which separates words as well.
        let next = pass.found.get(index + 1).filter(|next| next.start == end);
        if let Some(entry) = next.and_then(|next| self.entry_of(next)) {
            if pass.policy.allows(&entry.entity) {
                return Some(entry.value.chars().next());
            }
        }
        pass.escape
            .first_char(&pass.text[end..pass.upto], pass.finished)
    }

    /// Adds the occurrences of known values, then merges. A merged range is
    /// a new value that may itself appear elsewhere in the batch, and a
    /// value masked in a glued position is from then on searched for
    /// anywhere, so the search repeats until nothing new comes out: the same
    /// batch then gives the same bytes when it is sent again.
    fn sweep_to_fixpoint<'a>(
        &self,
        texts: &[&'a str],
        mut ranges: Vec<Vec<Range>>,
        live: &[Vec<Live>],
        learned: &[Learned<'a>],
        options: &DetectOptions,
    ) -> Result<Plan<'a>, SessionError> {
        // What the session will know about each value once this batch is
        // applied: its category and whether it occurs glued.
        let mut known: BTreeMap<&str, Known> = self
            .entries
            .iter()
            .filter(|e| e.sweep && is_sweepable(&e.value, &e.entity, options))
            .map(|e| {
                let known = Known {
                    entity: e.entity.clone(),
                    glued: e.glued,
                    distinct: e.distinct,
                };
                (e.value.as_str(), known)
            })
            .collect();
        let new = |entity: &EntityType| Known {
            entity: entity.clone(),
            glued: false,
            distinct: false,
        };
        for (value, entity, distinct) in learned {
            let entity = self.entity_of(value).unwrap_or(entity);
            known.entry(value).or_insert_with(|| new(entity)).distinct |= distinct;
        }
        // A value replaced as a whole takes the name of its range, which
        // the first such range fixes, rather than the name of one detection.
        let mut named: HashSet<&str> = self.by_value.keys().map(String::as_str).collect();
        let mut searched: HashMap<&str, Mode> = HashMap::new();
        loop {
            let merged: Vec<Vec<Range>> = ranges.iter().map(|r| merge(r)).collect();
            for ((found, text), live) in merged.iter().zip(texts).zip(live) {
                for range in found {
                    let value = &text[range.start..range.end];
                    let first = named.insert(value);
                    if range.sweep && is_sweepable(value, &range.entity, options) {
                        let entry = known.entry(value).or_insert_with(|| new(&range.entity));
                        if first {
                            entry.entity = range.entity.clone();
                        }
                    }
                    if let Some(known) = known.get_mut(value) {
                        known.glued |= !self.stands_alone(text, range, live);
                    }
                }
            }
            let fresh: Vec<Pattern<'_, '_>> = known
                .iter()
                .filter_map(|(value, known)| {
                    let mode = sweep::mode(value, &known.entity, known.glued)?;
                    let done = searched.get(value);
                    (done != Some(&Mode::Anywhere) && done != Some(&mode)).then_some(Pattern {
                        value,
                        mode,
                        entity: &known.entity,
                        distinct: known.distinct,
                    })
                })
                .collect();
            if fresh.is_empty() {
                return Ok(self.plan(texts, merged, live, learned, &known));
            }
            for hit in sweep::search(&fresh, texts)? {
                let value = fresh[hit.pattern].value;
                let range = Range {
                    start: hit.start,
                    end: hit.end,
                    entity: known[value].entity.clone(),
                    rank: SWEEP_RANK,
                    sweep: true,
                    distinct: false,
                };
                carve(range, &live[hit.text], &mut ranges[hit.text]);
            }
            searched.extend(fresh.iter().map(|p| (p.value, p.mode)));
        }
    }

    /// Turns the final ranges into owned steps, with the category each new
    /// value will keep for the life of the session.
    fn plan<'a>(
        &self,
        texts: &[&'a str],
        merged: Vec<Vec<Range>>,
        live: &[Vec<Live>],
        learned: &[Learned<'a>],
        known: &BTreeMap<&str, Known>,
    ) -> Plan<'a> {
        let entity_for = |value: &str, detected: &EntityType| match known.get(value) {
            Some(known) => known.entity.clone(),
            None => detected.clone(),
        };
        let steps = merged
            .into_iter()
            .zip(texts)
            .zip(live)
            .map(|((ranges, text), live)| {
                ranges
                    .into_iter()
                    .map(|range| Step {
                        entity: entity_for(&text[range.start..range.end], &range.entity),
                        glued: !self.stands_alone(text, &range, live),
                        start: range.start,
                        end: range.end,
                        sweep: range.sweep,
                    })
                    .collect()
            })
            .collect();
        let learned = learned
            .iter()
            .map(|(value, entity, distinct)| (*value, entity_for(value, entity), *distinct))
            .collect();
        Plan { steps, learned }
    }

    /// Whether the range will read as a word of its own once the text is
    /// restored. A live token next to it counts as the value it stands for.
    fn stands_alone(&self, text: &str, range: &Range, live: &[Live]) -> bool {
        let value_of = |token: &Live| self.entries[token.entry].value.as_str();
        let before = match live.iter().find(|token| token.end == range.start) {
            Some(token) => value_of(token).chars().next_back(),
            None => text[..range.start].chars().next_back(),
        };
        let after = match live.iter().find(|token| token.start == range.end) {
            Some(token) => value_of(token).chars().next(),
            None => text[range.end..].chars().next(),
        };
        sweep::fits(&text[range.start..range.end], before, after)
    }

    fn entity_of(&self, value: &str) -> Option<&EntityType> {
        self.by_value.get(value).map(|at| &self.entries[*at].entity)
    }

    fn replace(&mut self, text: &str, steps: &[Step]) -> Anonymized {
        let mut out = String::with_capacity(text.len());
        let mut counts = BTreeMap::new();
        let mut cursor = 0;
        for step in steps {
            out.push_str(&text[cursor..step.start]);
            let value = &text[step.start..step.end];
            let entry = self.remember(value, step.entity.clone(), step.sweep, step.glued);
            out.push_str(&token::canonical(&entry.entity, entry.number));
            *counts.entry(entry.entity.clone()).or_insert(0) += 1;
            cursor = step.end;
        }
        out.push_str(&text[cursor..]);
        Anonymized { text: out, counts }
    }

    /// The entry of `value`, created if needed. Flags are only ever raised.
    fn remember(&mut self, value: &str, entity: EntityType, sweep: bool, glued: bool) -> &Entry {
        let at = match self.by_value.get(value) {
            Some(&at) => at,
            None => {
                let number = self.next_number(&entity);
                self.insert(Entry {
                    value: value.to_owned(),
                    entity,
                    number,
                    sweep: false,
                    glued: false,
                    distinct: false,
                })
            }
        };
        let entry = &mut self.entries[at];
        entry.sweep |= sweep;
        entry.glued |= glued;
        entry
    }

    fn next_number(&mut self, entity: &EntityType) -> u32 {
        let mut number = self.last_number.get(entity).copied().unwrap_or(0);
        loop {
            // MAX_VALUES bounds the entries and the reserved tokens, far
            // below the range of the counter.
            number = number.saturating_add(1);
            if !self.reserved.contains(&(entity.clone(), number)) {
                return number;
            }
        }
    }

    fn insert(&mut self, entry: Entry) -> usize {
        let at = self.entries.len();
        let last = self.last_number.entry(entry.entity.clone()).or_insert(0);
        *last = (*last).max(entry.number);
        self.value_bytes += entry.value.len();
        self.by_value.insert(entry.value.clone(), at);
        self.by_token
            .insert((entry.entity.clone(), entry.number), at);
        self.entries.push(entry);
        at
    }

    fn is_over(&self, more_values: usize, more_bytes: usize) -> bool {
        self.entries.len() + self.reserved.len() + more_values > Self::MAX_VALUES
            || self.value_bytes + more_bytes > Self::MAX_VALUE_BYTES
    }
}

fn checked(text: &str, span: &Span) -> Result<Range, SessionError> {
    if span.start >= span.end || text.get(span.start..span.end).is_none() || span.score.is_nan() {
        return Err(SessionError::InvalidSpan);
    }
    Ok(Range {
        start: span.start,
        end: span.end,
        entity: span.entity.clone(),
        rank: span.score,
        sweep: span.score >= Span::SWEEP_MIN_SCORE || sweep::is_credential(&span.entity),
        distinct: span.score >= Span::DISTINCT_SCORE && span.entity.is_natural_word(),
    })
}

fn is_sweepable(value: &str, entity: &EntityType, options: &DetectOptions) -> bool {
    sweep::mode(value, entity, false).is_some() && !options.disabled.contains(entity)
}

/// A total order, so that the result never depends on the order in which the
/// engine listed its ranges.
fn order(a: &Range, b: &Range) -> Ordering {
    (a.start.cmp(&b.start))
        .then(b.end.cmp(&a.end))
        .then(b.rank.total_cmp(&a.rank))
        .then(a.entity.cmp(&b.entity))
}

/// Pushes the parts of `range` that lie outside the live tokens of its text.
fn carve(range: Range, live: &[Live], out: &mut Vec<Range>) {
    let mut start = range.start;
    for &Live {
        start: from,
        end: to,
        ..
    } in live
    {
        if to <= start || from >= range.end {
            continue;
        }
        if from > start {
            out.push(Range {
                start,
                end: from,
                ..range.clone()
            });
        }
        start = to;
    }
    if start < range.end {
        out.push(Range { start, ..range });
    }
}

/// Union of overlapping ranges, named after the most confident one. Ranges
/// that only touch stay separate.
fn merge(ranges: &[Range]) -> Vec<Range> {
    let mut sorted: Vec<&Range> = ranges.iter().collect();
    sorted.sort_by(|a, b| order(a, b));
    let mut merged: Vec<Range> = Vec::with_capacity(sorted.len());
    for range in sorted {
        match merged.last_mut() {
            Some(last) if range.start < last.end => {
                last.end = last.end.max(range.end);
                last.sweep |= range.sweep;
                if range.rank > last.rank {
                    last.rank = range.rank;
                    last.entity = range.entity.clone();
                }
            }
            _ => merged.push(range.clone()),
        }
    }
    merged
}
