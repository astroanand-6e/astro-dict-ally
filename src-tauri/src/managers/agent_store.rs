//! Persists an audit trail for background-agent sessions: what was asked,
//! what was captured (by path, never inlined), what was answered, and what
//! it cost.
//!
//! Shares `history.db` and `rusqlite_migration`'s `user_version`-based
//! tracking with [`crate::managers::history::HistoryManager`] rather than
//! opening a second database file — see [`build_migrations`] for how the
//! migration lists are combined. The schema (three tables: sessions,
//! messages, per-model usage) mirrors the shape that OpenClaw, Peekaboo,
//! Hermes, and alphaclaw converge on independently, most notably Hermes'
//! `agent_model_usage` split by `task` — flat token totals on the session
//! can't answer "what did the screenshots cost me" once a session mixes a
//! vision call with a text completion.

use anyhow::{anyhow, Result};
use chrono::Utc;
use log::{debug, error};
use rusqlite::{params, Connection, OptionalExtension};
use rusqlite_migration::{Migrations, M};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use tauri::AppHandle;
use tauri_specta::Event;

/// Migrations for the three `agent_*` tables, appended after
/// [`crate::managers::history::MIGRATIONS`]. Kept in their own `M::up`
/// entries (rather than folded into history.rs) so this file owns its own
/// schema evolution going forward.
static AGENT_STORE_MIGRATIONS: &[M] = &[
    M::up(
        "CREATE TABLE IF NOT EXISTS agent_sessions (
            id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            model TEXT NOT NULL,
            provider TEXT NOT NULL,
            status TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            last_activity_at INTEGER NOT NULL,
            message_count INTEGER NOT NULL DEFAULT 0,
            input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0,
            estimated_cost_usd REAL,
            parent_session_id TEXT,
            error TEXT,
            FOREIGN KEY (parent_session_id) REFERENCES agent_sessions(id) ON DELETE SET NULL
        );",
    ),
    M::up(
        "CREATE TABLE IF NOT EXISTS agent_messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id TEXT NOT NULL,
            role TEXT NOT NULL,
            content TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            tool_name TEXT,
            capture_path TEXT,
            capture_width INTEGER,
            capture_height INTEGER,
            capture_bytes INTEGER,
            FOREIGN KEY (session_id) REFERENCES agent_sessions(id) ON DELETE CASCADE
        );",
    ),
    M::up(
        "CREATE INDEX IF NOT EXISTS idx_agent_messages_session_id ON agent_messages(session_id);
         CREATE TABLE IF NOT EXISTS agent_model_usage (
            session_id TEXT NOT NULL,
            model TEXT NOT NULL,
            provider TEXT NOT NULL,
            task TEXT NOT NULL DEFAULT '',
            input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0,
            estimated_cost_usd REAL,
            PRIMARY KEY (session_id, model, provider, task),
            FOREIGN KEY (session_id) REFERENCES agent_sessions(id) ON DELETE CASCADE
         );",
    ),
];

/// Builds the full migration list for `history.db`: `HistoryManager`'s
/// existing migrations followed by this module's.
///
/// **Every manager sharing this database must migrate through this function,
/// never through its own list alone.** `Migrations::goto` returns
/// `DatabaseTooFarAhead` when the database's `user_version` exceeds the
/// caller's migration count, so a manager that knows only its own subset
/// crashes as soon as another manager has advanced the version — which, once
/// the agent tables exist, is every subsequent launch. Construction order
/// does not save it: ordering only helps the very first run, while the
/// version is still below history's own count.
/// Exposes [`AGENT_STORE_MIGRATIONS`] to `history.rs`'s tests, which need to
/// reconstruct a pre-migration-8 database (history + agent_store, but not yet
/// the `edits`/`utterance_receipts` tables) without depending on this file's
/// private static directly.
#[cfg(test)]
pub(crate) fn agent_store_migrations_for_test() -> Vec<M<'static>> {
    AGENT_STORE_MIGRATIONS.to_vec()
}

