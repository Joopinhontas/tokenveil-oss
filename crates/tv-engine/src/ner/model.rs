//! One token-classification model run by ONNX Runtime.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use ort::ep::CPU;
use ort::session::builder::{GraphOptimizationLevel, PrepackedWeights};
pub(super) use ort::session::Session;
use ort::session::SessionInputValue;
use ort::value::Tensor;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokenizers::Tokenizer;

use super::manifest::Description;
use super::{weights, Doubt, Hit, Name, Reading};
use crate::EngineError;

/// Longest input of the models, start and end markers included.
const MAX_TOKENS: usize = 512;

/// Tokens seen twice when a chunk does not fit: rare, for text the tokenizer
/// cuts into single characters.
const OVERLAP: usize = 48;

/// The result of a thread, or its panic.
fn joined<T>(thread: std::thread::ScopedJoinHandle<'_, T>) -> T {
    match thread.join() {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// ONNX Runtime accepts one environment per process, shared by every engine.
fn runtime() -> Option<&'static ort::environment::Environment> {
    static RUNTIME: OnceLock<Option<ort::environment::Environment>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| ort::init().with_telemetry(false).build().ok())
        .as_ref()
}

pub(super) struct Model {
    tokenizer: Tokenizer,
    /// Markers around every input.
    start: i64,
    end: i64,
    threshold: f32,
    labels: Vec<Option<Name>>,
}

#[derive(Deserialize)]
struct Config {
    id2label: BTreeMap<usize, String>,
}

struct Token {
    range: Range<usize>,
    probabilities: [f32; 3],
}

/// What makes the sessions of a model. They share its weights.
pub(super) struct Maker {
    weights: weights::Weights,
    shared: PrepackedWeights,
    width: usize,
}

impl Maker {
    /// A session that computes on `width` threads.
    pub(super) fn session(&self) -> Result<Session, EngineError> {
        let unavailable =
            |error: String| EngineError::ModelUnavailable(format!("model.onnx: {error}"));
        let runtime =
            runtime().ok_or_else(|| unavailable("ONNX Runtime does not start".to_owned()))?;
        let build = || -> Result<Session, ort::Error> {
            let mut session = Session::builder(runtime)?
                .with_optimization_level(GraphOptimizationLevel::Level3)?
                .with_intra_threads(self.width)?
                // A thread that waits for work must leave the processor.
                .with_intra_op_spinning(false)?
                .with_prepacked_weights(&self.shared)?
                // Texts differ in length: an arena keeps room for each.
                .with_execution_providers([CPU::default().with_arena_allocator(false).build()])?;
            for (name, value) in &self.weights.values {
                // The first call fills the graph, the second one also lets
                // the sessions share what they compute from the weights.
                session = session
                    .with_external_initializer(name, Arc::clone(value))?
                    .with_initializer(name, Arc::clone(value))?;
            }
            session.commit_from_memory(&self.weights.graph)
        };
        build().map_err(|error| unavailable(error.to_string()))
    }
}

impl Model {
    /// Loads a model, and what makes its sessions.
    pub(super) fn load(
        directory: &Path,
        description: &Description,
        width: usize,
    ) -> Result<(Self, Maker), EngineError> {
        let name = &description.name;
        let unavailable = |what: &str| EngineError::ModelUnavailable(format!("{name}: {what}"));
        let read = |file: &str| {
            std::fs::read(directory.join(name).join(file))
                .map_err(|error| unavailable(&format!("{file}: {}", error.kind())))
        };
        let check = |file: &str, bytes: &[u8]| {
            let expected = description.files.get(file).map(|f| f.sha256.as_str());
            match expected == Some(hex(&Sha256::digest(bytes)).as_str()) {
                true => Ok(()),
                false => Err(unavailable(&format!("{file}: wrong checksum"))),
            }
        };
        let checked = |file: &str| read(file).and_then(|bytes| check(file, &bytes).map(|()| bytes));
        let config: Config = serde_json::from_slice(&checked("config.json")?)
            .map_err(|_| unavailable("invalid config.json"))?;
        // First the words, which need a lot of memory for a moment, then the
        // weights, which fit in what the words freed.
        let mut tokenizer = Tokenizer::from_bytes(checked("tokenizer.json")?)
            .map_err(|_| unavailable("invalid tokenizer.json"))?;
        tokenizer
            .with_padding(None)
            .with_truncation(None)
            .map_err(|_| unavailable("invalid tokenizer.json"))?;
        let bytes = read("model.onnx")?;
        let (sum, weights) = std::thread::scope(|scope| {
            let sum = scope.spawn(|| check("model.onnx", &bytes));
            let weights = weights::split(&bytes);
            (joined(sum), weights)
        });
        sum?;
        drop(bytes);
        let weights = weights.ok_or_else(|| unavailable("model.onnx: unexpected format"))?;
        let markers = tokenizer
            .encode("", true)
            .map_err(|_| unavailable("invalid tokenizer.json"))?;
        let &[start, end] = markers.get_ids() else {
            return Err(unavailable("unexpected markers"));
        };
        let model = Self {
            tokenizer,
            start: start.into(),
            end: end.into(),
            threshold: description.threshold,
            labels: config
                .id2label
                .values()
                .map(|label| description.name_of(label))
                .collect(),
        };
        let maker = Maker {
            weights,
            shared: PrepackedWeights::new(),
            width,
        };
        Ok((model, maker))
    }

