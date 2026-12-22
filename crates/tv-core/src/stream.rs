use std::collections::BTreeMap;

use crate::restore::{LastChar, Restored};
use crate::session::Pass;
use crate::{token, EntityType, Escape, RestorePolicy, Session};

/// Restores tokens in a streamed reply, wherever the chunks are cut.
///
/// Use one restorer per content block, with the policy of the place that
/// block goes to. Chunks must be cut on character boundaries, which `&str`
/// guarantees. The output is the same as [`Session::restore`] on the whole
/// text: at most the last 150 bytes or so are held back while they may be
/// the beginning of a token, or a token whose next character decides
/// whether it is restored.
pub struct StreamRestorer {
    pending: String,
    escape: Escape,
    policy: RestorePolicy,
    last: LastChar,
    withheld: BTreeMap<EntityType, usize>,
}

impl StreamRestorer {
    pub fn new(escape: Escape, policy: RestorePolicy) -> Self {
        Self {
            pending: String::new(),
            escape,
            policy,
            last: LastChar::default(),
            withheld: BTreeMap::new(),
        }
    }

    /// Returns what can be shown now. May be empty while a token is incomplete.
    pub fn push(&mut self, session: &Session, chunk: &str) -> String {
        self.pending.push_str(chunk);
        self.release(session, false)
    }

    /// Flushes the end of the stream. An unfinished token is plain text.
    pub fn finish(&mut self, session: &Session) -> String {
        self.release(session, true)
    }

    /// Known tokens left in place so far, because the policy withholds
    /// their category or because the value would be glued to other letters.
    /// Safe to log and to show.
    pub fn withheld(&self) -> &BTreeMap<EntityType, usize> {
        &self.withheld
    }

    fn release(&mut self, session: &Session, finished: bool) -> String {
        let (found, held) = token::scan(&self.pending);
        let pass = Pass {
            text: &self.pending,
            found: &found,
            upto: if finished { self.pending.len() } else { held },
            finished,
            escape: self.escape,
            policy: &self.policy,
        };
        let mut out = Restored::default();
        let consumed = session.restore_into(&pass, &mut self.last, &mut out);
        self.pending.drain(..consumed);
        for (entity, count) in out.withheld {
            *self.withheld.entry(entity).or_insert(0) += count;
        }
        out.text
    }
}