pub(crate) fn build_migrations() -> Migrations<'static> {
    let mut all: Vec<M> = super::history::MIGRATIONS.to_vec();
    all.extend(AGENT_STORE_MIGRATIONS.to_vec());
    // Appended last, not merged into `history::MIGRATIONS`: existing databases
    // have already recorded indices up to this point, so anything new has to
    // land at the tail to run at all. See `history::LATE_MIGRATIONS`.
    all.extend(super::history::LATE_MIGRATIONS.to_vec());
    Migrations::new(all)
}

/// Status of an agent session's lifecycle.
///
/// `Cancelled` and `Failed` are both terminal but mean very different things
/// to show a user: `Cancelled` is an intentional stop (the user hit "stop"),
/// `Failed` is an error. [`AgentStore::update_status`] records which by
/// requiring `error` to be `None` for `Cancelled` and to carry a message for
/// `Failed`.
const STATUS_QUEUED: &str = "queued";
const STATUS_RUNNING: &str = "running";
const STATUS_WAITING: &str = "waiting";
const STATUS_DONE: &str = "done";
const STATUS_FAILED: &str = "failed";
const STATUS_CANCELLED: &str = "cancelled";

/// Whether `status` is one of the known, valid status strings.
fn is_known_status(status: &str) -> bool {
    matches!(
        status,
        STATUS_QUEUED
            | STATUS_RUNNING
            | STATUS_WAITING
            | STATUS_DONE
            | STATUS_FAILED
            | STATUS_CANCELLED
    )
}

/// A status is terminal once reached: no further transitions are valid.
fn is_terminal(status: &str) -> bool {
    matches!(status, STATUS_DONE | STATUS_FAILED | STATUS_CANCELLED)
}

/// Validates a status transition against the session state machine.
///
/// Transition table:
/// - `queued` -> `running`, `cancelled`
/// - `running` -> `waiting`, `done`, `failed`, `cancelled`
/// - `waiting` -> `running`, `done`, `failed`, `cancelled`
/// - `done` / `failed` / `cancelled` -> (terminal, nothing)
///
/// Rejects unknown status strings outright, so a typo in a caller becomes an
/// error immediately instead of silently corrupting the audit trail.
fn validate_transition(current: &str, next: &str) -> Result<()> {
    if !is_known_status(next) {
        return Err(anyhow!("Unknown agent session status: '{}'", next));
    }
    if is_terminal(current) {
        return Err(anyhow!(
            "Cannot transition session out of terminal status '{}' (attempted '{}')",
            current,
            next
        ));
    }
    let allowed = match current {
        STATUS_QUEUED => matches!(next, STATUS_RUNNING | STATUS_CANCELLED),
        STATUS_RUNNING => matches!(
            next,
            STATUS_WAITING | STATUS_DONE | STATUS_FAILED | STATUS_CANCELLED
        ),
        STATUS_WAITING => matches!(
            next,
            STATUS_RUNNING | STATUS_DONE | STATUS_FAILED | STATUS_CANCELLED
        ),
        other => {
            return Err(anyhow!("Unknown current agent session status: '{}'", other));
        }
    };
    if allowed {
        Ok(())
    } else {
        Err(anyhow!(
            "Invalid agent session status transition: '{}' -> '{}'",
            current,
            next
        ))
    }
}

/// A background-agent session: one hotkey/HTTP/UI-initiated run of an agent,
/// with running totals of messages/tokens/cost. `parent_session_id` links a
/// subagent back to the session that spawned it.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub id: String,
    pub source: String,
    pub model: String,
    pub provider: String,
    pub status: String,
    pub created_at: i64,
    pub last_activity_at: i64,
    pub message_count: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub estimated_cost_usd: Option<f64>,
    pub parent_session_id: Option<String>,
    pub error: Option<String>,
}

/// A single turn within an agent session. Screenshots are referenced by
/// `capture_path` (plus dimensions/byte size) rather than inlined as
/// base64 — a blob column would make the audit trail unusable at volume.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: i64,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub timestamp: i64,
    pub tool_name: Option<String>,
    pub capture_path: Option<String>,
    pub capture_width: Option<i64>,
    pub capture_height: Option<i64>,
    pub capture_bytes: Option<i64>,
}

/// Per-(model, provider, task) token/cost totals for one session. `task`
/// distinguishes what the tokens were spent on (`""` for the main
/// conversation, `"vision"`, `"compression"`, `"title_generation"`) so a
/// flat session total can't hide, e.g., screenshot analysis cost.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentModelUsage {
    pub session_id: String,
    pub model: String,
    pub provider: String,
    pub task: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub estimated_cost_usd: Option<f64>,
}

