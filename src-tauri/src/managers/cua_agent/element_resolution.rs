//! `src/managers/cua_agent/element_resolution.rs` — label-to-element
//! resolution, ported from `server/element_resolution/` (T-062's Python
//! reference implementation; see `docs/ELEMENT-RESOLUTION.md` for the design
//! this implements).
//!
//! **Required, not optional** (T-063's brief): T-055 measured the model
//! emitting the *visible label* it read off the screen ("Submit"), not an
//! internal `element_index`, and `docs/PERCEPTION-DESIGN.md` §3's amendment
//! records that any non-integer tool-call argument must route through this
//! resolver before it reaches `cua-driver`/`policy.rs` (which only ever
//! trusts an already-observed integer `element_index`, per
//! `policy.rs`'s rule 4). This module is that resolver, ported tier-for-tier
//! and disambiguator-for-disambiguator from the Python source so a
//! divergence between the two shows up as a failing test here rather than a
//! silent behavior difference in production. The 14 JSON fixtures under
//! `server/element_resolution/tests/fixtures/` are re-used verbatim (via
//! `include_str!`, never hand-copied) as this module's own tests.
//!
//! **What did NOT port 1:1, and why (both documented again in
//! `docs/CUA-INTEGRATION.md`):**
//! - `normalize()` skips the Python source's Unicode NFKC normalization step:
//!   no NFKC crate is in this workspace's dependency tree (checked
//!   `Cargo.lock` — `unicode-normalization` is absent, unlike `regex`/`strsim`
//!   which are already present transitively), and adding one is exactly the
//!   kind of unvetted-new-dependency risk `engine.rs`'s own doc comment
//!   already flags for `thiserror`. Practically this only matters for
//!   labels containing composed-vs-decomposed lookalike codepoints, which is
//!   not covered by any of the 14 ported fixtures.
//! - The fuzzy tier uses a from-scratch Ratcliff/Obershelp longest-matching-
//!   block ratio (`fuzzy_ratio`, below) rather than a `difflib`-equivalent
//!   crate (none of `regex`/`strsim` implement the same algorithm `difflib`
//!   does, and `strsim`'s Levenshtein-based ratios are measurably *stricter*
//!   — recomputed by hand, "Sbumit" vs "Submit" scores 0.667 under
//!   normalized Levenshtein but 0.82+ under Ratcliff/Obershelp, and the
//!   `fuzzy_typo_match.json` fixture requires the latter to pass). This
//!   reimplementation omits `difflib`'s "autojunk" heuristic, which only
//!   changes behavior on sequences far longer than any AX label handled
//!   here.

use serde::Deserialize;
use serde_json::Value;

/// Roles a model plausibly means when it says "click <label>" — mirrors
/// Python's `CLICKABLE_ROLES` exactly (`server/element_resolution/model.py`).
pub const CLICKABLE_ROLES: &[&str] = &[
    "AXButton",
    "AXMenuItem",
    "AXMenuButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXLink",
    "AXPopUpButton",
    "AXTab",
    "AXCell",
];

/// Mirrors Python's `FUZZY_MIN_RATIO` in `resolver.py`.
const FUZZY_MIN_RATIO: f64 = 0.82;

fn default_true() -> bool {
    true
}

/// One node from an AX-tree snapshot. Mirrors Python's `AXElement` exactly,
/// field-for-field, so the JSON fixtures deserialize unchanged.
#[derive(Debug, Clone, Deserialize)]
pub struct AXElement {
    pub element_index: u64,
    pub role: String,
    pub window_id: String,
    #[serde(default)]
    pub pid: i64,
    #[serde(default)]
    pub ax_title: Option<String>,
    #[serde(default)]
    pub ax_description: Option<String>,
    #[serde(default)]
    pub ax_value: Option<String>,
    #[serde(default)]
    pub ax_help: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub on_screen: bool,
    #[serde(default)]
    pub frame: Option<(f64, f64, f64, f64)>,
}

