//! Replaces sensitive values in the parts of a request found by `outbound`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tv_core::{
    Admission, AdmissionLimits, Anonymized, Busy, DetectOptions, Detected, Engine, EngineError,
    EntityType, Escape, RestorePolicy, Session, SessionStore, SessionStoreExt, Span, StoreError,
};

use crate::cache::{self, Cache, Key};
use crate::outbound::{Class, Fixed, Leaf, Origin, Plan};

const MASKED_CACHE_BYTES: usize = 96 << 20;
const DETECTION_CACHE_BYTES: usize = 32 << 20;
const HARMLESS_CACHE_BYTES: usize = 4 << 20;
const MAX_DETECTION_THREADS: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum MaskError {
    #[error("it contains an encrypted block that the provider did not send through this gateway")]
    UnknownBlob,
    #[error(
        "{place} holds sensitive data of type {} and cannot be masked there. Rename or remove it",
        .entity.as_str()
    )]
    Fixed {
        place: &'static str,
        entity: EntityType,
    },
    #[error("sensitive data detection failed")]
    Engine(#[from] EngineError),
    #[error("session storage failed")]
    Store(#[from] StoreError),
    #[error("{0}. Try again in a moment")]
    Busy(#[from] Busy),
}

/// Text as it was sent to the provider.
pub struct Sent {
    pub text: String,
    counts: BTreeMap<EntityType, usize>,
    /// Identifies what the text means once every token is replaced.
    meaning: Key,
}

pub struct Masked {
    /// In the order of [`Plan::leaves`].
    pub texts: Vec<Arc<Sent>>,
    pub counts: BTreeMap<EntityType, usize>,
    /// State after this request, to restore the reply.
    pub session: Session,
    pub unsent: Unsent,
}

/// What [`Masker::sent`] must remember once the provider has it.
#[derive(Default)]
pub struct Unsent(Vec<(Key, Arc<Sent>)>);

pub struct Masker {
    engine: Arc<dyn Engine>,
    sessions: Arc<dyn SessionStore>,
    /// What was sent for a given text. A block keeps its first version even if
    /// a later message reveals that it holds a sensitive value: the provider
    /// already has it, and changing history invalidates the prompt cache and
    /// the signed reasoning that follows.
    sent: Cache<Sent>,
    detected: Cache<[Span]>,
    /// Names and protocol values without sensitive data.
    harmless: Cache<()>,
    /// Shared with the rest of the process: large analyses wait their turn.
    admission: Arc<Admission>,
}

impl Masker {
    pub fn new(engine: Arc<dyn Engine>, sessions: Arc<dyn SessionStore>) -> Self {
        Self {
            engine,
            sessions,
            sent: Cache::new(MASKED_CACHE_BYTES),
            detected: Cache::new(DETECTION_CACHE_BYTES),
            harmless: Cache::new(HARMLESS_CACHE_BYTES),
            admission: Arc::new(Admission::new(AdmissionLimits::default())),
        }
    }

    /// The same masker, whose large analyses take their turn from
    /// `admission`. For a new masker: what it remembered is not kept.
    pub fn with_admission(&self, admission: Arc<Admission>) -> Self {
        Self {
            admission,
            ..Self::new(Arc::clone(&self.engine), Arc::clone(&self.sessions))
        }
    }

    /// Masks the plan, and refuses the request if `fixed` or the fixed parts
    /// of the plan hold sensitive data. CPU-bound: call it from a blocking
    /// thread.
    pub fn mask(
        &self,
        session_id: &str,
        plan: &Plan,
        mut fixed: Vec<Fixed>,
        options: &DetectOptions,
    ) -> Result<Masked, MaskError> {
        let leaves = plan.leaves();
        let scope = scope(options);
        fixed.extend(plan.fixed());
        let previous = previous_turns(&leaves);
        let keys: Vec<Key> = leaves
            .iter()
            .zip(&previous)
            .map(|(leaf, previous)| {
                self.client_key(session_id, &scope, leaf, previous.unwrap_or_default())
            })
            .collect();
        let known = self.sessions.snapshot(session_id)?.unwrap_or_default();
        let mut texts: Vec<Option<Arc<Sent>>> = leaves
            .iter()
            .zip(&keys)
            .map(|(leaf, key)| self.recall(session_id, &known, leaf, key))
            .collect();

        let missing: Vec<usize> = (0..leaves.len()).filter(|&i| texts[i].is_none()).collect();
        if missing.iter().any(|&i| leaves[i].class == Class::Blob) {
            return Err(MaskError::UnknownBlob);
        }
        // Only what the engine has never seen costs: a long history that was
        // sent before is light.
        let new_bytes = missing.iter().map(|&i| leaves[i].text.len()).sum::<usize>()
            + self.unseen_fixed_bytes(&scope, &fixed);
        let _pass = self.admission.admit(new_bytes)?;
        self.refuse_detected(&scope, &fixed, options)?;
        let mut unsent = Unsent::default();
        let fixed: BTreeSet<&Fixed> = fixed.iter().collect();
        // Searched for the values of the session, like any other text.
        let as_texts = fixed.iter().map(|fixed| {
            let (text, spans) = (fixed.text.as_str(), Vec::new());
            (tv_core::Origin::External, Detected { text, spans })
        });
        let (fixed_masked, session) = if missing.is_empty() {
            let mut probe = known;
            let batch: Vec<_> = as_texts.collect();
            let masked = probe
                .anonymize_with_origins(&batch, options)
                .map_err(StoreError::from)?;
            (masked, probe)
        } else {
            let mut batch = self.detect_all(&scope, &leaves, &previous, &missing, options)?;
            batch.extend(as_texts);
            let (sent, fixed, session) = self.sessions.update_with(session_id, |session| {
                let mut masked = session.anonymize_with_origins(&batch, options)?;
                let fixed = masked.split_off(missing.len());
                let sent: Vec<_> = missing
                    .iter()
                    .zip(masked)
                    .map(|(&i, masked)| {
                        // A parallel request may have sent this block already.
                        self.recall(session_id, session, leaves[i], &keys[i])
                            .unwrap_or_else(|| {
                                Arc::new(Sent {
                                    text: masked.text,
                                    counts: masked.counts,
                                    meaning: meaning(&leaves[i].text),
                                })
                            })
                    })
                    .collect();
                Ok((sent, fixed, session.clone()))
            })?;
            for (&i, sent) in missing.iter().zip(sent) {
                unsent.0.push((keys[i], Arc::clone(&sent)));
                texts[i] = Some(sent);
            }
            (fixed, session)
        };
        refuse_known(&session, &fixed, &fixed_masked)?;

        let texts: Vec<Arc<Sent>> = texts.into_iter().flatten().collect();
        let mut counts = BTreeMap::new();
        for (entity, count) in texts.iter().flat_map(|sent| &sent.counts) {
            *counts.entry(entity.clone()).or_insert(0) += count;
        }
        Ok(Masked {
            texts,
            counts,
            session,
            unsent,
        })
    }

    /// Remembers what the provider received. A request refused after its
    /// analysis is not remembered: a value learnt meanwhile must be masked
    /// when the same text is sent for the first time.
    pub fn sent(&self, unsent: Unsent) {
        for (key, sent) in unsent.0 {
            let bytes = sent.text.len();
            self.sent.insert(key, sent, bytes);
        }
    }

    /// Checks a request without a body.
    pub fn check(&self, fixed: &[Fixed], options: &DetectOptions) -> Result<(), MaskError> {
        self.refuse_detected(&scope(options), fixed, options)
    }

    /// Bytes of the names and protocol values that the engine never read.
    fn unseen_fixed_bytes(&self, scope: &str, fixed: &[Fixed]) -> usize {
        let unseen = fixed.iter().filter(|fixed| {
            self.harmless
                .get(&self.harmless_key(scope, fixed))
                .is_none()
        });
        unseen.map(|fixed| fixed.text.len()).sum()
    }

    fn harmless_key(&self, scope: &str, fixed: &Fixed) -> Key {
        let label = fixed.label.as_deref().unwrap_or_default();
        cache::key(&["harmless", self.engine.version(), scope, label, &fixed.text])
    }

    /// Refuses names and protocol values in which the engine finds something.
    ///
    /// They are first shown together, one per line: each costs a run of the
    /// model otherwise, and a tool list has hundreds. A line also changes the
    /// meaning of the next one (`password`, then the name of a tool), so a hit
    /// must be found again in the line alone.
    fn refuse_detected(
        &self,
        scope: &str,
        fixed: &[Fixed],
        options: &DetectOptions,
    ) -> Result<(), MaskError> {
        let key = |fixed: &Fixed| self.harmless_key(scope, fixed);
        // Sorted, so that the same set gives the same text.
        let new: BTreeSet<&Fixed> = fixed
            .iter()
            .filter(|fixed| self.harmless.get(&key(fixed)).is_none())
            .collect();
        if new.is_empty() {
            return Ok(());
        }
        let mut page = String::new();
        let mut lines = Vec::new();
        for fixed in &new {
            let start = page.len();
            if let Some(label) = &fixed.label {
                page += label;
                page += ": ";
            }
            let value = page.len();
            page += &fixed.text;
            lines.push((start, value..page.len(), fixed));
            page.push('\n');
        }
        let found = |text: &str, value: &Range<usize>| -> Result<Vec<Span>, EngineError> {
            let mut spans = Detected::detect(self.engine.as_ref(), text, options)?.spans;
            spans.retain(|span| {
                is_certain(span) && span.start < value.end && span.end > value.start
            });
            Ok(spans)
        };
        let spans = found(&page, &(0..page.len()))?;
        for (start, value, fixed) in lines {
            if !spans
                .iter()
                .any(|span| span.start < value.end && span.end > value.start)
            {
                continue;
            }
            let line = &page[start..value.end];
            if let Some(span) = found(line, &(value.start - start..line.len()))?.first() {
                return Err(MaskError::Fixed {
                    place: fixed.place,
                    entity: span.entity.clone(),
                });
            }
        }
        for fixed in new {
            self.harmless.insert(key(fixed), Arc::new(()), 0);
        }
        Ok(())
    }

    /// Remembers what the provider wrote, so that it gets the same bytes when
    /// the client sends the `restored` version back. `real` is the original
    /// without any token: some can be withheld from the client.
    pub fn remember(&self, session_id: &str, restored: &str, original: &str, real: &str) {
        self.sent.insert(
            model_key(session_id, restored),
            Arc::new(Sent {
                text: original.to_owned(),
                counts: BTreeMap::new(),
                meaning: meaning(real),
            }),
            original.len(),
        );
    }

    fn recall(
        &self,
        session_id: &str,
        session: &Session,
        leaf: &Leaf,
        key: &Key,
    ) -> Option<Arc<Sent>> {
        let from_model = (leaf.origin != Origin::Client)
            .then(|| self.sent.get(&model_key(session_id, &leaf.text)))
            .flatten();
        // A session purged since then may have given the same tokens to other
        // values, so the stored text must still mean the same thing.
        from_model.or_else(|| self.sent.get(key)).filter(|sent| {
            let real = session.restore(&sent.text, Escape::None, &RestorePolicy::everything());
            meaning(&real.text) == sent.meaning
        })
    }

    /// Detects the sensitive ranges of each missing leaf, in order.
    fn detect_all<'l>(
        &self,
        scope: &str,
        leaves: &[&'l Leaf],
        previous: &[Option<&str>],
        missing: &[usize],
        options: &DetectOptions,
    ) -> Result<Vec<(tv_core::Origin, Detected<'l>)>, EngineError> {
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(MAX_DETECTION_THREADS)
            .min(missing.len());
        let next = AtomicUsize::new(0);
        let found = Mutex::new(vec![None; missing.len()]);
        std::thread::scope(|threads_scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    threads_scope.spawn(|| -> Result<(), EngineError> {
                        loop {
                            let turn = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&i) = missing.get(turn) else {
                                return Ok(());
                            };
                            let spans = match previous[i] {
                                Some(previous) => {
                                    // The scope has a fixed length: what
                                    // follows it is the previous turn.
                                    let scope = format!("{scope}{previous}");
                                    self.detect(&scope, leaves[i], || {
                                        Cow::Owned(options.after(previous))
                                    })?
                                }
                                None => self.detect(scope, leaves[i], || Cow::Borrowed(options))?,
                            };
                            let detected = Detected {
                                text: &leaves[i].text,
                                spans: spans.to_vec(),
                            };
                            // Assistant text that was not recalled can come
                            // from anywhere.
                            let origin = match leaves[i].origin {
                                Origin::Signed => tv_core::Origin::Model,
                                Origin::Client | Origin::Model => tv_core::Origin::External,
                            };
                            found.lock().unwrap_or_else(PoisonError::into_inner)[turn] =
                                Some((origin, detected));
                        }
                    })
                })
                .collect();
            workers.into_iter().try_for_each(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|_| Err(EngineError::Detection("the engine panicked".into())))
            })
        })?;
        found
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .into_iter()
            .map(|detected| {
                detected.ok_or_else(|| EngineError::Detection("a block was not analysed".into()))
            })
            .collect()
    }

    /// `options` are copied only for a text that was never analysed: they hold
    /// the terms of the organisation, tens of thousands sometimes.
    fn detect<'o>(
        &self,
        scope: &str,
        leaf: &Leaf,
        options: impl FnOnce() -> Cow<'o, DetectOptions>,
    ) -> Result<Arc<[Span]>, EngineError> {
        if leaf.class == Class::UserId {
            return Ok(Arc::new([whole(leaf, EntityType::new("USER_ID")?)]));
        }
        // The engine sees `password: hunter2`, as it would in a file.
        let (text, offset) = match &leaf.label {
            Some(label) => (format!("{label}: {}", leaf.text), label.len() + 2),
            None => (leaf.text.clone(), 0),
        };
        let key = cache::key(&["detected", self.engine.version(), scope, &text]);
        let spans = match self.detected.get(&key) {
            Some(spans) => spans,
            None => {
                let options = &*options();
                let mut spans = Detected::detect(self.engine.as_ref(), &text, options)?.spans;
                if let Some(blanked) = blank_escapes(&text) {
                    spans.extend(Detected::detect(self.engine.as_ref(), &blanked, options)?.spans);
                }
                let spans: Arc<[Span]> = spans.into();
                self.detected
                    .insert(key, Arc::clone(&spans), size_of_val(&*spans));
                spans
            }
        };
        if offset == 0 && leaf.class == Class::Text {
            return Ok(spans);
        }
        let mut inside = spans.iter().filter(|span| span.end > offset);
        Ok(match leaf.class {
            // A number cannot hold a token: it is replaced whole.
            Class::Number => inside
                .next()
                .map(|span| whole(leaf, span.entity.clone()))
                .into_iter()
                .collect(),
            _ => inside
                .map(|span| Span {
                    start: span.start.saturating_sub(offset),
                    end: span.end - offset,
                    ..span.clone()
                })
                .collect(),
        })
    }

    fn client_key(&self, session_id: &str, scope: &str, leaf: &Leaf, previous: &str) -> Key {
        let class = format!("{:?} {}", leaf.class, leaf.origin == Origin::Signed);
        cache::key(&[
            "client",
            session_id,
            self.engine.version(),
            scope,
            &class,
            leaf.label.as_deref().unwrap_or_default(),
            previous,
            &leaf.text,
        ])
    }
}