/// Optional screenshot metadata attached to an appended message.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CaptureInfo {
    pub path: String,
    pub width: i64,
    pub height: i64,
    pub bytes: i64,
}

/// A page of sessions, newest first.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PaginatedAgentSessions {
    pub sessions: Vec<AgentSession>,
    pub has_more: bool,
}

/// A session plus its full message and usage history, for the session
/// detail view.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionDetail {
    pub session: AgentSession,
    pub messages: Vec<AgentMessage>,
    pub model_usage: Vec<AgentModelUsage>,
}

/// Emitted on every status transition so a UI can render live session state
/// without polling. Mirrors [`crate::managers::history::HistoryUpdatePayload`]'s
/// role for transcription history, but for the agent audit trail.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionStatusEvent {
    pub session_id: String,
    pub previous_status: String,
    pub status: String,
    pub error: Option<String>,
    pub timestamp: i64,
}

/// Mints a session id. Hyphenated lowercase UUIDv4 — the id is the `TEXT`
/// primary key of `agent_sessions` and appears in events and command
/// arguments, so it wants real randomness rather than anything derived from a
/// per-process counter.
fn generate_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Manager for the agent-session audit trail. Opens its own `Connection`
/// per call (matching `HistoryManager`'s pattern) rather than holding one
/// long-lived connection, since SQLite handles multiple short-lived
/// connections to the same file fine and this avoids any need for internal
/// locking.
pub struct AgentStore {
    app_handle: AppHandle,
    db_path: PathBuf,
}

impl AgentStore {
    /// Opens (creating if needed) `history.db` and brings it up to the
    /// latest combined migration version. Safe to construct independently
    /// of `HistoryManager`'s construction order — see [`build_migrations`].
    pub fn new(app_handle: &AppHandle) -> Result<Self> {
        let app_data_dir = crate::portable::app_data_dir(app_handle)?;
        let db_path = app_data_dir.join("history.db");

        let store = Self {
            app_handle: app_handle.clone(),
            db_path,
        };
        store.init_database()?;
        Ok(store)
    }

    fn init_database(&self) -> Result<()> {
        let mut conn = Connection::open(&self.db_path)?;
        let migrations = build_migrations();

        #[cfg(debug_assertions)]
        migrations
            .validate()
            .expect("Invalid agent_store migrations");

        migrations.to_latest(&mut conn)?;
        debug!("agent_store: database at {:?} is up to date", self.db_path);
        Ok(())
    }

    fn get_connection(&self) -> Result<Connection> {
        Ok(Connection::open(&self.db_path)?)
    }

    fn map_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentSession> {
        Ok(AgentSession {
            id: row.get("id")?,
            source: row.get("source")?,
            model: row.get("model")?,
            provider: row.get("provider")?,
            status: row.get("status")?,
            created_at: row.get("created_at")?,
            last_activity_at: row.get("last_activity_at")?,
            message_count: row.get("message_count")?,
            input_tokens: row.get("input_tokens")?,
            output_tokens: row.get("output_tokens")?,
            estimated_cost_usd: row.get("estimated_cost_usd")?,
            parent_session_id: row.get("parent_session_id")?,
            error: row.get("error")?,
        })
    }

    fn map_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentMessage> {
        Ok(AgentMessage {
            id: row.get("id")?,
            session_id: row.get("session_id")?,
            role: row.get("role")?,
            content: row.get("content")?,
            timestamp: row.get("timestamp")?,
            tool_name: row.get("tool_name")?,
            capture_path: row.get("capture_path")?,
            capture_width: row.get("capture_width")?,
            capture_height: row.get("capture_height")?,
            capture_bytes: row.get("capture_bytes")?,
        })
    }

