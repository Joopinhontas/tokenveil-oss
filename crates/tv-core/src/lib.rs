//! Shared contract between the detection engine and everything that uses it.
//!
//! Every failure is an `Err`. Callers must block the outgoing request on `Err`
//! and never fall back to the original text.

mod admission;
mod detect;
mod ports;
mod restore;
mod session;
mod stream;
mod sweep;
mod terms;
mod token;
mod upstream;
mod variant;

pub use admission::{Admission, AdmissionLimits, Busy, Pass};
pub use detect::{DetectOptions, Detected, Engine, EngineError, EntityType, Language, Span};
pub use ports::{
    sessions_of, Activity, ActivityLog, KeyVerifier, MemoryStore, Outcome, SessionStore,
    SessionStoreExt, StoreError,
};
pub use restore::{Escape, RestorePolicy, Restored};
pub use session::{Anonymized, Origin, Session, SessionError};
pub use stream::StreamRestorer;
pub use terms::{CustomTerms, TermLayer};
pub use upstream::{
    CompanyCredential, Credential, CredentialRequest, OutgoingRequest, Refusal, RequestSigner,
    Secret, UpstreamAuth, UpstreamCredentials,
};
