#![allow(dead_code, clippy::unwrap_used)]

use regex::Regex;
use tv_core::*;

/// Minimal engine: each rule is (entity, pattern, score).
pub struct Rules(pub Vec<(EntityType, Regex, f32)>);

impl Engine for Rules {
    fn version(&self) -> &str {
        "test"
    }
    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        Ok(self
            .0
            .iter()
            .flat_map(|(entity, re, score)| {
                re.find_iter(text).map(|m| Span {
                    start: m.start(),
                    end: m.end(),
                    entity: entity.clone(),
                    score: *score,
                })
            })
            .collect())
    }
}

pub fn entity(name: &str) -> EntityType {
    EntityType::new(name).unwrap()
}

pub fn rules(list: &[(&str, &str, f32)]) -> Rules {
    Rules(
        list.iter()
            .map(|(e, p, s)| (entity(e), Regex::new(p).unwrap(), *s))
            .collect(),
    )
}

/// Anonymises the texts of one request together.
pub fn anon_all(session: &mut Session, engine: &dyn Engine, texts: &[&str]) -> Vec<String> {
    let options = DetectOptions::default();
    let batch: Vec<Detected<'_>> = texts
        .iter()
        .map(|text| Detected::detect(engine, text, &options).unwrap())
        .collect();
    session
        .anonymize(&batch, &options)
        .unwrap()
        .into_iter()
        .map(|a| a.text)
        .collect()
}

pub fn anon(session: &mut Session, engine: &dyn Engine, text: &str) -> String {
    anon_all(session, engine, &[text]).remove(0)
}

pub fn restore(session: &Session, text: &str) -> String {
    session
        .restore(text, Escape::None, &RestorePolicy::everything())
        .text
}

/// A credential-looking value built at run time, so that no secret-shaped
/// literal sits in the repository.
pub fn fake_secret() -> String {
    ["k9", "Qm", "77", "xT"].concat()
}
