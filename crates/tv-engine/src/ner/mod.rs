//! Names of people, organisations and places, found by small neural models.

use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::EngineError;

pub(crate) mod cache;
mod chunk;
mod manifest;
mod model;
pub(crate) mod pool;
mod weights;

use cache::{Cache, Key};
pub use manifest::Level;
use manifest::{Description, Manifest};
use model::{Maker, Model, Session};
use pool::Pool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Name {
    Person,
    Organization,
    Location,
}

impl Name {
    pub(crate) const ALL: [Name; 3] = [Name::Person, Name::Organization, Name::Location];

    pub(crate) fn entity(self) -> &'static str {
        match self {
            Name::Person => "PERSON",
            Name::Organization => "ORGANIZATION",
            Name::Location => "LOCATION",
        }
    }
}

/// A name found by one model.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hit {
    pub(crate) range: Range<usize>,
    pub(crate) name: Name,
    pub(crate) probability: f32,
}

/// What one model thinks of one word it did not call a name, or not with
/// enough certainty. Worth nothing alone: see [`crate::evidence`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Doubt {
    pub(crate) range: Range<usize>,
    /// Number of the model, so that two readings by the same one, in chunks
    /// that overlap, do not count twice.
    pub(crate) model: usize,
    /// One probability for each [`Name`].
    pub(crate) probabilities: [f32; 3],
}

/// Everything the models say of a text.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Reading {
    pub(crate) hits: Vec<Hit>,
    pub(crate) doubts: Vec<Doubt>,
}

impl Reading {
    pub(crate) fn add(&mut self, other: Reading) {
        self.hits.extend(other.hits);
        self.doubts.extend(other.doubts);
    }
}

pub(crate) struct Ner {
    /// Reads all that could hold a name.
    first: Reader,
    /// Reads the passages where the first one may have missed a name.
    second: Option<Reader>,
    skips: bool,
    version: String,
    _loading: Loading,
}

/// The thread that makes the last sessions. The program must not end while it
/// works: ONNX Runtime does not stand that.
struct Loading {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Loading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Parts of one text, each read on its own.
pub(crate) struct Parts<'t> {
    pub(crate) text: &'t str,
    pub(crate) ranges: Vec<Range<usize>>,
}

impl<'t> Parts<'t> {
    /// The whole text, in chunks that a model can read.
    pub(crate) fn whole(text: &'t str) -> Self {
        Self {
            text,
            ranges: chunk::split(text),
        }
    }

    pub(crate) fn passages(text: &'t str, passages: &[Range<usize>]) -> Self {
        let chunks = passages.iter().flat_map(|passage| {
            let shift =
                |chunk: Range<usize>| passage.start + chunk.start..passage.start + chunk.end;
            chunk::split(&text[passage.clone()]).into_iter().map(shift)
        });
        Self {
            text,
            ranges: chunks.collect(),
        }
    }
}

impl Ner {
    pub(crate) fn load(
        directory: &Path,
        level: Level,
        threads: usize,
    ) -> Result<Self, EngineError> {
        let manifest = Manifest::embedded()?;
        let (slow, quick): (Vec<_>, Vec<_>) = manifest
            .of_level(level)
            .partition(|model| level == Level::Default && model.is_slow());
        let mut version: Vec<String> = quick
            .iter()
            .chain(&slow)
            .map(|description| description.version())
            .collect();
        if level == Level::Maximum {
            version.push("everywhere".to_owned());
        }
        let skips = level != Level::Maximum;
        let from = quick.len();
        let own = |list: Vec<&Description>| list.into_iter().cloned().collect::<Vec<_>>();
        let (quick, slow) = (own(quick), own(slow));
        let directory = directory.to_owned();
        let (ready, loaded) = channel();
        // One thread loads everything, one model after the other, the largest
        // first: each fits in the memory that the last one freed. It answers
        // as soon as each model has one session, then makes the others.
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let load = || {
                let second = match slow.is_empty() {
                    true => None,
                    false => Some(Reader::load(&directory, &slow, from, threads)?),
                };
                Ok((Reader::load(&directory, &quick, 0, threads)?, second))
            };
            match load() {
                Err(error) => drop(ready.send(Err(error))),
                Ok(((first, more), second)) => {
                    let (second, others) = second.unzip();
                    drop(ready.send(Ok((first, second))));
                    for start in others.into_iter().chain([more]) {
                        start.finish(&stopped);
                    }
                }
            }
        });
        let loading = Loading {
            stop,
            thread: Some(thread),
        };
        let failed = |_| EngineError::ModelUnavailable("loading stopped".to_owned());
        let (first, second) = loaded.recv().map_err(failed)??;
        Ok(Self {
            first,
            second,
            skips,
            version: version.join(" "),
            _loading: loading,
        })
    }

    /// Identifies the models in use.
    pub(crate) fn version(&self) -> &str {
        &self.version
    }

    /// Names in some texts. The result does not depend on the cache nor on the
    /// number of threads: chunks are analysed one by one, because quantised
    /// models give slightly different numbers when chunks share a batch.
    pub(crate) fn read<const N: usize>(
        &self,
        texts: [Parts; N],
        cache: Option<(&Cache, &Key)>,
    ) -> Result<[Reading; N], EngineError> {
        self.first.read(texts, cache)
    }

    /// Whether what nothing can name is left out. Not at the level that is
    /// there to read everything.
    pub(crate) fn skips(&self) -> bool {
        self.skips
    }

    /// Whether some passages are worth a second reading.
    pub(crate) fn reads_again(&self) -> bool {
        self.second.is_some()
    }

    /// What the second reader says, nothing when the level has none.
    pub(crate) fn read_again<const N: usize>(
        &self,
        texts: [Parts; N],
        cache: Option<(&Cache, &Key)>,
    ) -> Result<[Reading; N], EngineError> {
        match &self.second {
            Some(reader) => reader.read(texts, cache),
            None => Ok(std::array::from_fn(|_| Reading::default())),
        }
    }
}

