//! Deterministic "open <app>" fast path.
//!
//! Dictating "notes kholo" or "open terminal" should launch the app in well
//! under 500 ms, WITHOUT calling an LLM. The LLM is only the fallback when
//! this matcher isn't confident (`resolve` returns `None`).
//!
//! The routing table (normalized app name -> bundle id) is generated once,
//! offline, by `scripts/generate-app-routes.py`, which reads every app's
//! `Contents/Info.plist` directly via Python's `plistlib` rather than
//! shelling out to `osascript`. Measured on the dev machine:
//!   - plist reads: 119 apps in 54 ms total
//!   - `osascript "id of app X"`: 30-50 ms PER APP (would be seconds for the
//!     whole catalog)
//! So bundle-id resolution never happens at request time; this module only
//! loads the prebuilt JSON table and matches against it.
//!
//! Runtime costs (measured):
//!   - table match: ~0.024 ms mean
//!   - `open -g -b <bundle-id>` dispatch: ~44.5 ms
//!   - total fast path: ~45 ms
//!
//! `-g` is required on `open` — it launches in the background and does not
//! steal focus, which matters because the user is still mid-dictation.

use log::warn;
use once_cell::sync::OnceCell;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::process::Command;
use tauri::{AppHandle, Manager};

/// Fuzzy matches below this similarity score are treated as "no match" and
/// should escalate to the LLM fallback rather than guess.
const FUZZY_CUTOFF: f64 = 0.72;

/// Prefix verbs stripped from the front of a transcript before matching.
/// Covers English and Hinglish/Gujlish "open X" phrasing.
const PREFIX_VERBS: &[&str] = &["open", "launch", "start", "run", "khol", "kholo", "chalu"];

/// Suffix verbs/phrases stripped from the end of a transcript, longest-first
/// so e.g. "chalu karo" is stripped as one unit rather than leaving a
/// dangling "chalu". Hinglish/Gujlish frequently puts the verb AFTER the
/// object ("notes kholo", "terminal chalu karo", "zoom kholna"), so prefix
/// stripping alone silently misses all of these.
const SUFFIX_VERBS: &[&str] = &[
    "chalu karo",
    "open karo",
    "start karo",
    "kar do",
    "kholna",
    "kholo",
    "khol",
    "chala",
];

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct AppRoute {
    pub bundle_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    Exact,
    Fuzzy,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct AppRouteMatch {
    pub bundle_id: String,
    pub name: String,
    pub kind: MatchKind,
    /// Similarity score in [0, 1]; 1.0 for exact matches.
    pub score: f64,
}

type RouteTable = HashMap<String, AppRoute>;

static ROUTE_TABLE: OnceCell<RouteTable> = OnceCell::new();

/// Load (and cache) the app-routes.json resource. Returns an empty table
/// (rather than erroring) if the resource is missing, so a stale/failed
/// generation degrades to "no fast path" instead of crashing app launch.
fn load_route_table(app: &AppHandle) -> &'static RouteTable {
    ROUTE_TABLE.get_or_init(|| {
        let path = match app.path().resolve(
            "resources/app-routes.json",
            tauri::path::BaseDirectory::Resource,
        ) {
            Ok(p) => p,
            Err(e) => {
                warn!("app_router: failed to resolve app-routes.json path: {}", e);
                return RouteTable::new();
            }
        };

        match std::fs::read_to_string(&path) {
            Ok(contents) => match serde_json::from_str::<RouteTable>(&contents) {
                Ok(table) => table,
                Err(e) => {
                    warn!("app_router: failed to parse {}: {}", path.display(), e);
                    RouteTable::new()
                }
            },
            Err(e) => {
                warn!("app_router: failed to read {}: {}", path.display(), e);
                RouteTable::new()
            }
        }
    })
}