    /// Adds what the model says of `text` to `reading`.
    pub(super) fn find(
        &self,
        session: &mut Session,
        text: &str,
        number: usize,
        reading: &mut Reading,
    ) -> Result<(), EngineError> {
        // Errors of these libraries could quote the text: they are replaced.
        let failed = |_| EngineError::Detection("tokenizer failed".to_owned());
        let encoding = self.tokenizer.encode(text, false).map_err(failed)?;
        let ids: Vec<i64> = encoding.get_ids().iter().map(|id| i64::from(*id)).collect();
        let mut tokens: Vec<Token> = encoding
            .get_offsets()
            .iter()
            .map(|(start, end)| Token {
                range: *start..*end,
                probabilities: [0.0; 3],
            })
            .collect();
        let window = MAX_TOKENS - 2;
        let mut from = 0;
        while from < ids.len() {
            let to = (from + window).min(ids.len());
            let found = self.classify(session, &ids[from..to])?;
            for (token, found) in tokens[from..to].iter_mut().zip(found) {
                for (kept, new) in token.probabilities.iter_mut().zip(found) {
                    *kept = kept.max(new);
                }
            }
            if to == ids.len() {
                break;
            }
            from = to - OVERLAP;
        }
        reading.hits.extend(self.words(text, &tokens));
        reading.doubts.extend(doubts(text, &tokens, number));
        Ok(())
    }

    /// Probability of each kind of name, per token.
    fn classify(&self, session: &mut Session, ids: &[i64]) -> Result<Vec<[f32; 3]>, EngineError> {
        let failed = |_: ort::Error| EngineError::Detection("inference failed".to_owned());
        let mut input = Vec::with_capacity(ids.len() + 2);
        input.push(self.start);
        input.extend_from_slice(ids);
        input.push(self.end);
        let size = input.len();
        let names: Vec<String> = session
            .inputs()
            .iter()
            .map(|i| i.name().to_owned())
            .collect();
        let mut inputs: Vec<(String, SessionInputValue)> = Vec::with_capacity(names.len());
        for name in names {
            let values = match name.as_str() {
                "input_ids" => input.clone(),
                "attention_mask" => vec![1; size],
                _ => vec![0; size],
            };
            let tensor = Tensor::from_array(([1, size], values)).map_err(failed)?;
            inputs.push((name, tensor.into()));
        }
        let outputs = session.run(inputs).map_err(failed)?;
        let (_, logits) = outputs[0].try_extract_tensor::<f32>().map_err(failed)?;
        let rows = logits.chunks_exact(self.labels.len());
        Ok(rows
            .skip(1)
            .take(ids.len())
            .map(|row| self.softmax(row))
            .collect())
    }

    fn softmax(&self, logits: &[f32]) -> [f32; 3] {
        let largest = logits.iter().copied().fold(f32::MIN, f32::max);
        let mut total = 0.0;
        let mut names = [0.0; 3];
        for (logit, label) in logits.iter().zip(&self.labels) {
            let weight = (logit - largest).exp();
            total += weight;
            if let Some(name) = label {
                names[*name as usize] += weight;
            }
        }
        names.map(|name| name / total)
    }

    /// Groups tokens into words, then adjacent words into names.
    fn words(&self, text: &str, tokens: &[Token]) -> Vec<Hit> {
        let mut hits: Vec<Hit> = Vec::new();
        for token in tokens {
            let total: f32 = token.probabilities.iter().sum();
            let Some(piece) = text.get(token.range.clone()) else {
                continue;
            };
            if total < self.threshold || !piece.contains(char::is_alphanumeric) {
                continue;
            }
            let range = whole_word(text, &token.range);
            let best = |a: &Name, b: &Name| {
                token.probabilities[*a as usize].total_cmp(&token.probabilities[*b as usize])
            };
            let Some(name) = Name::ALL.into_iter().max_by(best) else {
                continue;
            };
            let joins = |last: &Hit| {
                let gap = text.get(last.range.end..range.start).unwrap_or_default();
                last.range.end > range.start
                    || last.name == name && matches!(gap, "" | " " | "-" | "'" | ". ")
            };
            match hits.last_mut().filter(|last| joins(last)) {
                Some(last) => {
                    last.range.end = last.range.end.max(range.end);
                    last.probability = last.probability.max(total);
                }
                None => hits.push(Hit {
                    range,
                    name,
                    probability: total.min(1.0),
                }),
            }
        }
        hits
    }
}

/// Words with a chance to be a name, whatever the threshold.
fn doubts(text: &str, tokens: &[Token], model: usize) -> Vec<Doubt> {
    const LEAST: f32 = 0.05;
    let mut doubts: Vec<Doubt> = Vec::new();
    for token in tokens {
        let letters = text
            .get(token.range.clone())
            .is_some_and(|piece| piece.contains(char::is_alphabetic));
        if !letters || token.probabilities.iter().sum::<f32>() < LEAST {
            continue;
        }
        let range = whole_word(text, &token.range);
        match doubts.last_mut().filter(|last| last.range == range) {
            Some(last) => {
                for (kept, new) in last.probabilities.iter_mut().zip(token.probabilities) {
                    *kept = kept.max(new);
                }
            }
            None => doubts.push(Doubt {
                range,
                model,
                probabilities: token.probabilities,
            }),
        }
    }
    doubts
}

/// Extends a piece of word to the whole word.
fn whole_word(text: &str, piece: &Range<usize>) -> Range<usize> {
    let inside = &text[piece.clone()];
    let start = piece.start + inside.len() - inside.trim_start().len();
    let end = piece.start + inside.trim_end().len();
    let before = text[..start]
        .char_indices()
        .rev()
        .take_while(|(_, c)| {
            c.is_alphanumeric() && text[start..].starts_with(char::is_alphanumeric)
        })
        .last()
        .map_or(start, |(i, _)| i);
    let after = text[end..]
        .find(|c: char| !c.is_alphanumeric())
        .map_or(text.len(), |i| end + i);
    let after = if text[..end].ends_with(char::is_alphanumeric) {
        after
    } else {
        end
    };
    before..after
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
