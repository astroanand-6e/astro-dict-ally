use anyhow::{anyhow, Result};
use chrono::{DateTime, Local, Utc};
use log::{debug, error, info};
use rusqlite::{params, Connection, OptionalExtension};
use rusqlite_migration::M;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs;
use std::path::PathBuf;
use tauri::AppHandle;
use tauri_specta::Event;

/// Database migrations for transcription history.
/// Each migration is applied in order. The library tracks which migrations
/// have been applied using SQLite's user_version pragma.
///
/// Note: For users upgrading from tauri-plugin-sql, migrate_from_tauri_plugin_sql()
/// converts the old _sqlx_migrations table tracking to the user_version pragma,
/// ensuring migrations don't re-run on existing databases.
///
/// `pub(crate)` so `agent_store.rs` can build on top of this exact sequence:
/// it shares this same SQLite file (`history.db`) and extends this list with
/// its own tables rather than opening a second migrated database. Because
/// `rusqlite_migration` only executes migrations at indices >= the file's
/// current `user_version`, appending never re-runs (or re-hashes) these.
pub(crate) static MIGRATIONS: &[M] = &[
    M::up(
        "CREATE TABLE IF NOT EXISTS transcription_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_name TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            saved BOOLEAN NOT NULL DEFAULT 0,
            title TEXT NOT NULL,
            transcription_text TEXT NOT NULL
        );",
    ),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_processed_text TEXT;"),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_process_prompt TEXT;"),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_process_requested BOOLEAN NOT NULL DEFAULT 0;"),
];

/// Migrations for `transcription_history` added *after* `agent_store` already
/// existed, and therefore appended to the end of the combined list rather than
/// to [`MIGRATIONS`].
///
/// **Do not move these into `MIGRATIONS`.** `rusqlite_migration` addresses
/// migrations by position and only runs those at an index >= the file's
/// `user_version`. Every existing install is already at
/// `MIGRATIONS.len() + AGENT_STORE_MIGRATIONS.len()`, so inserting an entry in
/// the middle would renumber the agent-store migrations onto indices that are
/// already recorded as applied: the new `ALTER` would silently never run, and
/// the (idempotent `IF NOT EXISTS`) agent-store statements would re-run in its
/// place — a schema change that appears to succeed and does nothing. Growth is
/// append-only at the tail, forever.
pub(crate) static LATE_MIGRATIONS: &[M] = &[
    // Transcription provenance. Nullable with no default, deliberately: the
    // ~631 rows recorded before this migration were produced by an unknown
    // model, and back-filling them with today's model id would manufacture
    // evidence. NULL means "not recorded", which is the truth about them.
    M::up(
        "ALTER TABLE transcription_history ADD COLUMN model TEXT;
         ALTER TABLE transcription_history ADD COLUMN backend TEXT;
         ALTER TABLE transcription_history ADD COLUMN language TEXT;",
    ),
    // Migration 8 — the harness spine (ASTRO-HARNESS-PLAN §2.1/§4.2,
    // docs/CORPUS-PLAN.md §3). Four new tables, all `CREATE TABLE IF NOT
    // EXISTS`/`CREATE INDEX IF NOT EXISTS` so this is a no-op if it is ever
    // re-run. Nothing here touches an existing row or column — purely
    // additive, per the same append-only-at-the-tail rule as above.
    //
    // `edits` is the D3 corpus: `(prior_text, spoken_command, edited_text)`
    // triples captured from real corrections, the asset
    // `docs/CORPUS-PLAN.md` §3 calls "the centrepiece". `utterance_receipts`
    // is the broader per-utterance object (§2.1) that makes every claim
    // about the corpus attributable via `lexicon_version`/`policy_version`.
    // `lexicon_versions` and `task_state` round out the harness spine but
    // are not populated by this change; the tables exist now so the columns
    // that reference them (`edits.script_mode`, `utterance_receipts.
    // lexicon_version`) have somewhere to point once later work populates
    // them.
    M::up(
        "CREATE TABLE IF NOT EXISTS utterance_receipts (
            id TEXT PRIMARY KEY,
            ts INTEGER NOT NULL,
            history_id INTEGER,
            mode TEXT NOT NULL,
            bundle_id TEXT,
            final_model TEXT,
            lexicon_version TEXT,
            policy_version TEXT,
            endpoint_ms INTEGER,
            final_ms INTEGER,
            cloud_calls INTEGER NOT NULL DEFAULT 0,
            pasted INTEGER NOT NULL DEFAULT 0,
            edited_within_30s INTEGER NOT NULL DEFAULT 0,
            payload TEXT NOT NULL,
            FOREIGN KEY (history_id) REFERENCES transcription_history(id) ON DELETE SET NULL
         );
         CREATE INDEX IF NOT EXISTS idx_receipts_ts ON utterance_receipts(ts);

         CREATE TABLE IF NOT EXISTS edits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            utterance_id TEXT,
            ts INTEGER NOT NULL,
            prior_text TEXT NOT NULL,
            spoken_command TEXT,
            edited_text TEXT NOT NULL,
            source TEXT NOT NULL,
            bundle_id TEXT,
            script_mode TEXT,
            accepted INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_edits_ts ON edits(ts);

         CREATE TABLE IF NOT EXISTS lexicon_versions (
            version TEXT PRIMARY KEY, ts INTEGER NOT NULL,
            sha256 TEXT NOT NULL, entries INTEGER NOT NULL, note TEXT
         );

         CREATE TABLE IF NOT EXISTS task_state (
            task_id TEXT PRIMARY KEY, ts INTEGER NOT NULL, contract TEXT NOT NULL,
            current_step TEXT, artifacts TEXT, decisions TEXT, failures TEXT,
            pending TEXT, status TEXT NOT NULL
         );",
    ),
];