/// Lowercase, keep only alphanumerics and spaces, collapse whitespace, trim.
/// Mirrors the normalization used by the generator script so keys line up.
fn normalize(input: &str) -> String {
    let lowered = input.to_lowercase();
    let filtered: String = lowered
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect();
    filtered.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strip a leading verb, if present, returning the remainder trimmed.
fn strip_prefix_verb(normalized: &str) -> String {
    for verb in PREFIX_VERBS {
        if let Some(rest) = normalized.strip_prefix(verb) {
            if rest.is_empty() || rest.starts_with(' ') {
                return rest.trim().to_string();
            }
        }
    }
    normalized.to_string()
}

/// Strip a trailing verb/phrase, if present, checking longest phrases first
/// so multi-word suffixes ("chalu karo") aren't left partially stripped.
fn strip_suffix_verb(normalized: &str) -> String {
    let mut sorted: Vec<&&str> = SUFFIX_VERBS.iter().collect();
    sorted.sort_by_key(|v| std::cmp::Reverse(v.len()));
    for verb in sorted {
        if let Some(rest) = normalized.strip_suffix(verb) {
            if rest.is_empty() || rest.ends_with(' ') {
                return rest.trim().to_string();
            }
        }
    }
    normalized.to_string()
}

/// Similarity ratio in [0, 1] derived from Levenshtein distance, using the
/// same `strsim` dependency already used elsewhere in this crate
/// (`audio_toolkit/text.rs`) rather than adding a new one.
fn similarity(a: &str, b: &str) -> f64 {
    let max_len = a.chars().count().max(b.chars().count());
    if max_len == 0 {
        return 1.0;
    }
    let dist = strsim::levenshtein(a, b);
    1.0 - (dist as f64 / max_len as f64)
}

/// Resolve a dictated transcript to an app route, if confident.
///
/// Strips prefix AND suffix verbs (Hinglish/Gujlish frequently places the
/// verb after the object), then tries an exact key match, then falls back
/// to fuzzy matching against every table entry with cutoff `FUZZY_CUTOFF`.
/// Returns `None` when nothing clears the cutoff, signalling callers to
/// escalate to the LLM instead of guessing.
pub fn resolve(app: &AppHandle, transcript: &str) -> Option<AppRouteMatch> {
    let table = load_route_table(app);
    resolve_with_table(table, transcript)
}

fn resolve_with_table(table: &RouteTable, transcript: &str) -> Option<AppRouteMatch> {
    let normalized = normalize(transcript);
    if normalized.is_empty() {
        return None;
    }

    let stripped_prefix = strip_prefix_verb(&normalized);
    let candidate = strip_suffix_verb(&stripped_prefix);
    if candidate.is_empty() {
        return None;
    }

    if let Some(route) = table.get(&candidate) {
        return Some(AppRouteMatch {
            bundle_id: route.bundle_id.clone(),
            name: route.name.clone(),
            kind: MatchKind::Exact,
            score: 1.0,
        });
    }

    let mut best: Option<(f64, &AppRoute)> = None;
    for (key, route) in table.iter() {
        let score = similarity(&candidate, key);
        if best
            .map(|(best_score, _)| score > best_score)
            .unwrap_or(true)
        {
            best = Some((score, route));
        }
    }

    best.and_then(|(score, route)| {
        if score >= FUZZY_CUTOFF {
            Some(AppRouteMatch {
                bundle_id: route.bundle_id.clone(),
                name: route.name.clone(),
                kind: MatchKind::Fuzzy,
                score,
            })
        } else {
            None
        }
    })
}

/// Launch an app in the background (does not steal focus from the app the
/// user is dictating into). `-g` is required — do not drop it.
pub fn launch(bundle_id: &str) -> Result<(), String> {
    Command::new("open")
        .args(["-g", "-b", bundle_id])
        .status()
        .map_err(|e| format!("failed to spawn `open -g -b {}`: {}", bundle_id, e))
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(format!(
                    "`open -g -b {}` exited with status {}",
                    bundle_id, status
                ))
            }
        })
}

// ============================================================================
// Tauri commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub fn resolve_app_route(
    app: AppHandle,
    transcript: String,
) -> Result<Option<AppRouteMatch>, String> {
    Ok(resolve(&app, &transcript))
}

#[tauri::command]
#[specta::specta]
pub fn launch_app_route(bundle_id: String) -> Result<(), String> {
    launch(&bundle_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_table() -> RouteTable {
        let mut table = RouteTable::new();
        table.insert(
            "notes".to_string(),
            AppRoute {
                bundle_id: "com.apple.Notes".to_string(),
                name: "Notes".to_string(),
            },
        );
        table.insert(
            "terminal".to_string(),
            AppRoute {
                bundle_id: "com.apple.Terminal".to_string(),
                name: "Terminal".to_string(),
            },
        );
        table.insert(
            "zoom".to_string(),
            AppRoute {
                bundle_id: "us.zoom.xos".to_string(),
                name: "zoom.us".to_string(),
            },
        );
        table
    }

    #[test]
    fn exact_match() {
        let table = test_table();
        let m = resolve_with_table(&table, "open terminal").expect("should match");
        assert_eq!(m.bundle_id, "com.apple.Terminal");
        assert_eq!(m.kind, MatchKind::Exact);
    }

    #[test]
    fn hinglish_suffix_notes_kholo() {
        let table = test_table();
        let m = resolve_with_table(&table, "notes kholo").expect("should match");
        assert_eq!(m.bundle_id, "com.apple.Notes");
        assert_eq!(m.kind, MatchKind::Exact);
    }

    #[test]
    fn hinglish_suffix_terminal_chalu_karo() {
        let table = test_table();
        let m = resolve_with_table(&table, "terminal chalu karo").expect("should match");
        assert_eq!(m.bundle_id, "com.apple.Terminal");
        assert_eq!(m.kind, MatchKind::Exact);
    }

    #[test]
    fn hinglish_suffix_zoom_kholna_fuzzy() {
        let table = test_table();
        let m = resolve_with_table(&table, "zoom kholna").expect("should match");
        assert_eq!(m.bundle_id, "us.zoom.xos");
    }

    #[test]
    fn double_typo_misses_at_cutoff() {
        let table = test_table();
        let m = resolve_with_table(&table, "opne teminal");
        assert!(
            m.is_none(),
            "double-typo transcript should miss the fuzzy cutoff and escalate to the LLM"
        );
    }

    #[test]
    fn empty_input_returns_none() {
        let table = test_table();
        assert!(resolve_with_table(&table, "").is_none());
        assert!(resolve_with_table(&table, "   ").is_none());
    }
}