/// A reader that already answers, with a part of its workers.
struct Start {
    makers: Vec<Maker>,
    workers: Arc<Pool<Vec<Session>>>,
    missing: usize,
}

impl Start {
    /// The files are checked and gave a first worker. If memory runs out here,
    /// the engine is slower and misses nothing.
    fn finish(self, stop: &AtomicBool) {
        for _ in 0..self.missing {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match worker(&self.makers) {
                Ok(worker) => self.workers.add(worker),
                Err(_) => return,
            }
        }
    }
}

/// One session of every model.
fn worker(makers: &[Maker]) -> Result<Vec<Session>, EngineError> {
    makers.iter().map(Maker::session).collect()
}

/// Models that read the same passages.
struct Reader {
    models: Vec<Model>,
    /// Number of the first model.
    from: usize,
    /// Each worker owns one session of every model, so the number of workers
    /// bounds the threads used by all requests together.
    workers: Arc<Pool<Vec<Session>>>,
    size: usize,
}

impl Reader {
    /// A reader with one worker, and what makes the others.
    fn load(
        directory: &Path,
        descriptions: &[Description],
        from: usize,
        threads: usize,
    ) -> Result<(Self, Start), EngineError> {
        // Two threads share a chunk: as fast on a long text as one each, and a
        // short text is ready sooner, with half the sessions in memory.
        let width = threads.min(2);
        let size = threads.div_ceil(width);
        let (mut models, mut makers) = (Vec::new(), Vec::new());
        for description in descriptions {
            let (model, maker) = Model::load(directory, description, width)?;
            models.push(model);
            makers.push(maker);
        }
        let workers = Arc::new(Pool::new(vec![worker(&makers)?]));
        let start = Start {
            makers,
            workers: Arc::clone(&workers),
            missing: size - 1,
        };
        let reader = Self {
            models,
            from,
            workers,
            size,
        };
        Ok((reader, start))
    }

    fn read<const N: usize>(
        &self,
        texts: [Parts; N],
        cache: Option<(&Cache, &Key)>,
    ) -> Result<[Reading; N], EngineError> {
        let chunks: Vec<&str> = texts
            .iter()
            .flat_map(|parts| parts.ranges.iter().map(|range| &parts.text[range.clone()]))
            .collect();
        let mut results: Vec<Option<Reading>> = chunks
            .iter()
            .map(|chunk| cache.and_then(|(cache, key)| cache.get(&key.of(chunk))))
            .collect();
        let missing: Vec<usize> = (0..chunks.len())
            .filter(|i| results[*i].is_none())
            .collect();
        let computed = self.run(&chunks, &missing)?;
        for (index, reading) in missing.into_iter().zip(computed) {
            if let Some((cache, key)) = cache {
                cache.insert(key.of(chunks[index]), reading.clone());
            }
            results[index] = Some(reading);
        }
        let mut results = results.into_iter().map(Option::unwrap_or_default);
        Ok(texts.map(|parts| {
            let mut whole = Reading::default();
            for (chunk, found) in parts.ranges.iter().zip(results.by_ref()) {
                let shift =
                    |range: Range<usize>| chunk.start + range.start..chunk.start + range.end;
                whole.hits.extend(found.hits.into_iter().map(|hit| Hit {
                    range: shift(hit.range),
                    ..hit
                }));
                whole
                    .doubts
                    .extend(found.doubts.into_iter().map(|doubt| Doubt {
                        range: shift(doubt.range),
                        ..doubt
                    }));
            }
            whole
        }))
    }

    /// What every model says of the chunks numbered `missing`. The models read
    /// a chunk side by side, so that a short text does not wait for them all.
    fn run(&self, chunks: &[&str], missing: &[usize]) -> Result<Vec<Reading>, EngineError> {
        let count = self.models.len();
        let jobs = missing.len() * count;
        let analyse = |job: usize| {
            let number = job % count;
            let mut worker = self.workers.take();
            let mut reading = Reading::default();
            self.models[number].find(
                &mut worker[number],
                chunks[missing[job / count]],
                self.from + number,
                &mut reading,
            )?;
            Ok::<_, EngineError>(reading)
        };
        let mut done: Vec<Result<Reading, EngineError>> = Vec::with_capacity(jobs);
        if jobs < 2 || self.size < 2 {
            done.extend((0..jobs).map(analyse));
        } else {
            let next = AtomicUsize::new(0);
            let slots = Mutex::new(vec![Ok(Reading::default()); jobs]);
            std::thread::scope(|scope| {
                for _ in 0..self.size.min(jobs) {
                    scope.spawn(|| loop {
                        let job = next.fetch_add(1, Ordering::Relaxed);
                        if job >= jobs {
                            return;
                        }
                        let result = analyse(job).map_err(|error| error.to_string());
                        if let Some(slot) = pool::lock(&slots).get_mut(job) {
                            *slot = result;
                        }
                    });
                }
            });
            let slots = std::mem::take(&mut *pool::lock(&slots));
            done.extend(
                slots
                    .into_iter()
                    .map(|result| result.map_err(EngineError::Detection)),
            );
        }
        let mut done = done.into_iter();
        missing
            .iter()
            .map(|_| {
                let mut whole = Reading::default();
                for reading in done.by_ref().take(count) {
                    whole.add(reading?);
                }
                Ok(whole)
            })
            .collect()
    }
}