/// Where a captured `edits` row came from — the four capture paths named in
/// `docs/CORPUS-PLAN.md` §3.1. Stored in the `source` column as this exact
/// string, not an integer, so the row is self-describing when queried
/// directly with `sqlite3 history.db`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditSource {
    /// "Astro, change *stock* to *inventory*" while the last commit is still
    /// in scope — a full D3 triple with a real `spoken_command`.
    VoiceEdit,
    /// Re-reading a focused field via AX some time after paste, diffed
    /// against what was pasted. Never populated from `AXSecureTextField` or a
    /// blocklisted bundle id — that check lives in the sidecar, not here.
    AxDiff,
    /// `escape` mid-transcribe — a negative example (mode confusion or a
    /// false trigger), not a correction. `edited_text` is empty.
    Cancel,
    /// The existing `custom_words` correction path already changed the text;
    /// captured here as a D3 triple with no `spoken_command`.
    CustomWord,
}

impl EditSource {
    fn as_str(self) -> &'static str {
        match self {
            EditSource::VoiceEdit => "voice_edit",
            EditSource::AxDiff => "ax_diff",
            EditSource::Cancel => "cancel",
            EditSource::CustomWord => "custom_word",
        }
    }
}

/// One D3 triple — `(prior_text, spoken_command, edited_text)` — plus the
/// provenance a corpus needs to be more than an unlabelled pile of strings.
/// This is the row shape `docs/CORPUS-PLAN.md` §3.1 specifies; see that doc
/// before changing it, since the learning tiers (L1/L2/L3, §3.2) and the
/// edit-replay gate (§3.4 in ASTRO-HARNESS-PLAN) are written against this
/// exact schema.
#[derive(Clone, Debug)]
pub struct EditRecord {
    /// Joins back to the receipt/utterance this correction came from, when
    /// one exists. `None` for capture paths that do not (yet) run inside an
    /// utterance context.
    pub utterance_id: Option<String>,
    pub prior_text: String,
    /// The voice command that produced the edit, e.g. "change stock to
    /// inventory". `None` for non-voice sources (`ax_diff`, `custom_word`).
    pub spoken_command: Option<String>,
    pub edited_text: String,
    pub source: EditSource,
    pub bundle_id: Option<String>,
    pub script_mode: Option<String>,
    /// Whether the correction should count toward L1 rule induction (§3.2's
    /// promotion rule). A capture path may record an edit without asserting
    /// it should be learned from.
    pub accepted: bool,
}