/// Identifies the options in the keys of the caches.
fn scope(options: &DetectOptions) -> String {
    use std::fmt::Write;
    let key = cache::key(&[&format!("{options:?}")]);
    key.iter().fold(String::new(), |mut text, byte| {
        // Writing to a text cannot fail.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// What was said just before each leaf that answers it: the last text of the
/// model for the first thing the client says after it, and the other way round.
///
/// Everything else has no previous turn, above all the instructions and tools
/// that follow the messages in a request: what comes before them changes with
/// every message, and their cache with it. So blocks that open with a tag,
/// which clients add around what a person typed, are no answer either.
fn previous_turns<'l>(leaves: &[&'l Leaf]) -> Vec<Option<&'l str>> {
    let mut said: Option<&Leaf> = None;
    let mut previous = Vec::with_capacity(leaves.len());
    for leaf in leaves {
        let speech = leaf.class == Class::Text
            && leaf.label.is_none()
            && leaf.origin != Origin::Signed
            && !leaf.text.trim_start().starts_with('<')
            && !leaf.text.trim().is_empty();
        if !speech {
            previous.push(None);
            continue;
        }
        let other = said.filter(|said| said.origin != leaf.origin);
        previous.push(other.map(|said| said.text.as_str()));
        said = Some(leaf);
    }
    previous
}

