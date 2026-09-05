//! `src/managers/cua_agent/transcript.rs` — one JSONL file per run, per
//! `docs/AGENT-LOOP.md` §6. Logging is best-effort and never itself a
//! stopping condition: a write failure here must not abort the run.
//!
//! **Deviation from `docs/AGENT-LOOP.md`'s sketch:** the design ties
//! `TranscriptWriter::new` to an `AppHandle` (via
//! `crate::portable::app_data_dir`). This constructor instead takes a plain
//! `&Path` for the run's JSONL file, so `transcript.rs` is unit-testable with
//! a `tempfile::TempDir` and has no Tauri dependency of its own — the
//! `AppHandle` → path resolution (`app_data_dir(app_handle)?.join(
//! "cua_agent_runs").join(format!("{run_id}.jsonl"))`) belongs to whichever
//! manager wires this into `lib.rs` next, not to this module. `turn_loop.rs`
//! does not currently call this writer at all (see the doc addendum) — it is
//! provided as the logging seam `docs/AGENT-LOOP.md` §6 specifies, ready to
//! be threaded through `TurnLoop` once that wiring lands.

use std::io::Write;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(tag = "kind")]
pub enum TranscriptEvent {
    RunStarted {
        goal: String,
        ts: DateTime<Utc>,
    },
    Perceive {
        step: u32,
        pid: u64,
        window_id: u64,
    },
    Decide {
        step: u32,
        engine_turn: Value,
    },
    ToolCallRequested {
        step: u32,
        call_id: String,
        name: String,
        arguments: Value,
    },
    ToolCallRejected {
        step: u32,
        call_id: String,
        reason: String,
    },
    ToolCallResult {
        step: u32,
        call_id: String,
        ok: bool,
        summary: String,
    },
    ConfirmationRequested {
        step: u32,
        summary: String,
    },
    ConfirmationResolved {
        step: u32,
        approved: bool,
    },
    /// T-087: `engine.generate()` failed with a retryable
    /// (`EngineError::Transport`) error and is about to sleep `delay_ms`
    /// before trying again — see `retry.rs`. Never emitted for a terminal
    /// (`EngineError::Malformed`) error, which fails the step immediately
    /// with no retry at all.
    Retry {
        step: u32,
        attempt: u32,
        delay_ms: u64,
        detail: String,
    },
    /// T-088: `budget::maybe_compact` folded the oldest turns into a summary
    /// message this step, because the approximate prompt-token count reached
    /// `compaction_threshold_ratio * context_window` — see `budget.rs`.
    Compaction {
        step: u32,
        kept_messages: usize,
    },
    RunStopped {
        reason: String,
        ts: DateTime<Utc>,
    },
    UserAborted {
        step: u32,
        ts: DateTime<Utc>,
    },
    TransportError {
        detail: String,
        ts: DateTime<Utc>,
    },
}

pub struct TranscriptWriter {
    file: std::fs::File,
}

impl TranscriptWriter {
    /// Opens (creating parent directories as needed) an append-only JSONL
    /// file at `path`. Fails loudly at construction time (a run that can't
    /// even open its own log file is worth surfacing), but every subsequent
    /// [`Self::log`] call is best-effort per the module doc comment.
    pub fn new(path: &Path) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        Ok(Self { file })
    }

    /// Best-effort; a logging failure must never abort the run itself.
    pub fn log(&mut self, event: &TranscriptEvent) {
        let Ok(mut line) = serde_json::to_string(event) else {
            log::warn!("cua_agent transcript: failed to serialize an event");
            return;
        };
        line.push('\n');
        if let Err(e) = self.file.write_all(line.as_bytes()) {
            log::warn!("cua_agent transcript: failed to write an event: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_appended_as_one_json_object_per_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runs").join("run-1.jsonl");
        let mut writer = TranscriptWriter::new(&path).expect("should create parent dirs and open");
        writer.log(&TranscriptEvent::RunStarted {
            goal: "save the doc".to_string(),
            ts: Utc::now(),
        });
        writer.log(&TranscriptEvent::ToolCallRejected {
            step: 0,
            call_id: "c1".to_string(),
            reason: "raw coordinate".to_string(),
        });
        let contents = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines.len(), 2);
        for line in lines {
            let parsed: Value = serde_json::from_str(line).expect("each line is one JSON object");
            assert!(parsed.get("kind").is_some());
        }
    }
}