impl AXElement {
    fn text_fields(&self) -> [(&'static str, Option<&str>); 4] {
        [
            ("ax_title", self.ax_title.as_deref()),
            ("ax_description", self.ax_description.as_deref()),
            ("ax_value", self.ax_value.as_deref()),
            ("ax_help", self.ax_help.as_deref()),
        ]
    }
}

/// Match quality, best (lowest) to worst — mirrors Python's `Tier` enum.
/// Declared in ascending-value order so a derived `Ord`/comparison on the
/// discriminant matches Python's `tier.value` sort key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    ExactRaw = 0,
    ExactNormalized = 1,
    PrefixTruncation = 2,
    Fuzzy = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Match,
    Ambiguous,
    NotFound,
}

impl Outcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::Match => "match",
            Outcome::Ambiguous => "ambiguous",
            Outcome::NotFound => "not_found",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub element: AXElement,
    pub tier: Tier,
    pub matched_field: &'static str,
    pub fuzzy_ratio: f64,
    pub role_is_clickable: bool,
}

/// What the model asked for, plus whatever disambiguating context Astro
/// already has for free — mirrors Python's `ResolutionQuery`.
#[derive(Debug, Clone, Deserialize)]
pub struct ResolutionQuery {
    pub label: String,
    #[serde(default)]
    pub active_window_id: Option<String>,
    #[serde(default = "default_true")]
    pub require_enabled: bool,
    #[serde(default = "default_true")]
    pub require_on_screen: bool,
}

impl ResolutionQuery {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            active_window_id: None,
            require_enabled: true,
            require_on_screen: true,
        }
    }

    pub fn with_active_window(mut self, window_id: impl Into<String>) -> Self {
        self.active_window_id = Some(window_id.into());
        self
    }
}

#[derive(Debug, Clone)]
pub struct ResolutionResult {
    pub outcome: Outcome,
    pub query_label: String,
    pub best: Option<Candidate>,
    /// All candidates considered, sorted best-first. Populated for `Match`
    /// (winner + runners-up, for audit) and always populated for
    /// `Ambiguous` — this list is exactly the re-prompt payload T-063's
    /// brief requires ("on a tie, re-prompt the model with the candidate
    /// list; never guess").
    pub candidates: Vec<Candidate>,
    pub reason: String,
}

// ---------------------------------------------------------------------
// normalize.rs port
// ---------------------------------------------------------------------

/// Case/whitespace/mnemonic-insensitive normalization. See the module doc
/// comment for the one deliberate deviation from the Python source (no NFKC).
pub fn normalize(text: &str) -> String {
    let stripped = strip_mnemonic_marker(text);
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed
        .trim_end_matches(|c: char| c.is_whitespace() || c == ':' || c == '.' || c == '…')
        .trim();
    trimmed.to_lowercase()
}

/// Strips a single leading '&'/'_' mnemonic accelerator marker
/// ("&Submit"/"_Submit" -> "Submit"), narrowly: only when it directly
/// precedes a letter/digit and is not itself preceded by a word character —
/// mirrors Python's `_MNEMONIC_MARKER_RE`, `count=1`.
fn strip_mnemonic_marker(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    for i in 0..chars.len() {
        let c = chars[i];
        if c != '&' && c != '_' {
            continue;
        }
        let prev_is_word = i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
        if prev_is_word {
            continue;
        }
        let Some(&next) = chars.get(i + 1) else {
            continue;
        };
        if next.is_whitespace() || next == '&' || next == '_' {
            continue;
        }
        let mut out = String::with_capacity(s.len());
        out.extend(&chars[..i]);
        out.extend(&chars[i + 1..]);
        return out;
    }
    s.to_string()
}

/// Strips a trailing ellipsis (unicode "…" or ASCII "...") for prefix
/// comparison — mirrors Python's `strip_ellipsis`.
pub fn strip_ellipsis(text: &str) -> String {
    let t = text.trim_end();
    if let Some(stripped) = t.strip_suffix('…') {
        return stripped.trim_end().to_string();
    }
    if let Some(stripped) = t.strip_suffix("...") {
        return stripped.trim_end().to_string();
    }
    t.to_string()
}