/// Same rule as the session: a doubtful hit does not concern other places.
fn is_certain(span: &Span) -> bool {
    span.score >= Span::SWEEP_MIN_SCORE
        || RestorePolicy::CREDENTIALS.contains(&span.entity.as_str())
}

/// Refuses names and protocol values that contain a value of the session.
///
/// Some values are also ordinary words, and a conversation would be refused for
/// ever because of them: `postgres` is a password and an MCP server, `user` a
/// login and a role, `Google Drive` an organisation and a connector. So short
/// values made of letters only, places and organisations are accepted here.
/// The name says nothing more than that the word exists.
fn refuse_known(
    session: &Session,
    fixed: &BTreeSet<&Fixed>,
    masked: &[Anonymized],
) -> Result<(), MaskError> {
    const LONG: usize = 16;
    for (fixed, masked) in fixed.iter().zip(masked) {
        // No shape of a fixed text allows `<`, so each one opens a token.
        for piece in masked.text.split('<').skip(1) {
            let Some((token, _)) = piece.split_once('>') else {
                continue;
            };
            let entity = token.rsplit_once('_').map_or(token, |(name, _)| name);
            let token = format!("<{token}>");
            let value = session.restore(&token, Escape::None, &RestorePolicy::everything());
            let word =
                value.text.len() < LONG && value.text.bytes().all(|b| b.is_ascii_alphabetic());
            if !word && !["LOCATION", "ORGANIZATION"].contains(&entity) {
                return Err(MaskError::Fixed {
                    place: fixed.place,
                    entity: EntityType::new(entity)?,
                });
            }
        }
    }
    Ok(())
}