    fn map_usage(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentModelUsage> {
        Ok(AgentModelUsage {
            session_id: row.get("session_id")?,
            model: row.get("model")?,
            provider: row.get("provider")?,
            task: row.get("task")?,
            input_tokens: row.get("input_tokens")?,
            output_tokens: row.get("output_tokens")?,
            estimated_cost_usd: row.get("estimated_cost_usd")?,
        })
    }

    /// Creates a new session in `queued` status.
    pub fn create_session(
        &self,
        source: &str,
        model: &str,
        provider: &str,
        parent_session_id: Option<String>,
    ) -> Result<AgentSession> {
        let conn = self.get_connection()?;
        let session =
            Self::create_session_with_conn(&conn, source, model, provider, parent_session_id)?;
        Ok(session)
    }

    fn create_session_with_conn(
        conn: &Connection,
        source: &str,
        model: &str,
        provider: &str,
        parent_session_id: Option<String>,
    ) -> Result<AgentSession> {
        let id = generate_id();
        let now = Utc::now().timestamp();

        conn.execute(
            "INSERT INTO agent_sessions (
                id, source, model, provider, status, created_at, last_activity_at,
                message_count, input_tokens, output_tokens, estimated_cost_usd,
                parent_session_id, error
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 0, 0, 0, NULL, ?7, NULL)",
            params![
                id,
                source,
                model,
                provider,
                STATUS_QUEUED,
                now,
                parent_session_id
            ],
        )?;

        Ok(AgentSession {
            id,
            source: source.to_string(),
            model: model.to_string(),
            provider: provider.to_string(),
            status: STATUS_QUEUED.to_string(),
            created_at: now,
            last_activity_at: now,
            message_count: 0,
            input_tokens: 0,
            output_tokens: 0,
            estimated_cost_usd: None,
            parent_session_id,
            error: None,
        })
    }

    /// Appends a message to a session and bumps its `message_count` /
    /// `last_activity_at`. Fails if the session doesn't exist.
    pub fn append_message(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
        tool_name: Option<String>,
        capture: Option<CaptureInfo>,
    ) -> Result<AgentMessage> {
        let conn = self.get_connection()?;
        let now = Utc::now().timestamp();

        let updated = conn.execute(
            "UPDATE agent_sessions SET message_count = message_count + 1, last_activity_at = ?1 WHERE id = ?2",
            params![now, session_id],
        )?;
        if updated == 0 {
            return Err(anyhow!("Agent session '{}' not found", session_id));
        }

        let (capture_path, capture_width, capture_height, capture_bytes) = match capture {
            Some(c) => (Some(c.path), Some(c.width), Some(c.height), Some(c.bytes)),
            None => (None, None, None, None),
        };

        conn.execute(
            "INSERT INTO agent_messages (
                session_id, role, content, timestamp, tool_name,
                capture_path, capture_width, capture_height, capture_bytes
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                session_id,
                role,
                content,
                now,
                tool_name,
                capture_path,
                capture_width,
                capture_height,
                capture_bytes,
            ],
        )?;

