//! The models this version of the engine was measured with. Files are pinned
//! by checksum: another model, even a newer one, has to be measured first.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::Name;
use crate::EngineError;

/// How much time to spend on names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// The pair of small models, for a machine with little memory.
    Light,
    /// Adds a large model, which only reads the passages where the pair may
    /// have missed a name: as many names found as at the maximum.
    #[default]
    Default,
    /// The three models read everything, about three times slower.
    Maximum,
}

impl std::str::FromStr for Level {
    type Err = &'static str;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "light" => Ok(Self::Light),
            "default" => Ok(Self::Default),
            "maximum" => Ok(Self::Maximum),
            _ => Err("light, default or maximum"),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Manifest {
    models: Vec<Description>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Description {
    pub(crate) name: String,
    revision: String,
    levels: Vec<Level>,
    /// Probability from which a word is a name.
    pub(crate) threshold: f32,
    labels: BTreeMap<String, Vec<String>>,
    pub(crate) files: BTreeMap<String, File>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct File {
    pub(crate) sha256: String,
}

impl Manifest {
    pub(crate) fn embedded() -> Result<Self, EngineError> {
        serde_json::from_str(include_str!("../../models.json"))
            .map_err(|error| EngineError::ModelUnavailable(format!("invalid manifest: {error}")))
    }

    pub(crate) fn of_level(&self, level: Level) -> impl Iterator<Item = &Description> {
        self.models
            .iter()
            .filter(move |model| model.levels.contains(&level))
    }
}

impl Description {
    /// Whether this model is too slow to read everything at the default level.
    pub(crate) fn is_slow(&self) -> bool {
        !self.levels.contains(&Level::Light)
    }

    pub(crate) fn version(&self) -> String {
        let revision = self.revision.get(..8).unwrap_or(&self.revision);
        format!("{}@{revision}", self.name)
    }

    /// What the label of a token means: `B-SURNAME` is a person.
    pub(crate) fn name_of(&self, label: &str) -> Option<Name> {
        let label = label.split_once('-').map_or(label, |(_, label)| label);
        Name::ALL.into_iter().find(|name| {
            self.labels
                .get(name.entity())
                .is_some_and(|labels| labels.iter().any(|l| l == label))
        })
    }
}