fn model_key(session_id: &str, text: &str) -> Key {
    cache::key(&["model", session_id, text])
}

fn meaning(real: &str) -> Key {
    cache::key(&["meaning", real])
}

fn whole(leaf: &Leaf, entity: EntityType) -> Span {
    Span {
        start: 0,
        end: leaf.text.len(),
        entity,
        score: 1.0,
    }
}

/// Source code and JSON shown as text hold sequences such as `\n`, whose letter
/// sticks to the next word and hides it from the engine. Returns the text with
/// these sequences blanked, at the same offsets.
fn blank_escapes(text: &str) -> Option<String> {
    let mut blanked = text.as_bytes().to_vec();
    let mut at = 0;
    let mut changed = false;
    while at + 1 < blanked.len() {
        if blanked[at] != b'\\' {
            at += 1;
            continue;
        }
        if matches!(blanked[at + 1], b'n' | b'r' | b't' | b'"') {
            blanked[at..at + 2].fill(b' ');
            changed = true;
        }
        at += 2;
    }
    if !changed {
        return None;
    }
    String::from_utf8(blanked).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(origin: Origin, text: &str) -> Leaf {
        Leaf {
            at: 0..0,
            text: text.to_owned(),
            label: None,
            origin,
            class: Class::Text,
        }
    }

    #[test]
    fn only_the_first_words_after_a_turn_answer_it() {
        let leaves = [
            leaf(Origin::Client, "hello"),
            leaf(Origin::Model, "the password?"),
            leaf(
                Origin::Client,
                "<system-reminder>be brief</system-reminder>",
            ),
            leaf(Origin::Client, "tortue77"),
            leaf(Origin::Client, "You are an assistant"),
        ];
        let leaves: Vec<&Leaf> = leaves.iter().collect();
        assert_eq!(
            previous_turns(&leaves),
            [None, Some("hello"), None, Some("the password?"), None]
        );
    }
}
