//! Finds the Python that the browsers of the employees run.

use std::path::Path;

use tv_server::Python;

/// Where the container image and packages put it.
const SYSTEM: &str = "/usr/share/tokenveil/python";

/// The chosen directory, or the one installed with the program. `None` when
/// there is none: the server works without it, and nobody can run code.
pub fn find(chosen: Option<&Path>) -> Option<Python> {
    if let Some(directory) = chosen {
        return Python::open(directory);
    }
    let program = std::env::current_exe().ok();
    let beside = program.and_then(|program| Some(program.parent()?.join("python")));
    let mut places = beside.into_iter().chain([SYSTEM.into()]);
    Python::open(&places.find(|directory| directory.is_dir())?)
}
