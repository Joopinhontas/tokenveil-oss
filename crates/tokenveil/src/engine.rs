//! Finds the detection models and loads the engine.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use tv_core::DetectOptions;
use tv_engine::{DefaultEngine, EngineConfig, Level};

/// Read by the commands that have no configuration file.
pub const VARIABLE: &str = "TOKENVEIL_MODELS_DIR";
const LEVEL: &str = "TOKENVEIL_DETECTION";
/// Where the container image and packages put the models.
const SYSTEM: &str = "/usr/share/tokenveil/models";

/// Loads the models of `chosen`, or those installed with the program.
pub fn load(chosen: Option<&Path>, level: Level) -> Result<DefaultEngine> {
    let directory = match chosen {
        Some(directory) => directory.to_owned(),
        None => installed()?,
    };
    let mut config = EngineConfig::new(&directory);
    config.level = level;
    DefaultEngine::load(&config).with_context(|| {
        format!(
            "the detection models in {} cannot be used, so nothing could be sent safely",
            directory.display()
        )
    })
}

/// For a command without a configuration file.
pub fn load_for_command(option: Option<&Path>) -> Result<DefaultEngine> {
    let variable = std::env::var_os(VARIABLE)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let level = std::env::var(LEVEL).unwrap_or_default();
    let level = match level.as_str() {
        "" => Level::default(),
        name => name
            .parse()
            .map_err(|expected| anyhow!("{LEVEL} must be {expected}"))?,
    };
    load(option.or(variable.as_deref()), level)
}

fn installed() -> Result<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.join("models")));
    beside
        .into_iter()
        .chain([SYSTEM.into()])
        .find(|directory| directory.is_dir())
        .with_context(|| {
            format!(
                "the detection models are missing: put the \"models\" directory of the release \
                 next to the program, or set {VARIABLE}"
            )
        })
}

/// Detection options of the commands used without a server, whose
/// administrator is the person who types them.
pub fn options(mask_amounts: bool) -> DetectOptions {
    let mut options = DetectOptions::default();
    if mask_amounts {
        options
            .disabled
            .retain(|category| category.as_str() != "TRANSACTION_AMOUNT");
    }
    options
}
