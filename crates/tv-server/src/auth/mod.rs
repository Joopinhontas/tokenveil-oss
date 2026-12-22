//! Sign-in and protection against guessing.

pub mod directory;
pub(crate) mod id_token;
pub mod oidc;
pub mod password;
pub mod session;
pub mod setup;
pub mod throttle;
pub mod watch;

use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use crate::store::{Source, User};

/// Longest user name accepted at creation.
const MAX_NAME: usize = 128;

/// Checks a user name and a password. A local account is never looked up in the
/// directory: it is the way back in when the directory does not answer.
pub async fn sign_in(state: &ServerState, username: &str, secret: &str) -> ApiResult<Option<User>> {
    let name = username.to_owned();
    let hash = state.run(move |store| store.password_hash(&name)).await?;
    if hash.is_none() {
        if let Some(directory) = state.directory().await? {
            return directory::sign_in(state, &directory, username, secret).await;
        }
    }
    let Some(verdict) = password::verify(secret, hash.as_deref()).await? else {
        return Ok(None);
    };
    let name = username.to_owned();
    let user = state
        .run(move |store| {
            if let (Some(new), Some(old)) = (verdict.stronger_hash, hash) {
                store.upgrade_password_hash(&name, &old, &new)?;
            }
            store.user(&name)
        })
        .await?;
    Ok(user.filter(|user| user.source == Source::Local))
}

/// Names end up in logs, exports and URLs: no invisible character.
pub fn check_new_username(username: &str) -> ApiResult<()> {
    let valid = !username.is_empty()
        && username.len() <= MAX_NAME
        && username.trim() == username
        && !username.chars().any(char::is_control);
    if valid {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "invalid_username",
            "The user name must have 1 to 128 characters, without surrounding spaces.",
        ))
    }
}
