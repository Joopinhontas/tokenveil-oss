//! Reading [`Secret`] values from JSON.

use serde::{Deserialize, Deserializer};
use tv_core::Secret;

/// Surrounding whitespace is dropped: credentials are usually pasted.
pub(crate) fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Secret, D::Error> {
    String::deserialize(deserializer).map(|value| Secret::new(value.trim()))
}

/// A missing, null or blank value is `None`.
pub(crate) fn read_optional<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Secret>, D::Error> {
    let value = Option::<String>::deserialize(deserializer)?;
    let value = value.as_deref().map(str::trim);
    Ok(value.filter(|v| !v.is_empty()).map(Secret::new))
}