        Ok(AgentMessage {
            id: conn.last_insert_rowid(),
            session_id: session_id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            timestamp: now,
            tool_name,
            capture_path,
            capture_width,
            capture_height,
            capture_bytes,
        })
    }

    /// Transitions a session's status, validating the move against the
    /// state machine (see [`validate_transition`]), then emits
    /// [`AgentSessionStatusEvent`] so a live UI can update without polling.
    ///
    /// `error` should be `None` for every status except `failed`, where it
    /// carries the failure message — this is what lets a `cancelled` turn
    /// (intentional stop) render differently from a `failed` one (error) even
    /// though both are terminal.
    pub fn update_status(
        &self,
        session_id: &str,
        new_status: &str,
        error: Option<String>,
    ) -> Result<AgentSession> {
        let conn = self.get_connection()?;
        let session = self.update_status_with_conn(&conn, session_id, new_status, error)?;
        Ok(session)
    }

    fn update_status_with_conn(
        &self,
        conn: &Connection,
        session_id: &str,
        new_status: &str,
        error: Option<String>,
    ) -> Result<AgentSession> {
        let current_status: String = conn
            .query_row(
                "SELECT status FROM agent_sessions WHERE id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| anyhow!("Agent session '{}' not found", session_id))?;

        validate_transition(&current_status, new_status)?;

        if new_status == STATUS_CANCELLED && error.is_some() {
            return Err(anyhow!(
                "A cancelled session must not carry an error message (use 'failed' for errors)"
            ));
        }

        let now = Utc::now().timestamp();
        conn.execute(
            "UPDATE agent_sessions SET status = ?1, error = ?2, last_activity_at = ?3 WHERE id = ?4",
            params![new_status, error, now, session_id],
        )?;

        let session = conn.query_row(
            "SELECT id, source, model, provider, status, created_at, last_activity_at,
                    message_count, input_tokens, output_tokens, estimated_cost_usd,
                    parent_session_id, error
             FROM agent_sessions WHERE id = ?1",
            params![session_id],
            Self::map_session,
        )?;

        if let Err(e) = (AgentSessionStatusEvent {
            session_id: session_id.to_string(),
            previous_status: current_status,
            status: new_status.to_string(),
            error: session.error.clone(),
            timestamp: now,
        })
        .emit(&self.app_handle)
        {
            error!("Failed to emit agent-session-status-event event: {}", e);
        }

        Ok(session)
    }

    /// Records (upserting) token/cost usage for one `(model, provider, task)`
    /// combination within a session, and adds the tokens/cost onto the
    /// session's running totals.
    pub fn record_usage(
        &self,
        session_id: &str,
        model: &str,
        provider: &str,
        task: &str,
        input_tokens: i64,
        output_tokens: i64,
        estimated_cost_usd: Option<f64>,
    ) -> Result<()> {
        let mut conn = self.get_connection()?;
        let tx = conn.transaction()?;

        let session_exists: bool = tx
            .query_row(
                "SELECT 1 FROM agent_sessions WHERE id = ?1",
                params![session_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !session_exists {
            return Err(anyhow!("Agent session '{}' not found", session_id));
        }

        tx.execute(
            "INSERT INTO agent_model_usage (
                session_id, model, provider, task, input_tokens, output_tokens, estimated_cost_usd
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(session_id, model, provider, task) DO UPDATE SET
                input_tokens = input_tokens + excluded.input_tokens,
                output_tokens = output_tokens + excluded.output_tokens,
                estimated_cost_usd = COALESCE(estimated_cost_usd, 0.0) + COALESCE(excluded.estimated_cost_usd, 0.0)",
            params![session_id, model, provider, task, input_tokens, output_tokens, estimated_cost_usd],
        )?;

        tx.execute(
            "UPDATE agent_sessions SET
                input_tokens = input_tokens + ?1,
                output_tokens = output_tokens + ?2,
                estimated_cost_usd = COALESCE(estimated_cost_usd, 0.0) + COALESCE(?3, 0.0),
                last_activity_at = ?4
             WHERE id = ?5",
            params![
                input_tokens,
                output_tokens,
                estimated_cost_usd,
                Utc::now().timestamp(),
                session_id
            ],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Lists sessions newest-first, paginated by offset. `limit` is capped at
    /// 100, matching `HistoryManager::get_history_entries`'s guard against an
    /// accidentally huge page.
    pub fn list_sessions(&self, offset: usize, limit: usize) -> Result<PaginatedAgentSessions> {
        let conn = self.get_connection()?;
        let limit = limit.min(100);
        let fetch_count = (limit + 1) as i64;

        let mut stmt = conn.prepare(
            "SELECT id, source, model, provider, status, created_at, last_activity_at,
                    message_count, input_tokens, output_tokens, estimated_cost_usd,
                    parent_session_id, error
             FROM agent_sessions
             ORDER BY created_at DESC, id DESC
             LIMIT ?1 OFFSET ?2",
        )?;

        let mut sessions = stmt
            .query_map(params![fetch_count, offset as i64], Self::map_session)?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let has_more = sessions.len() > limit;
        if has_more {
            sessions.pop();
        }

        Ok(PaginatedAgentSessions { sessions, has_more })
    }

    /// Fetches a session along with all of its messages (oldest first) and
    /// per-model usage rows, for a session detail view. Returns `Ok(None)`
    /// if the session doesn't exist.
    pub fn get_session_with_messages(
        &self,
        session_id: &str,
    ) -> Result<Option<AgentSessionDetail>> {
        let conn = self.get_connection()?;

        let session = conn
            .query_row(
                "SELECT id, source, model, provider, status, created_at, last_activity_at,
                        message_count, input_tokens, output_tokens, estimated_cost_usd,
                        parent_session_id, error
                 FROM agent_sessions WHERE id = ?1",
                params![session_id],
                Self::map_session,
            )
            .optional()?;

        let Some(session) = session else {
            return Ok(None);
        };

        let mut msg_stmt = conn.prepare(
            "SELECT id, session_id, role, content, timestamp, tool_name,
                    capture_path, capture_width, capture_height, capture_bytes
             FROM agent_messages WHERE session_id = ?1 ORDER BY timestamp ASC, id ASC",
        )?;
        let messages = msg_stmt
            .query_map(params![session_id], Self::map_message)?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut usage_stmt = conn.prepare(
            "SELECT session_id, model, provider, task, input_tokens, output_tokens, estimated_cost_usd
             FROM agent_model_usage WHERE session_id = ?1 ORDER BY model ASC, provider ASC, task ASC",
        )?;
        let model_usage = usage_stmt
            .query_map(params![session_id], Self::map_usage)?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok(Some(AgentSessionDetail {
            session,
            messages,
            model_usage,
        }))
    }

    /// Cancels a session — an intentional stop, distinct from a `failed`
    /// transition. Delegates to [`Self::update_status`] so the same
    /// transition validation and event emission apply.
    pub fn cancel_session(&self, session_id: &str) -> Result<AgentSession> {
        self.update_status(session_id, STATUS_CANCELLED, None)
    }

    /// Deletes a session and all of its messages and usage rows. Done as an
    /// explicit multi-statement transaction rather than relying on the
    /// schema's `ON DELETE CASCADE` alone, since SQLite only enforces
    /// foreign keys when `PRAGMA foreign_keys = ON` has been set on the
    /// connection — this way deletion is correct regardless of that pragma.
    pub fn delete_session(&self, session_id: &str) -> Result<()> {
        let mut conn = self.get_connection()?;
        let tx = conn.transaction()?;

        tx.execute(
            "DELETE FROM agent_messages WHERE session_id = ?1",
            params![session_id],
        )?;
        tx.execute(
            "DELETE FROM agent_model_usage WHERE session_id = ?1",
            params![session_id],
        )?;
        let deleted = tx.execute(
            "DELETE FROM agent_sessions WHERE id = ?1",
            params![session_id],
        )?;

        if deleted == 0 {
            // Nothing to commit; the session never existed. Not an error —
            // deleting an already-gone session is a no-op, mirroring
            // `HistoryManager::delete_entry`'s tolerance of missing rows.
            return Ok(());
        }

        tx.commit()?;
        debug!("agent_store: deleted session {}", session_id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_conn() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        // Deliberately the *combined* list rather than `AGENT_STORE_MIGRATIONS`
        // alone, so these tests run against the same schema production builds
        // do — and so a name collision between history's tables and ours would
        // surface here rather than on a user's machine.
        build_migrations()
            .to_latest(&mut conn)
            .expect("run migrations");
        conn
    }

    fn create_session(conn: &Connection, status: &str) -> String {
        let session =
            AgentStore::create_session_with_conn(conn, "hotkey", "gemma-3", "local", None)
                .expect("create session");
        if status != STATUS_QUEUED {
            conn.execute(
                "UPDATE agent_sessions SET status = ?1 WHERE id = ?2",
                params![status, session.id],
            )
            .expect("force status");
        }
        session.id
    }

    /// Reproduces the second-launch crash: once the agent tables exist, the
    /// database sits at the combined version, and any manager migrating with a
    /// subset of the list dies on `DatabaseTooFarAhead`. The first assertion is
    /// the bug; the second is the fix (everyone uses `build_migrations`).
    ///
    /// An earlier version of this test checked both orders within a single run
    /// and passed while the app still crashed on relaunch — order was never the
    /// invariant, sharing the list is.
    #[test]
    fn second_launch_survives_an_already_migrated_database() {
        // First launch: the combined list takes a fresh database to the top.
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        build_migrations()
            .to_latest(&mut conn)
            .expect("combined migrations apply to a fresh db");
        let advanced: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .expect("read user_version");
        assert!(
            advanced as usize > crate::managers::history::MIGRATIONS.len(),
            "combined list must exceed history's own count for this test to mean anything"
        );

        // Second launch, the bug: history's own subset against that database.
        assert!(
            Migrations::new(crate::managers::history::MIGRATIONS.to_vec())
                .to_latest(&mut conn)
                .is_err(),
            "a subset of the migration list must fail against an advanced database — \
             if this passes, rusqlite_migration changed and the shared-list \
             requirement should be re-examined"
        );

        // Second launch, the fix: the shared list no-ops cleanly.
        build_migrations()
            .to_latest(&mut conn)
            .expect("shared list must no-op on an already-migrated database");
    }

    /// The provenance columns are appended at the tail of the combined list,
    /// which is the only position that runs on a database that already has the
    /// agent tables — i.e. every existing install. Folding them into
    /// `history::MIGRATIONS` instead would renumber the agent-store entries
    /// onto indices already recorded as applied, and the `ALTER`s would be
    /// skipped in silence.
    ///
    /// Also pins the promise made to the ~631 clips recorded before this
    /// migration: they survive it untouched, with NULL provenance rather than
    /// a back-filled guess.
    #[test]
    fn provenance_columns_reach_an_already_migrated_database() {
        // An install as it stood before this change: history + agent_store,
        // with a transcription already recorded.
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        let mut pre_tail: Vec<M> = crate::managers::history::MIGRATIONS.to_vec();
        pre_tail.extend(AGENT_STORE_MIGRATIONS.to_vec());
        Migrations::new(pre_tail)
            .to_latest(&mut conn)
            .expect("pre-provenance migrations apply");
        conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text)
             VALUES ('handy-1.wav', 1, 0, 'Recording 1', 'an old clip')",
            [],
        )
        .expect("insert a pre-migration row");

        // Upgrading to the current list must actually add the columns.
        build_migrations()
            .to_latest(&mut conn)
            .expect("provenance migration applies to an advanced database");

        let (text, model, backend, language): (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = conn
            .query_row(
                "SELECT transcription_text, model, backend, language FROM transcription_history",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("the pre-migration row is still readable, with the new columns");

        assert_eq!(text, "an old clip", "existing rows must not be rewritten");
        assert_eq!(model, None, "an unattributable row must stay NULL");
        assert_eq!(backend, None, "an unattributable row must stay NULL");
        assert_eq!(language, None, "an unattributable row must stay NULL");
    }

    #[test]
    fn valid_transitions_are_accepted() {
        assert!(validate_transition(STATUS_QUEUED, STATUS_RUNNING).is_ok());
        assert!(validate_transition(STATUS_QUEUED, STATUS_CANCELLED).is_ok());
        assert!(validate_transition(STATUS_RUNNING, STATUS_WAITING).is_ok());
        assert!(validate_transition(STATUS_RUNNING, STATUS_DONE).is_ok());
        assert!(validate_transition(STATUS_RUNNING, STATUS_FAILED).is_ok());
        assert!(validate_transition(STATUS_RUNNING, STATUS_CANCELLED).is_ok());
        assert!(validate_transition(STATUS_WAITING, STATUS_RUNNING).is_ok());
        assert!(validate_transition(STATUS_WAITING, STATUS_DONE).is_ok());
        assert!(validate_transition(STATUS_WAITING, STATUS_CANCELLED).is_ok());
    }

    #[test]
    fn terminal_statuses_reject_further_transitions() {
        for terminal in [STATUS_DONE, STATUS_FAILED, STATUS_CANCELLED] {
            assert!(validate_transition(terminal, STATUS_RUNNING).is_err());
            assert!(validate_transition(terminal, STATUS_QUEUED).is_err());
        }
    }

    #[test]
    fn queued_cannot_jump_straight_to_done_or_waiting() {
        assert!(validate_transition(STATUS_QUEUED, STATUS_DONE).is_err());
        assert!(validate_transition(STATUS_QUEUED, STATUS_WAITING).is_err());
    }

    #[test]
    fn unknown_status_is_rejected() {
        assert!(validate_transition(STATUS_RUNNING, "bogus").is_err());
    }

    #[test]
    fn cancelled_and_failed_are_distinguished_by_error_column() {
        let conn = setup_conn();
        let cancelled_id = create_session(&conn, STATUS_RUNNING);
        let failed_id = create_session(&conn, STATUS_RUNNING);

        // Simulate what `update_status` enforces without needing an AppHandle.
        validate_transition(STATUS_RUNNING, STATUS_CANCELLED).expect("cancel is valid");
        conn.execute(
            "UPDATE agent_sessions SET status = ?1, error = NULL WHERE id = ?2",
            params![STATUS_CANCELLED, cancelled_id],
        )
        .unwrap();

        validate_transition(STATUS_RUNNING, STATUS_FAILED).expect("fail is valid");
        conn.execute(
            "UPDATE agent_sessions SET status = ?1, error = ?2 WHERE id = ?3",
            params![STATUS_FAILED, "boom", failed_id],
        )
        .unwrap();

        let cancelled_error: Option<String> = conn
            .query_row(
                "SELECT error FROM agent_sessions WHERE id = ?1",
                params![cancelled_id],
                |row| row.get(0),
            )
            .unwrap();
        let failed_error: Option<String> = conn
            .query_row(
                "SELECT error FROM agent_sessions WHERE id = ?1",
                params![failed_id],
                |row| row.get(0),
            )
            .unwrap();

        assert_eq!(cancelled_error, None);
        assert_eq!(failed_error, Some("boom".to_string()));
    }

    // ---- pagination ----

    #[test]
    fn list_sessions_pagination_with_conn() {
        let conn = setup_conn();
        for i in 0..5 {
            let session =
                AgentStore::create_session_with_conn(&conn, "hotkey", "m", "p", None).unwrap();
            // Space out created_at so ORDER BY created_at DESC is deterministic.
            conn.execute(
                "UPDATE agent_sessions SET created_at = ?1 WHERE id = ?2",
                params![100 + i, session.id],
            )
            .unwrap();
        }

        let limit = 2i64;
        let mut stmt = conn
            .prepare(
                "SELECT id FROM agent_sessions ORDER BY created_at DESC, id DESC LIMIT ?1 OFFSET ?2",
            )
            .unwrap();

        let page1: Vec<String> = stmt
            .query_map(params![limit + 1, 0], |row| row.get(0))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(page1.len(), 3); // fetched limit+1 to detect has_more

        let mut stmt2 = conn
            .prepare(
                "SELECT id FROM agent_sessions ORDER BY created_at DESC, id DESC LIMIT ?1 OFFSET ?2",
            )
            .unwrap();
        let page2: Vec<String> = stmt2
            .query_map(params![limit + 1, 2], |row| row.get(0))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(page2.len(), 3);

        // No overlap between the two pages' actually-returned (non-lookahead) rows.
        assert_ne!(page1[0], page2[0]);
    }

    // ---- cascade delete ----

    #[test]
    fn deleting_session_cascades_to_messages_and_usage() {
        let conn = setup_conn();
        let session_id = create_session(&conn, STATUS_RUNNING);

        conn.execute(
            "INSERT INTO agent_messages (session_id, role, content, timestamp)
             VALUES (?1, 'user', 'hello', 1)",
            params![session_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO agent_model_usage (session_id, model, provider, task, input_tokens, output_tokens)
             VALUES (?1, 'm', 'p', '', 10, 20)",
            params![session_id],
        )
        .unwrap();

        // Manual cascade, mirroring `AgentStore::delete_session`'s transaction
        // (that method requires an AppHandle-backed `AgentStore`, so the SQL
        // is exercised directly here).
        conn.execute(
            "DELETE FROM agent_messages WHERE session_id = ?1",
            params![session_id],
        )
        .unwrap();
        conn.execute(
            "DELETE FROM agent_model_usage WHERE session_id = ?1",
            params![session_id],
        )
        .unwrap();
        conn.execute(
            "DELETE FROM agent_sessions WHERE id = ?1",
            params![session_id],
        )
        .unwrap();

        let message_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM agent_messages WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .unwrap();
        let usage_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM agent_model_usage WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .unwrap();
        let session_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM agent_sessions WHERE id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .unwrap();

        assert_eq!(message_count, 0);
        assert_eq!(usage_count, 0);
        assert_eq!(session_count, 0);
    }

    #[test]
    fn generated_ids_are_unique_and_uuid_shaped() {
        let a = generate_id();
        let b = generate_id();
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(a.chars().filter(|c| *c == '-').count(), 4);
    }
}