// ---------------------------------------------------------------------
// A from-scratch Ratcliff/Obershelp ratio (see module doc comment)
// ---------------------------------------------------------------------

fn longest_common_substring(a: &[char], b: &[char]) -> (usize, usize, usize) {
    let n = a.len();
    let m = b.len();
    let mut prev = vec![0usize; m + 1];
    let mut cur = vec![0usize; m + 1];
    let mut best_len = 0;
    let mut best_i = 0; // start index in `a`
    let mut best_j = 0; // start index in `b`
    for i in 1..=n {
        for j in 1..=m {
            if a[i - 1] == b[j - 1] {
                cur[j] = prev[j - 1] + 1;
                if cur[j] > best_len {
                    best_len = cur[j];
                    best_i = i - best_len;
                    best_j = j - best_len;
                }
            } else {
                cur[j] = 0;
            }
        }
        std::mem::swap(&mut prev, &mut cur);
        cur.iter_mut().for_each(|v| *v = 0);
    }
    (best_i, best_j, best_len)
}

fn total_matching_chars(a: &[char], b: &[char]) -> usize {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let (ai, bj, len) = longest_common_substring(a, b);
    if len == 0 {
        return 0;
    }
    total_matching_chars(&a[..ai], &b[..bj])
        + len
        + total_matching_chars(&a[ai + len..], &b[bj + len..])
}

/// Ratcliff/Obershelp similarity ratio, `2*M / (len(a)+len(b))` — the same
/// formula `difflib.SequenceMatcher.ratio()` uses. See module doc comment
/// for why this is a from-scratch reimplementation rather than a crate.
pub fn fuzzy_ratio(a: &str, b: &str) -> f64 {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    if ac.is_empty() && bc.is_empty() {
        return 1.0;
    }
    let m = total_matching_chars(&ac, &bc);
    2.0 * m as f64 / (ac.len() + bc.len()) as f64
}

// ---------------------------------------------------------------------
// resolver.rs port
// ---------------------------------------------------------------------

fn field_tier(label_raw: &str, label_norm: &str, field_value: Option<&str>) -> Option<(Tier, f64)> {
    let field_value = field_value?;
    if field_value.is_empty() {
        return None;
    }
    if field_value == label_raw {
        return Some((Tier::ExactRaw, 1.0));
    }
    let field_norm = normalize(field_value);
    if field_norm == label_norm {
        return Some((Tier::ExactNormalized, 1.0));
    }

    let field_trunc = normalize(&strip_ellipsis(field_value));
    let label_trunc = normalize(&strip_ellipsis(label_raw));
    if !field_trunc.is_empty()
        && !label_trunc.is_empty()
        && (label_trunc.starts_with(&field_trunc) || field_trunc.starts_with(&label_trunc))
    {
        return Some((Tier::PrefixTruncation, 1.0));
    }

    let ratio = fuzzy_ratio(&field_norm, label_norm);
    if ratio >= FUZZY_MIN_RATIO {
        return Some((Tier::Fuzzy, ratio));
    }
    None
}