/// What produced a transcription, recorded alongside it so a clip can later be
/// attributed to a specific engine and model version.
///
/// Every field is optional and every one of them is written as SQL NULL when
/// absent. That is the point of the type: an honest "unknown" is worth more
/// than a plausible-looking guess, because the whole reason this exists is
/// that a corpus of unattributable clips cannot be sliced by model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TranscriptionProvenance {
    /// The concrete model that decoded the audio — e.g. a GGUF model id for a
    /// local engine, or the repo id the ASR server reports for itself.
    ///
    /// `None` for a server that does not name its model. Notably it is *not*
    /// filled from `settings.selected_model` for the HTTP-ASR engine: that
    /// value (`astro-codeswitch-http`) names a backend entry in settings, not
    /// a model, and recording it here would be exactly the invented
    /// attribution this column exists to avoid.
    pub model: Option<String>,
    /// The engine/adapter that ran, e.g. `transcribe-cpp`, `parakeet`, or
    /// `http-asr/gemma-e4b-4bit` (the adapter the local server reports).
    pub backend: Option<String>,
    /// The language setting actually in force for the run — the resolved
    /// value, not the raw persisted intent, so `auto` here means the engine
    /// really was left to decide.
    pub language: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct PaginatedHistory {
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
#[serde(tag = "action")]
pub enum HistoryUpdatePayload {
    #[serde(rename = "added")]
    Added { entry: HistoryEntry },
    #[serde(rename = "updated")]
    Updated { entry: HistoryEntry },
    #[serde(rename = "deleted")]
    Deleted { id: i64 },
    #[serde(rename = "toggled")]
    Toggled { id: i64 },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct HistoryEntry {
    pub id: i64,
    pub file_name: String,
    pub timestamp: i64,
    pub saved: bool,
    pub title: String,
    pub transcription_text: String,
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
    pub post_process_requested: bool,
}

pub struct HistoryManager {
    app_handle: AppHandle,
    recordings_dir: PathBuf,
    db_path: PathBuf,
}

impl HistoryManager {
    pub fn new(app_handle: &AppHandle) -> Result<Self> {
        // Create recordings directory in app data dir
        let app_data_dir = crate::portable::app_data_dir(app_handle)?;
        let recordings_dir = app_data_dir.join("recordings");
        let db_path = app_data_dir.join("history.db");

        // Ensure recordings directory exists
        if !recordings_dir.exists() {
            fs::create_dir_all(&recordings_dir)?;
            debug!("Created recordings directory: {:?}", recordings_dir);
        }

        let manager = Self {
            app_handle: app_handle.clone(),
            recordings_dir,
            db_path,
        };

        // Initialize database and run migrations synchronously
        manager.init_database()?;

        Ok(manager)
    }

    fn init_database(&self) -> Result<()> {
        info!("Initializing database at {:?}", self.db_path);

        let mut conn = Connection::open(&self.db_path)?;

        // Handle migration from tauri-plugin-sql to rusqlite_migration
        // tauri-plugin-sql used _sqlx_migrations table, rusqlite_migration uses user_version pragma
        self.migrate_from_tauri_plugin_sql(&conn)?;

        // The combined list — history's migrations plus `agent_store`'s, which
        // share this database file. Using only `MIGRATIONS` here is a
        // second-launch crash: `agent_store` drives `user_version` past
        // history's count, and on the next start `to_latest` sees a database
        // ahead of the migrations it knows about and returns
        // `DatabaseTooFarAhead` rather than no-opping, panicking on the
        // `.expect` at the call site. Ordering the two managers is not enough:
        // it only helps the first run, when the version is still low.
        let migrations = crate::managers::agent_store::build_migrations();

        // Validate migrations in debug builds
        #[cfg(debug_assertions)]
        migrations.validate().expect("Invalid migrations");

        // Get current version before migration
        let version_before: i32 =
            conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        debug!("Database version before migration: {}", version_before);

        // Apply any pending migrations
        migrations.to_latest(&mut conn)?;

        // Get version after migration
        let version_after: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

        if version_after > version_before {
            info!(
                "Database migrated from version {} to {}",
                version_before, version_after
            );
        } else {
            debug!("Database already at latest version {}", version_after);
        }

        Ok(())
    }

    /// Migrate from tauri-plugin-sql's migration tracking to rusqlite_migration's.
    /// tauri-plugin-sql used a _sqlx_migrations table, while rusqlite_migration uses
    /// SQLite's user_version pragma. This function checks if the old system was in use
    /// and sets the user_version accordingly so migrations don't re-run.
    fn migrate_from_tauri_plugin_sql(&self, conn: &Connection) -> Result<()> {
        // Check if the old _sqlx_migrations table exists
        let has_sqlx_migrations: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations'",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);

        if !has_sqlx_migrations {
            return Ok(());
        }

        // Check current user_version
        let current_version: i32 =
            conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

        if current_version > 0 {
            // Already migrated to rusqlite_migration system
            return Ok(());
        }

        // Get the highest version from the old migrations table
        let old_version: i32 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = 1",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);

        if old_version > 0 {
            info!(
                "Migrating from tauri-plugin-sql (version {}) to rusqlite_migration",
                old_version
            );

            // Set user_version to match the old migration state
            conn.pragma_update(None, "user_version", old_version)?;

            // Optionally drop the old migrations table (keeping it doesn't hurt)
            // conn.execute("DROP TABLE IF EXISTS _sqlx_migrations", [])?;

            info!(
                "Migration tracking converted: user_version set to {}",
                old_version
            );
        }

        Ok(())
    }

    fn get_connection(&self) -> Result<Connection> {
        Ok(Connection::open(&self.db_path)?)
    }

    fn map_history_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
        Ok(HistoryEntry {
            id: row.get("id")?,
            file_name: row.get("file_name")?,
            timestamp: row.get("timestamp")?,
            saved: row.get("saved")?,
            title: row.get("title")?,
            transcription_text: row.get("transcription_text")?,
            post_processed_text: row.get("post_processed_text")?,
            post_process_prompt: row.get("post_process_prompt")?,
            post_process_requested: row.get("post_process_requested")?,
        })
    }

    pub fn recordings_dir(&self) -> &std::path::Path {
        &self.recordings_dir
    }

    /// Save a new history entry to the database.
    /// The WAV file should already have been written to the recordings directory.
    pub fn save_entry(
        &self,
        file_name: String,
        transcription_text: String,
        post_process_requested: bool,
        post_processed_text: Option<String>,
        post_process_prompt: Option<String>,
        provenance: TranscriptionProvenance,
    ) -> Result<HistoryEntry> {
        let timestamp = Utc::now().timestamp();
        let title = self.format_timestamp_title(timestamp);

        let conn = self.get_connection()?;
        conn.execute(
            "INSERT INTO transcription_history (
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested,
                model,
                backend,
                language
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                &file_name,
                timestamp,
                false,
                &title,
                &transcription_text,
                &post_processed_text,
                &post_process_prompt,
                post_process_requested,
                &provenance.model,
                &provenance.backend,
                &provenance.language,
            ],
        )?;

        let entry = HistoryEntry {
            id: conn.last_insert_rowid(),
            file_name,
            timestamp,
            saved: false,
            title,
            transcription_text,
            post_processed_text,
            post_process_prompt,
            post_process_requested,
        };

        debug!("Saved history entry with id {}", entry.id);

        self.cleanup_old_entries()?;

        // Emit typed event for real-time frontend updates
        if let Err(e) = (HistoryUpdatePayload::Added {
            entry: entry.clone(),
        })
        .emit(&self.app_handle)
        {
            error!("Failed to emit history-updated event: {}", e);
        }

        Ok(entry)
    }

    /// Update an existing history entry with new transcription results (used by retry).
    pub fn update_transcription(
        &self,
        id: i64,
        transcription_text: String,
        post_processed_text: Option<String>,
        post_process_prompt: Option<String>,
    ) -> Result<HistoryEntry> {
        let conn = self.get_connection()?;
        let updated = conn.execute(
            "UPDATE transcription_history
             SET transcription_text = ?1,
                 post_processed_text = ?2,
                 post_process_prompt = ?3
             WHERE id = ?4",
            params![
                transcription_text,
                post_processed_text,
                post_process_prompt,
                id
            ],
        )?;

        if updated == 0 {
            return Err(anyhow!("History entry {} not found", id));
        }

        let entry = conn
            .query_row(
                "SELECT id, file_name, timestamp, saved, title, transcription_text, post_processed_text, post_process_prompt, post_process_requested
                 FROM transcription_history WHERE id = ?1",
                params![id],
                Self::map_history_entry,
            )?;

        debug!("Updated transcription for history entry {}", id);

        if let Err(e) = (HistoryUpdatePayload::Updated {
            entry: entry.clone(),
        })
        .emit(&self.app_handle)
        {
            error!("Failed to emit history-updated event: {}", e);
        }

        Ok(entry)
    }

    pub fn cleanup_old_entries(&self) -> Result<()> {
        let retention_period = crate::settings::get_recording_retention_period(&self.app_handle);

        match retention_period {
            crate::settings::RecordingRetentionPeriod::Never => {
                // Don't delete anything
                Ok(())
            }
            crate::settings::RecordingRetentionPeriod::PreserveLimit => {
                // Use the old count-based logic with history_limit
                let limit = crate::settings::get_history_limit(&self.app_handle);
                self.cleanup_by_count(limit)
            }
            _ => {
                // Use time-based logic
                self.cleanup_by_time(retention_period)
            }
        }
    }

    fn delete_entries_and_files(&self, entries: &[(i64, String)]) -> Result<usize> {
        if entries.is_empty() {
            return Ok(0);
        }

        let conn = self.get_connection()?;
        let mut deleted_count = 0;

        for (id, file_name) in entries {
            // Delete database entry
            conn.execute(
                "DELETE FROM transcription_history WHERE id = ?1",
                params![id],
            )?;

            // Delete WAV file
            let file_path = self.recordings_dir.join(file_name);
            if file_path.exists() {
                if let Err(e) = fs::remove_file(&file_path) {
                    error!("Failed to delete WAV file {}: {}", file_name, e);
                } else {
                    debug!("Deleted old WAV file: {}", file_name);
                    deleted_count += 1;
                }
            }
        }

        Ok(deleted_count)
    }

    fn cleanup_by_count(&self, limit: usize) -> Result<()> {
        let conn = self.get_connection()?;

        // Get all entries that are not saved, ordered by timestamp desc
        let mut stmt = conn.prepare(
            "SELECT id, file_name FROM transcription_history WHERE saved = 0 ORDER BY timestamp DESC"
        )?;

        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>("id")?, row.get::<_, String>("file_name")?))
        })?;

        let mut entries: Vec<(i64, String)> = Vec::new();
        for row in rows {
            entries.push(row?);
        }

        if entries.len() > limit {
            let entries_to_delete = &entries[limit..];
            let deleted_count = self.delete_entries_and_files(entries_to_delete)?;

            if deleted_count > 0 {
                debug!("Cleaned up {} old history entries by count", deleted_count);
            }
        }

        Ok(())
    }

    fn cleanup_by_time(
        &self,
        retention_period: crate::settings::RecordingRetentionPeriod,
    ) -> Result<()> {
        let conn = self.get_connection()?;

        // Calculate cutoff timestamp (current time minus retention period)
        let now = Utc::now().timestamp();
        let cutoff_timestamp = match retention_period {
            crate::settings::RecordingRetentionPeriod::Days3 => now - (3 * 24 * 60 * 60), // 3 days in seconds
            crate::settings::RecordingRetentionPeriod::Weeks2 => now - (2 * 7 * 24 * 60 * 60), // 2 weeks in seconds
            crate::settings::RecordingRetentionPeriod::Months3 => now - (3 * 30 * 24 * 60 * 60), // 3 months in seconds (approximate)
            _ => unreachable!("Should not reach here"),
        };

        // Get all unsaved entries older than the cutoff timestamp
        let mut stmt = conn.prepare(
            "SELECT id, file_name FROM transcription_history WHERE saved = 0 AND timestamp < ?1",
        )?;

        let rows = stmt.query_map(params![cutoff_timestamp], |row| {
            Ok((row.get::<_, i64>("id")?, row.get::<_, String>("file_name")?))
        })?;

        let mut entries_to_delete: Vec<(i64, String)> = Vec::new();
        for row in rows {
            entries_to_delete.push(row?);
        }

        let deleted_count = self.delete_entries_and_files(&entries_to_delete)?;

        if deleted_count > 0 {
            debug!(
                "Cleaned up {} old history entries based on retention period",
                deleted_count
            );
        }

        Ok(())
    }

    pub async fn get_history_entries(
        &self,
        cursor: Option<i64>,
        limit: Option<usize>,
    ) -> Result<PaginatedHistory> {
        let conn = self.get_connection()?;
        let limit = limit.map(|l| l.min(100));

        let mut entries: Vec<HistoryEntry> = match (cursor, limit) {
            (Some(cursor_id), Some(lim)) => {
                let fetch_count = (lim + 1) as i64;
                let mut stmt = conn.prepare(
                    "SELECT id, file_name, timestamp, saved, title, transcription_text, post_processed_text, post_process_prompt, post_process_requested
                     FROM transcription_history
                     WHERE id < ?1
                     ORDER BY id DESC
                     LIMIT ?2",
                )?;
                let result = stmt
                    .query_map(params![cursor_id, fetch_count], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
            (None, Some(lim)) => {
                let fetch_count = (lim + 1) as i64;
                let mut stmt = conn.prepare(
                    "SELECT id, file_name, timestamp, saved, title, transcription_text, post_processed_text, post_process_prompt, post_process_requested
                     FROM transcription_history
                     ORDER BY id DESC
                     LIMIT ?1",
                )?;
                let result = stmt
                    .query_map(params![fetch_count], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
            (_, None) => {
                let mut stmt = conn.prepare(
                    "SELECT id, file_name, timestamp, saved, title, transcription_text, post_processed_text, post_process_prompt, post_process_requested
                     FROM transcription_history
                     ORDER BY id DESC",
                )?;
                let result = stmt
                    .query_map([], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
        };

        let has_more = limit.is_some_and(|lim| entries.len() > lim);
        if has_more {
            entries.pop();
        }

        Ok(PaginatedHistory { entries, has_more })
    }

    #[cfg(test)]
    fn get_latest_entry_with_conn(conn: &Connection) -> Result<Option<HistoryEntry>> {
        let mut stmt = conn.prepare(
            "SELECT
                id,
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested
             FROM transcription_history
             ORDER BY timestamp DESC
             LIMIT 1",
        )?;

        let entry = stmt.query_row([], Self::map_history_entry).optional()?;
        Ok(entry)
    }

    /// Get the latest entry with non-empty transcription text.
    pub fn get_latest_completed_entry(&self) -> Result<Option<HistoryEntry>> {
        let conn = self.get_connection()?;
        Self::get_latest_completed_entry_with_conn(&conn)
    }

    fn get_latest_completed_entry_with_conn(conn: &Connection) -> Result<Option<HistoryEntry>> {
        let mut stmt = conn.prepare(
            "SELECT
                id,
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested
             FROM transcription_history
             WHERE transcription_text != ''
             ORDER BY timestamp DESC
             LIMIT 1",
        )?;

        let entry = stmt.query_row([], Self::map_history_entry).optional()?;
        Ok(entry)
    }

    pub async fn toggle_saved_status(&self, id: i64) -> Result<()> {
        let conn = self.get_connection()?;

        // Get current saved status
        let current_saved: bool = conn.query_row(
            "SELECT saved FROM transcription_history WHERE id = ?1",
            params![id],
            |row| row.get("saved"),
        )?;

        let new_saved = !current_saved;

        conn.execute(
            "UPDATE transcription_history SET saved = ?1 WHERE id = ?2",
            params![new_saved, id],
        )?;

        debug!("Toggled saved status for entry {}: {}", id, new_saved);

        // Emit history updated event
        if let Err(e) = (HistoryUpdatePayload::Toggled { id }).emit(&self.app_handle) {
            error!("Failed to emit history-updated event: {}", e);
        }

        Ok(())
    }

    /// Persists one D3 triple to the `edits` table (migration 8,
    /// `docs/CORPUS-PLAN.md` §3).
    ///
    /// **Capture is strictly best-effort.** Every call site of this method
    /// MUST treat `Err` as non-fatal — log it and move on, exactly like
    /// `save_entry`'s existing callers do. A capture failure must never
    /// surface to the user or abort a dictation; the `edits` table is a
    /// bonus asset, not part of the user-facing path.
    pub fn record_edit(&self, record: &EditRecord) -> Result<i64> {
        let conn = self.get_connection()?;
        Self::record_edit_with_conn(&conn, record)
    }

    fn record_edit_with_conn(conn: &Connection, record: &EditRecord) -> Result<i64> {
        let ts = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO edits (
                utterance_id, ts, prior_text, spoken_command, edited_text,
                source, bundle_id, script_mode, accepted
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                &record.utterance_id,
                ts,
                &record.prior_text,
                &record.spoken_command,
                &record.edited_text,
                record.source.as_str(),
                &record.bundle_id,
                &record.script_mode,
                record.accepted,
            ],
        )?;

        Ok(conn.last_insert_rowid())
    }

    #[cfg(test)]
    fn get_edit_by_id_with_conn(conn: &Connection, id: i64) -> Result<Option<EditRecord>> {
        let record = conn
            .query_row(
                "SELECT utterance_id, prior_text, spoken_command, edited_text,
                        source, bundle_id, script_mode, accepted
                 FROM edits WHERE id = ?1",
                params![id],
                |row| {
                    let source: String = row.get("source")?;
                    let source = match source.as_str() {
                        "voice_edit" => EditSource::VoiceEdit,
                        "ax_diff" => EditSource::AxDiff,
                        "cancel" => EditSource::Cancel,
                        _ => EditSource::CustomWord,
                    };
                    Ok(EditRecord {
                        utterance_id: row.get("utterance_id")?,
                        prior_text: row.get("prior_text")?,
                        spoken_command: row.get("spoken_command")?,
                        edited_text: row.get("edited_text")?,
                        source,
                        bundle_id: row.get("bundle_id")?,
                        script_mode: row.get("script_mode")?,
                        accepted: row.get("accepted")?,
                    })
                },
            )
            .optional()?;
        Ok(record)
    }

    pub fn get_audio_file_path(&self, file_name: &str) -> PathBuf {
        self.recordings_dir.join(file_name)
    }

    pub async fn get_entry_by_id(&self, id: i64) -> Result<Option<HistoryEntry>> {
        let conn = self.get_connection()?;
        let mut stmt = conn.prepare(
            "SELECT
                id,
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested
             FROM transcription_history
             WHERE id = ?1",
        )?;

        let entry = stmt.query_row([id], Self::map_history_entry).optional()?;

        Ok(entry)
    }

    pub async fn delete_entry(&self, id: i64) -> Result<()> {
        let conn = self.get_connection()?;

        // Get the entry to find the file name
        if let Some(entry) = self.get_entry_by_id(id).await? {
            // Delete the audio file first
            let file_path = self.get_audio_file_path(&entry.file_name);
            if file_path.exists() {
                if let Err(e) = fs::remove_file(&file_path) {
                    error!("Failed to delete audio file {}: {}", entry.file_name, e);
                    // Continue with database deletion even if file deletion fails
                }
            }
        }

        // Delete from database
        conn.execute(
            "DELETE FROM transcription_history WHERE id = ?1",
            params![id],
        )?;

        debug!("Deleted history entry with id: {}", id);

        // Emit history updated event
        if let Err(e) = (HistoryUpdatePayload::Deleted { id }).emit(&self.app_handle) {
            error!("Failed to emit history-updated event: {}", e);
        }

        Ok(())
    }

    fn format_timestamp_title(&self, timestamp: i64) -> String {
        if let Some(utc_datetime) = DateTime::from_timestamp(timestamp, 0) {
            // Convert UTC to local timezone
            let local_datetime = utc_datetime.with_timezone(&Local);
            local_datetime.format("%B %e, %Y - %l:%M%p").to_string()
        } else {
            format!("Recording {}", timestamp)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::{params, Connection};

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(
            "CREATE TABLE transcription_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_name TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                saved BOOLEAN NOT NULL DEFAULT 0,
                title TEXT NOT NULL,
                transcription_text TEXT NOT NULL,
                post_processed_text TEXT,
                post_process_prompt TEXT,
                post_process_requested BOOLEAN NOT NULL DEFAULT 0
            );",
        )
        .expect("create transcription_history table");
        conn
    }

    fn insert_entry(conn: &Connection, timestamp: i64, text: &str, post_processed: Option<&str>) {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                format!("handy-{}.wav", timestamp),
                timestamp,
                false,
                format!("Recording {}", timestamp),
                text,
                post_processed,
                Option::<String>::None,
                false,
            ],
        )
        .expect("insert history entry");
    }

    #[test]
    fn get_latest_entry_returns_none_when_empty() {
        let conn = setup_conn();
        let entry = HistoryManager::get_latest_entry_with_conn(&conn).expect("fetch latest entry");
        assert!(entry.is_none());
    }

    #[test]
    fn get_latest_entry_returns_newest_entry() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "first", None);
        insert_entry(&conn, 200, "second", Some("processed"));

        let entry = HistoryManager::get_latest_entry_with_conn(&conn)
            .expect("fetch latest entry")
            .expect("entry exists");

        assert_eq!(entry.timestamp, 200);
        assert_eq!(entry.transcription_text, "second");
        assert_eq!(entry.post_processed_text.as_deref(), Some("processed"));
    }

    #[test]
    fn get_latest_completed_entry_skips_empty_entries() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "completed", None);
        insert_entry(&conn, 200, "", None);

        let entry = HistoryManager::get_latest_completed_entry_with_conn(&conn)
            .expect("fetch latest completed entry")
            .expect("completed entry exists");

        assert_eq!(entry.timestamp, 100);
        assert_eq!(entry.transcription_text, "completed");
    }

    /// Reproduces an existing, populated install upgrading forward: history's
    /// migrations plus `agent_store`'s plus the pre-migration-8 `LATE_MIGRATIONS`
    /// (i.e. everything up to and including the provenance columns, but not
    /// yet the edits tables), with a real transcription row already in place —
    /// then applies the full, current combined list on top.
    ///
    /// Forward-only and non-destructive is the hard constraint (this task's
    /// brief): the pre-existing row must survive byte-for-byte, and the new
    /// tables must exist and be usable afterward.
    #[test]
    fn migration_8_reaches_an_already_migrated_database() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");

        // Simulate a database that predates migration 8: history + agent_store
        // + only the first LATE_MIGRATIONS entry (provenance columns).
        let mut pre_migration_8: Vec<M> = MIGRATIONS.to_vec();
        pre_migration_8.extend(crate::managers::agent_store::agent_store_migrations_for_test());
        pre_migration_8.push(LATE_MIGRATIONS[0].clone());
        rusqlite_migration::Migrations::new(pre_migration_8)
            .to_latest(&mut conn)
            .expect("pre-migration-8 migrations apply");

        conn.execute(
            "INSERT INTO transcription_history
                (file_name, timestamp, saved, title, transcription_text, model, backend, language)
             VALUES ('handy-1.wav', 1, 0, 'Recording 1', 'an old clip', 'gemma-e4b', 'http-asr', 'en')",
            [],
        )
        .expect("insert a pre-migration-8 row");

        // Upgrade: the full, current combined list (includes migration 8).
        let migrations = crate::managers::agent_store::build_migrations();
        migrations
            .to_latest(&mut conn)
            .expect("migration 8 applies to an already-migrated, populated database");

        // The pre-existing row is untouched.
        let (text, model): (String, Option<String>) = conn
            .query_row(
                "SELECT transcription_text, model FROM transcription_history WHERE file_name = 'handy-1.wav'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("pre-migration-8 row still readable");
        assert_eq!(text, "an old clip");
        assert_eq!(model.as_deref(), Some("gemma-e4b"));

        // The new tables exist and are usable.
        for table in [
            "utterance_receipts",
            "edits",
            "lexicon_versions",
            "task_state",
        ] {
            let exists: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |row| row.get(0),
                )
                .unwrap_or(false);
            assert!(exists, "migration 8 must create table {table}");
        }

        // Running the combined list again (as every subsequent launch does)
        // must no-op rather than error.
        crate::managers::agent_store::build_migrations()
            .to_latest(&mut conn)
            .expect("combined list must no-op on an already-migrated database");
    }

    fn setup_conn_with_migrations() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        crate::managers::agent_store::build_migrations()
            .to_latest(&mut conn)
            .expect("run migrations");
        conn
    }

    /// The D3 triple round-trips: what is written is exactly what is read
    /// back, including the optional fields and the `source` enum's string
    /// encoding.
    #[test]
    fn edit_record_round_trips() {
        let conn = setup_conn_with_migrations();

        let record = EditRecord {
            utterance_id: Some("u_1".to_string()),
            prior_text: "the stock report".to_string(),
            spoken_command: Some("change stock to inventory".to_string()),
            edited_text: "the inventory report".to_string(),
            source: EditSource::VoiceEdit,
            bundle_id: Some("com.microsoft.VSCode".to_string()),
            script_mode: Some("roman".to_string()),
            accepted: true,
        };

        let id = HistoryManager::record_edit_with_conn(&conn, &record).expect("record edit triple");
        let fetched = HistoryManager::get_edit_by_id_with_conn(&conn, id)
            .expect("fetch edit")
            .expect("edit exists");

        assert_eq!(fetched.utterance_id, record.utterance_id);
        assert_eq!(fetched.prior_text, record.prior_text);
        assert_eq!(fetched.spoken_command, record.spoken_command);
        assert_eq!(fetched.edited_text, record.edited_text);
        assert_eq!(fetched.source, record.source);
        assert_eq!(fetched.bundle_id, record.bundle_id);
        assert_eq!(fetched.script_mode, record.script_mode);
        assert_eq!(fetched.accepted, record.accepted);
    }

    /// A capture path with no `spoken_command`/`bundle_id`/`script_mode`
    /// (e.g. the `custom_word` source) must round-trip its `None`s as `NULL`,
    /// not as empty strings or an error.
    #[test]
    fn edit_record_round_trips_with_optional_fields_absent() {
        let conn = setup_conn_with_migrations();

        let record = EditRecord {
            utterance_id: None,
            prior_text: "stock report".to_string(),
            spoken_command: None,
            edited_text: "inventory report".to_string(),
            source: EditSource::CustomWord,
            bundle_id: None,
            script_mode: None,
            accepted: false,
        };

        let id = HistoryManager::record_edit_with_conn(&conn, &record).expect("record edit triple");
        let fetched = HistoryManager::get_edit_by_id_with_conn(&conn, id)
            .expect("fetch edit")
            .expect("edit exists");

        assert_eq!(fetched.utterance_id, None);
        assert_eq!(fetched.spoken_command, None);
        assert_eq!(fetched.bundle_id, None);
        assert_eq!(fetched.script_mode, None);
        assert_eq!(fetched.source, EditSource::CustomWord);
        assert!(!fetched.accepted);
    }
}
