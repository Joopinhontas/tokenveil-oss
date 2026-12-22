//! Audit trail, activity and usage: who did what, without any real value.

use std::collections::BTreeMap;

use rusqlite::Transaction;
use serde::Serialize;
use tv_core::{Activity, EntityType};

use super::{now, Result, Store};

/// Event name of a masked text, the only one shown by default in the audit
/// log.
pub const ANONYMIZE: &str = "anonymize";

/// One administrative or security event.
#[derive(Debug)]
pub struct AuditEvent<'a> {
    pub username: &'a str,
    /// Stable name, such as `user.create`.
    pub event: &'a str,
    /// What it was done to: a user name, an identifier, a setting name.
    pub target: Option<&'a str>,
}

#[derive(Debug, Serialize)]
pub struct AuditEntry {
    pub id: i64,
    pub username: String,
    pub event: String,
    pub target: Option<String>,
    pub conversation_id: Option<i64>,
    pub created_at: f64,
    pub entity_counts: serde_json::Value,
    pub total_replaced: i64,
}

/// Tokens of one request, for the usage report.
pub struct UsageRecord<'a> {
    pub username: &'a str,
    /// 0 for a personal account.
    pub connection_id: i64,
    pub connection_name: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, Copy)]
pub enum UsageGroup {
    User,
    Model,
    Connection,
}

#[derive(Debug, Serialize)]
pub struct UsageRow {
    /// Different for each row.
    pub key: String,
    /// Name of the user, the model or the connection.
    pub label: String,
    pub provider: Option<String>,
    /// Whose account paid: `company` or `personal`.
    pub source: &'static str,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

/// The same inside a transaction.
pub(super) fn write(
    db: &Transaction<'_>,
    username: &str,
    event: &str,
    target: Option<&str>,
) -> Result<()> {
    db.execute(
        "INSERT INTO audit_log
             (created_at, username, event, target, entity_counts, total_replaced)
         VALUES (?1, ?2, ?3, ?4, '{}', 0)",
        (now(), username, event, target),
    )?;
    Ok(())
}

impl Store {
    pub fn audit(&self, event: &AuditEvent<'_>) -> Result<()> {
        self.write(|db| write(db, event.username, event.event, event.target))
    }

    /// Records how many values of each category were masked.
    pub fn audit_masking(
        &self,
        username: &str,
        conversation_id: Option<i64>,
        counts: &BTreeMap<EntityType, usize>,
    ) -> Result<()> {
        let total: usize = counts.values().sum();
        self.write(|db| {
            db.execute(
                "INSERT INTO audit_log
                     (created_at, username, event, conversation_id, entity_counts, total_replaced)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (
                    now(),
                    username,
                    ANONYMIZE,
                    conversation_id,
                    serde_json::to_string(counts)?,
                    i64::try_from(total).unwrap_or(i64::MAX),
                ),
            )?;
            Ok(())
        })
    }

    /// Latest entries first, only those named `event` when given.
    pub fn audit_log(&self, event: Option<&str>, limit: u32) -> Result<Vec<AuditEntry>> {
        self.read(|db| {
            let mut query = db.prepare(
                "SELECT id, username, event, target, conversation_id, created_at,
                     entity_counts, total_replaced
                 FROM audit_log WHERE ?1 IS NULL OR event = ?1 ORDER BY id DESC LIMIT ?2",
            )?;
            let rows = query.query_map((event, limit), |r| {
                let counts: String = r.get(6)?;
                Ok(AuditEntry {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    event: r.get(2)?,
                    target: r.get(3)?,
                    conversation_id: r.get(4)?,
                    created_at: r.get(5)?,
                    entity_counts: serde_json::from_str(&counts).unwrap_or_default(),
                    total_replaced: r.get(7)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn record_activity(&self, activity: &Activity) -> Result<()> {
        let record = serde_json::to_string(activity)?;
        self.write(|db| {
            db.execute(
                "INSERT INTO activity (username, record) VALUES (?1, ?2)",
                (&activity.user, record),
            )?;
            Ok(())
        })
    }

    /// Latest requests first, of one user or of everybody. An account starts
    /// empty: what an earlier one of the same name did is for administrators.
    pub fn activity(&self, username: Option<&str>, limit: u32) -> Result<Vec<Activity>> {
        let records: Vec<String> = self.read(|db| {
            let mut query = db.prepare(
                "SELECT record FROM activity a
                 WHERE ?1 IS NULL OR a.username = ?1 AND EXISTS (
                     SELECT 1 FROM users u WHERE u.username = ?1
                         AND json_extract(a.record, '$.unix_ms') >= CAST(u.created_at * 1000 AS INTEGER))
                 ORDER BY id DESC LIMIT ?2",
            )?;
            let rows = query.query_map((username, limit), |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })?;
        records
            .iter()
            .map(|record| Ok(serde_json::from_str(record)?))
            .collect()
    }

    pub fn record_usage(&self, usage: &UsageRecord<'_>) -> Result<()> {
        let tokens = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        self.write(|db| {
            db.execute(
                "INSERT INTO usage_daily (day, username, connection_id, connection_name, provider,
                     model, requests, input_tokens, output_tokens)
                 VALUES (date('now'), lower(?1), ?2, ?3, ?4, ?5, 1, ?6, ?7)
                 ON CONFLICT DO UPDATE SET requests = requests + 1,
                     connection_name = excluded.connection_name,
                     input_tokens = input_tokens + excluded.input_tokens,
                     output_tokens = output_tokens + excluded.output_tokens",
                (
                    usage.username,
                    usage.connection_id,
                    usage.connection_name,
                    usage.provider,
                    usage.model,
                    tokens(usage.input_tokens),
                    tokens(usage.output_tokens),
                ),
            )?;
            Ok(())
        })
    }

    /// Sums between two days, both included, written `YYYY-MM-DD`. The last
    /// thirty days by default. Company and personal accounts are never added
    /// together.
    pub fn usage(
        &self,
        from: Option<&str>,
        to: Option<&str>,
        group: UsageGroup,
    ) -> Result<Vec<UsageRow>> {
        let (label, provider, by) = match group {
            UsageGroup::User => ("username", "NULL", "username"),
            UsageGroup::Model => ("model", "provider", "provider, model"),
            UsageGroup::Connection => (
                "max(connection_name)",
                "provider",
                "connection_id, provider",
            ),
        };
        self.read(|db| {
            let mut query = db.prepare(&format!(
                "SELECT {label}, {provider}, connection_id = 0, max(connection_id),
                     sum(requests), sum(input_tokens), sum(output_tokens)
                 FROM usage_daily
                 WHERE day BETWEEN coalesce(?1, date('now', '-29 days'))
                     AND coalesce(?2, date('now'))
                 GROUP BY {by}, connection_id = 0
                 ORDER BY sum(input_tokens) + sum(output_tokens) DESC, 1"
            ))?;
            let rows = query.query_map((from, to), |r| {
                let label: String = r.get(0)?;
                let provider: Option<String> = r.get(1)?;
                let source = if r.get(2)? { "personal" } else { "company" };
                let name = match group {
                    UsageGroup::Connection => r.get::<_, i64>(3)?.to_string(),
                    UsageGroup::User | UsageGroup::Model => label.clone(),
                };
                Ok(UsageRow {
                    key: format!(
                        "{source}/{}/{name}",
                        provider.as_deref().unwrap_or_default()
                    ),
                    label,
                    provider,
                    source,
                    requests: r.get(4)?,
                    input_tokens: r.get(5)?,
                    output_tokens: r.get(6)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }
}