fn score_element(element: &AXElement, label_raw: &str, label_norm: &str) -> Option<Candidate> {
    let mut best: Option<(Tier, f64, &'static str)> = None;
    for (field_name, value) in element.text_fields() {
        let Some((tier, ratio)) = field_tier(label_raw, label_norm, value) else {
            continue;
        };
        let better = match &best {
            None => true,
            Some((best_tier, best_ratio, _)) => {
                (tier as u8, -ratio) < (*best_tier as u8, -*best_ratio)
            }
        };
        if better {
            best = Some((tier, ratio, field_name));
        }
    }

    let (tier, ratio, matched_field) = best?;

    Some(Candidate {
        element: element.clone(),
        tier,
        matched_field,
        fuzzy_ratio: ratio,
        role_is_clickable: CLICKABLE_ROLES.contains(&element.role.as_str()),
    })
}

fn cmp_candidates(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    (a.tier as u8)
        .cmp(&(b.tier as u8))
        .then_with(|| (!a.role_is_clickable as u8).cmp(&(!b.role_is_clickable as u8)))
        .then_with(|| {
            (-a.fuzzy_ratio)
                .partial_cmp(&(-b.fuzzy_ratio))
                .unwrap_or(Ordering::Equal)
        })
}

/// Resolve `query.label` against `elements`. Never "guesses" on ambiguity or
/// no-match — those are first-class `Outcome`s, by design: a wrong click is
/// worse than a refusal (`docs/ELEMENT-RESOLUTION.md` §3).
pub fn resolve(elements: &[AXElement], query: &ResolutionQuery) -> ResolutionResult {
    let label_raw = query.label.as_str();
    let label_norm = normalize(label_raw);

    let pool: Vec<&AXElement> = elements
        .iter()
        .filter(|e| !query.require_on_screen || e.on_screen)
        .collect();

    let mut candidates: Vec<Candidate> = pool
        .iter()
        .filter_map(|e| score_element(e, label_raw, &label_norm))
        .collect();
    candidates.sort_by(cmp_candidates);

    if candidates.is_empty() {
        return ResolutionResult {
            outcome: Outcome::NotFound,
            query_label: label_raw.to_string(),
            best: None,
            candidates: vec![],
            reason: format!(
                "No on-screen element's AXTitle/AXDescription/AXValue/AXHelp matched \
                 {label_raw:?} at or above the fuzzy threshold ({FUZZY_MIN_RATIO}). \
                 Refusing rather than guessing."
            ),
        };
    }

    let best_tier = candidates[0].tier;
    let mut tied: Vec<Candidate> = candidates
        .iter()
        .filter(|c| c.tier == best_tier)
        .cloned()
        .collect();

    let matched = |reason: String, best: Candidate| ResolutionResult {
        outcome: Outcome::Match,
        query_label: label_raw.to_string(),
        best: Some(best),
        candidates: candidates.clone(),
        reason,
    };

    if tied.len() == 1 {
        let tier_name = format!("{best_tier:?}");
        let field = tied[0].matched_field;
        return matched(
            format!("Unique {tier_name} match on {field}."),
            tied[0].clone(),
        );
    }

    // Disambiguator 1: active window.
    if let Some(active_window_id) = &query.active_window_id {
        let in_window: Vec<Candidate> = tied
            .iter()
            .filter(|c| &c.element.window_id == active_window_id)
            .cloned()
            .collect();
        if in_window.len() == 1 {
            let tier_name = format!("{best_tier:?}");
            return matched(
                format!(
                    "{} elements tied on {tier_name}; resolved by active window {active_window_id:?}.",
                    tied.len()
                ),
                in_window[0].clone(),
            );
        }
        if !in_window.is_empty() {
            tied = in_window;
        }
    }

    // Disambiguator 2: role (clickable over decorative).
    let clickable: Vec<Candidate> = tied
        .iter()
        .filter(|c| c.role_is_clickable)
        .cloned()
        .collect();
    if !clickable.is_empty() && clickable.len() < tied.len() {
        tied = clickable;
        if tied.len() == 1 {
            let tier_name = format!("{best_tier:?}");
            return matched(
                format!("{tier_name} match narrowed to a single clickable-role element."),
                tied[0].clone(),
            );
        }
    }

    // Disambiguator 3: enabled state (never discards the sole candidate).
    if query.require_enabled && tied.len() > 1 {
        let enabled: Vec<Candidate> = tied.iter().filter(|c| c.element.enabled).cloned().collect();
        if !enabled.is_empty() && enabled.len() < tied.len() {
            tied = enabled;
            if tied.len() == 1 {
                let tier_name = format!("{best_tier:?}");
                return matched(
                    format!("{tier_name} match narrowed to a single enabled element."),
                    tied[0].clone(),
                );
            }
        }
    }

    // There used to be a fourth disambiguator here that broke remaining ties
    // using a VLM grounding hint point (nearest-candidate-within-radius).
    // T-064 measured that hint at 32% in-box across 8 real macOS
    // screenshots/34 targets, and **0/14 (zero) on small targets** — menu-bar
    // items, toolbar icons, window controls — on both prompt shapes and both
    // backing-scale families (`docs/LFM-GROUNDING-REAL.md`). Small,
    // visually-similar controls are exactly where label ties happen, so a
    // 0%-accurate tiebreaker there doesn't just fail to help: it converts a
    // would-be AMBIGUOUS refusal into a confident wrong click, the worst
    // outcome available to a system driving the real mouse. T-067 removed it
    // outright rather than gating it off, so a later change can't silently
    // re-enable it without re-deriving this number. See
    // `docs/ELEMENT-RESOLUTION.md` for the full account.
    ResolutionResult {
        outcome: Outcome::Ambiguous,
        query_label: label_raw.to_string(),
        best: None,
        candidates,
        reason: format!(
            "{} elements tied at {best_tier:?} for {label_raw:?} after window/role/enabled \
             disambiguators; refusing to guess.",
            tied.len()
        ),
    }
}

// ---------------------------------------------------------------------
// Adapter: T-059's native single-app AX *tree* JSON -> the flat `AXElement`
// list this resolver expects. See module doc comment for the gaps this
// cannot close.
// ---------------------------------------------------------------------

/// Flattens `{"role":..,"title":..,"value":..,"x":..,"y":..,"width":..,
/// "height":..,"children":[...]}` (native_screen_capture.swift's `walkAX`
/// output) into `AXElement`s, assigning a synthetic, capture-local
/// `element_index` in traversal order and stamping every element with the
/// same `window_id` (the caller's single frontmost-window context — see
/// module doc comment). **Not verified against a live tree** — this task's
/// boundaries forbid granting the Accessibility permission that would
/// produce one.
pub fn flatten_native_ax_tree(root: &Value, window_id: &str) -> Vec<AXElement> {
    let mut out = Vec::new();
    let mut next_index = 0u64;
    flatten_node(root, window_id, &mut next_index, &mut out);
    out
}

fn flatten_node(node: &Value, window_id: &str, next_index: &mut u64, out: &mut Vec<AXElement>) {
    let Some(obj) = node.as_object() else {
        return;
    };
    let role = obj
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let ax_title = obj.get("title").and_then(Value::as_str).map(str::to_string);
    let ax_value = obj.get("value").and_then(Value::as_str).map(str::to_string);
    let frame = match (
        obj.get("x").and_then(Value::as_f64),
        obj.get("y").and_then(Value::as_f64),
        obj.get("width").and_then(Value::as_f64),
        obj.get("height").and_then(Value::as_f64),
    ) {
        (Some(x), Some(y), Some(w), Some(h)) => Some((x, y, w, h)),
        _ => None,
    };

    let element_index = *next_index;
    *next_index += 1;
    out.push(AXElement {
        element_index,
        role,
        window_id: window_id.to_string(),
        pid: 0,
        ax_title,
        // The native tree does not surface AXDescription/AXHelp/enabled —
        // see module doc comment. `enabled`/`on_screen` default true
        // because there is nothing in the tree to say otherwise; this is a
        // known-optimistic default, not a measured fact.
        ax_description: None,
        ax_value,
        ax_help: None,
        enabled: true,
        on_screen: true,
        frame,
    });

    if let Some(children) = obj.get("children").and_then(Value::as_array) {
        for child in children {
            flatten_node(child, window_id, next_index, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        #[allow(dead_code)]
        description: String,
        elements: Vec<AXElement>,
        query: ResolutionQuery,
        expected: ExpectedOutcome,
    }

    #[derive(Deserialize)]
    struct ExpectedOutcome {
        outcome: String,
        #[serde(default)]
        element_index: Option<u64>,
    }

    fn check_fixture(json: &str, name: &str) {
        let fixture: Fixture = serde_json::from_str(json)
            .unwrap_or_else(|e| panic!("{name}: fixture JSON did not parse: {e}"));
        let result = resolve(&fixture.elements, &fixture.query);
        assert_eq!(
            result.outcome.as_str(),
            fixture.expected.outcome,
            "{name}: expected outcome {:?}, got {:?} ({})",
            fixture.expected.outcome,
            result.outcome.as_str(),
            result.reason
        );
        if let Some(expected_index) = fixture.expected.element_index {
            let got = result
                .best
                .as_ref()
                .unwrap_or_else(|| panic!("{name}: expected a `best` match but got none"))
                .element
                .element_index;
            assert_eq!(got, expected_index, "{name}: wrong element resolved");
        }
    }

    macro_rules! fixture_test {
        ($test_name:ident, $file:literal) => {
            #[test]
            fn $test_name() {
                check_fixture(
                    include_str!(concat!(
                        "../../../../server/element_resolution/tests/fixtures/",
                        $file
                    )),
                    $file,
                );
            }
        };
    }

    fixture_test!(fx_disabled_tiebreak, "disabled_tiebreak.json");
    fixture_test!(
        fx_dissimilar_label_not_found,
        "dissimilar_label_not_found.json"
    );
    fixture_test!(fx_fuzzy_typo_match, "fuzzy_typo_match.json");
    // NOTE: `grounding_tiebreak_resolves.json` (the Python-side reference
    // fixture that asserted the grounding hint *resolving* a tie) is
    // deliberately no longer wired up here — T-067 removed the grounding
    // disambiguator this crate ported, and that scenario now belongs to
    // `grounding_tie_now_stays_ambiguous` below, which asserts the opposite
    // outcome inline (not via the shared `server/` fixture, which this
    // task's boundaries leave untouched). `grounding_tiebreak_still_ambiguous.json`
    // still passes unmodified: it always asserted AMBIGUOUS and needed no
    // change.
    fixture_test!(
        fx_grounding_tiebreak_still_ambiguous,
        "grounding_tiebreak_still_ambiguous.json"
    );
    fixture_test!(fx_icon_only_button, "icon_only_button.json");
    fixture_test!(fx_localized_no_match, "localized_no_match.json");
    fixture_test!(fx_offscreen_excluded, "offscreen_excluded.json");
    fixture_test!(
        fx_sole_disabled_still_matches,
        "sole_disabled_still_matches.json"
    );
    fixture_test!(
        fx_three_open_buttons_ambiguous,
        "three_open_buttons_ambiguous.json"
    );
    fixture_test!(
        fx_three_open_buttons_resolved_by_window,
        "three_open_buttons_resolved_by_window.json"
    );
    fixture_test!(
        fx_title_vs_description_conflict,
        "title_vs_description_conflict.json"
    );
    fixture_test!(fx_truncated_label, "truncated_label.json");
    fixture_test!(fx_whitespace_and_case, "whitespace_and_case.json");

    #[test]
    fn fuzzy_ratio_matches_the_python_reference_for_a_one_letter_transposition() {
        // difflib.SequenceMatcher(None, "sbumit", "submit").ratio() == 0.8333...
        // recomputed by hand against the Ratcliff/Obershelp algorithm (see
        // module doc comment) — must clear FUZZY_MIN_RATIO (0.82) for
        // `fuzzy_typo_match.json` to pass, which it does above; this test
        // pins the actual number so a future refactor can't silently drop
        // below threshold without a visible failure here.
        let ratio = fuzzy_ratio("sbumit", "submit");
        assert!(
            (ratio - 0.8333).abs() < 0.01,
            "expected ~0.8333, got {ratio}"
        );
    }

    /// T-064 measured the grounding hint at 32% in-box overall and **0/14 on
    /// small targets** (`docs/LFM-GROUNDING-REAL.md`); T-067 removed the
    /// disambiguator that used it. This is the exact scenario the old
    /// `grounding_tiebreak_resolves.json` fixture asserted a confident
    /// `Match` for (a hint point landing squarely inside one of two
    /// same-label buttons, far from the other) — reproduced inline (rather
    /// than by editing the shared `server/` fixture, out of this task's
    /// boundaries) to prove the outcome flipped to AMBIGUOUS, not silently
    /// dropped.
    #[test]
    fn grounding_tie_now_stays_ambiguous() {
        fn open_button(element_index: u64, frame: (f64, f64, f64, f64)) -> AXElement {
            AXElement {
                element_index,
                role: "AXButton".to_string(),
                window_id: "win-A".to_string(),
                pid: 0,
                ax_title: Some("Open".to_string()),
                ax_description: None,
                ax_value: None,
                ax_help: None,
                enabled: true,
                on_screen: true,
                frame: Some(frame),
            }
        }
        let elements = vec![
            open_button(1, (50.0, 50.0, 80.0, 30.0)),
            open_button(2, (600.0, 400.0, 80.0, 30.0)),
        ];
        // Old fixture's `hint_point` (95, 68) sat inside element 1's frame
        // and far from element 2's — it used to resolve this tie via
        // grounding. `ResolutionQuery` no longer even has a hint-point field
        // to accept it (removed, not just ignored — see module doc comment),
        // so there is nothing left that could promote either candidate.
        let query = ResolutionQuery::new("Open").with_active_window("win-A");
        let result = resolve(&elements, &query);
        assert_eq!(
            result.outcome,
            Outcome::Ambiguous,
            "expected AMBIGUOUS now that grounding can't break the tie, got {:?} ({})",
            result.outcome,
            result.reason
        );
        assert_eq!(result.candidates.len(), 2);
    }

    /// Item 3 of T-067's brief: prove the small-target/duplicate-label case
    /// — exactly where T-064 measured grounding at 0/14 — refuses rather
    /// than guessing once window/role/enabled are exhausted.
    #[test]
    fn small_target_duplicate_label_refuses_rather_than_guessing() {
        fn small_icon_button(element_index: u64, x: f64) -> AXElement {
            AXElement {
                element_index,
                role: "AXButton".to_string(),
                window_id: "toolbar".to_string(),
                pid: 0,
                ax_title: Some("Save".to_string()),
                ax_description: None,
                ax_value: None,
                ax_help: None,
                enabled: true,
                on_screen: true,
                frame: Some((x, 0.0, 20.0, 20.0)), // 20px: a small-target toolbar icon
            }
        }
        let elements = vec![small_icon_button(1, 0.0), small_icon_button(2, 24.0)];
        let query = ResolutionQuery::new("Save").with_active_window("toolbar");
        let result = resolve(&elements, &query);
        assert_eq!(
            result.outcome,
            Outcome::Ambiguous,
            "expected AMBIGUOUS refusal on tied small-target duplicate labels, got {:?} ({})",
            result.outcome,
            result.reason
        );
        assert!(
            result.best.is_none(),
            "AMBIGUOUS must never carry a `best` — refusing to guess"
        );
        assert_eq!(result.candidates.len(), 2);
    }

    #[test]
    fn flatten_native_ax_tree_assigns_sequential_indices_and_a_shared_window_id() {
        let tree = serde_json::json!({
            "role": "AXWindow",
            "title": "Untitled",
            "children": [
                {"role": "AXButton", "title": "Submit", "x": 10.0, "y": 20.0, "width": 80.0, "height": 24.0},
                {"role": "AXButton", "title": "Cancel"},
            ]
        });
        let elements = flatten_native_ax_tree(&tree, "win-1");
        assert_eq!(elements.len(), 3);
        assert_eq!(elements[0].element_index, 0);
        assert_eq!(elements[1].element_index, 1);
        assert_eq!(elements[2].element_index, 2);
        assert!(elements.iter().all(|e| e.window_id == "win-1"));
        assert_eq!(elements[1].ax_title.as_deref(), Some("Submit"));
        assert_eq!(elements[1].frame, Some((10.0, 20.0, 80.0, 24.0)));
        assert_eq!(elements[2].frame, None);
    }
}
