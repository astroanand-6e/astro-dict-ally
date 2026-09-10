# Astro — Project Summary

**Repository:** `/Users/anand/Github_project_portfolio/astro_dict_ally`
**Origin:** `git@github.com:astroanand-6e/astro-dict-ally.git`
**Upstream (fork parent):** `https://github.com/cjpais/Handy.git`
**Working branch:** `astro` (never `main` — `main` is still upstream Handy)
**Tip at time of writing:** `905ab05`
**Total commits on `astro`:** 101

Astro is a Tauri 2.x (Rust + React) macOS dictation app, forked from Handy, being
extended into a fully on-device **code-switching** assistant: Hindi/Gujarati/English
speech in, and — as of this work — a computer-use agent that can see and drive the
screen.

**Hard product constraint throughout: fully on-device. No audio leaves the machine.**
No cloud ASR or TTS path was ever proposed or accepted.

---

## 1. What was accomplished, in four arcs

### Arc 1 — Make the app actually installable and honest (T-001 → T-016)

The app was a fork that still called itself Handy, couldn't start its own ASR server,
and whose docs taught defects as if they were live behaviour.

- Brought the **ASR server into the repo** so the model works on a fresh machine
  (`c94e222`), pinned its deps, and fixed the config that prevented it starting at all.
- Made **HTTP ASR backends pluggable** instead of one hardcoded server (`30530a6`).
- Fixed **code signing so rebuilds stop dropping TCC grants** (`a3f571c`, `354b600`) —
  previously every rebuild forced re-granting Screen Recording and Accessibility.
- Stopped shipping one developer's signing identity; renamed the binary to Astro
  (`0bc6061`), replaced the tray art (`839bd3f`), wrote Astro's own README (`31a5196`).
- **Refused to adopt a foreign ASR server** that can't prove it's Astro's (`ab7008b`) —
  a port collision previously attached silently to whatever was listening.
- Authenticated the local ASR endpoint (`ced2e6e`).
- Corrected stale claims in `HANDOFF.md` and the Obsidian notes so they stopped
  documenting fixed bugs as current.

### Arc 2 — Build the evaluation apparatus (T-017 → T-035)

Nothing could be claimed about code-switching accuracy without a corpus and a scorer.

- **Triaged 631 real dictation clips** into a candidate pool (`ab62971`).
- Built a **reference-free code-switch benchmark** across 4 locally-cached ASR models
  (`fd7fdc8`), later adding the shipping backend as a 5th contender plus a corpus
  reproducibility check (`6b02a29`).
- Wrote a **code-switch-aware scorer** and fixed the orthography policy (`a0e6fb1`).
- Added **provenance recording** — every transcription now records which model, engine
  and language produced it (`72ce141`).
- Built the **E1 hand-transcription worksheet** for the 27-clip disagreement set
  (`22ea0a5`) and a **read-aloud recording harness** for the gold set (`829a853`).
- Built a **two-speaker split** (Anand + Rishi) for the elicitation set (`72bb33d`) —
  23-utterance shared core plus a 48-utterance tail, 17 tests passing.
- Shipped a **local static site** visualising the benchmark (`babb5ff`).
- Wrote and then **executed** a clean-room fresh-install runbook on a second Mac
  (`26e41c5`, `1dcdcd6`), correcting three README traps found in the process
  (`8e7c579`) — including one teaching a macOS build that revokes permissions.

### Arc 3 — Model tab and download UX (T-036)

- **Real Download button, live progress, auto-load** for code-switch backends
  (`54c49e1`), with indeterminate progress kept out of onboarding (`12e64fb`).

### Arc 4 — The computer-use (CUA) agent (T-038 → T-054)

This arc specified an entire on-device screen agent end to end. **It is design and
research; no agent loop has been implemented yet.**

| Layer             | Decision                                                      | Doc                               |
| ----------------- | ------------------------------------------------------------- | --------------------------------- |
| Brain (48GB tier) | Gemma 4 12B, MLX 4-bit, 256K ctx                              | `CUA-BRAIN.md`                    |
| Brain (16GB tier) | LFM2.5-VL-3B, MLX 4-bit, 2.2GB                                | `LFM-VLM-EVAL.md`                 |
| Eyes              | Screenshot default (~978 tok), AX tree on demand (~47.5k tok) | `PERCEPTION-DESIGN.md`            |
| Prior art         | Peekaboo's traversal budget + truncation-as-data              | `PEEKABOO-PERCEPTION.md`          |
| Hands             | `cua-driver` (upstream MIT `trycua/cua`)                      | `CUA-RUNTIME.md`, `CUA-WIRING.md` |
| Loop              | MCP client + `InferenceEngine` trait                          | `AGENT-LOOP.md`                   |
| MCP facts         | Framing, schemas, safety corrections                          | `MCP-SURFACE.md`                  |
| Voice out         | Chatterbox Multilingual + Indic LoRA                          | `TTS-TRACK.md`, `TTS-BAKEOFF.md`  |
| Memory            | Two-tier budget                                               | `MEMORY-BUDGET.md`                |

The only **code** shipped in this arc: `cua-driver` wired into the Rust backend as a
manager (`69dd92b`) — `src-tauri/src/managers/cua_driver.rs` with binary resolution,
lifecycle, a `Drop` that kills the child, and a `take_stdio()` seam; plus
`cua_driver_enabled` / `cua_driver_binary_path` settings, both defaulting off.

---

## 2. Task ledger

**47 done · 4 todo · 3 blocked**

### Done

| ID    | Title                                                           |
| ----- | --------------------------------------------------------------- |
| T-001 | Review the GitHub project board                                 |
| T-002 | ASR server cannot start with its own default config             |
| T-003 | Regenerate/merge stale `src/bindings.ts`                        |
| T-004 | App still identifies as 'handy' → rebuild + reinstall           |
| T-006 | Ad-hoc signing drops TCC grants on every rebuild                |
| T-007 | Prune two stale worktrees                                       |
| T-008 | Correct stale claims in the Obsidian notes                      |
| T-009 | Commit `HANDOFF.md` — 49KB of untracked context                 |
| T-011 | Decide whether anything on `origin/rishi` is worth taking       |
| T-012 | ASR port collision silently attaches to a foreign server        |
| T-013 | Stale `wispr` doc comments desync `bindings.ts`                 |
| T-014 | Restart the user's conda wispr server                           |
| T-015 | Activity tab shows seeded test fixtures, not real runs          |
| T-016 | Correct 5 stale decisions in the Obsidian vault                 |
| T-017 | Triage 630 real dictation recordings into an eval pool          |
| T-018 | Gap-analyse the existing wispr-local benchmark harness          |
| T-020 | Record model/backend/language provenance per transcription      |
| T-021 | Reference-free code-switch benchmark of 4 ASR models            |
| T-023 | Add incumbent gemma-e4b-4bit + corpus reproducibility           |
| T-025 | Build the E1 transcription worksheet (27-clip set)              |
| T-026 | Clean-room audit + fresh-install runbook                        |
| T-027 | Decide signing path + confirm Rishi's hardware                  |
| T-028 | Recording harness for the read-aloud gold set                   |
| T-029 | Local static site visualising the benchmark                     |
| T-030 | Execute + prove the fresh-install path                          |
| T-031 | Fix three README traps found by the install audit               |
| T-032 | Confirm Rishi's languages + split shape                         |
| T-033 | Integration report: gbrain + auto-company into the hive         |
| T-034 | Push `astro` to origin                                          |
| T-036 | Model tab: Download button, progress, auto-load                 |
| T-037 | Two-speaker split for the elicitation set                       |
| T-038 | Refresh the Clicky-Astro integration plan                       |
| T-039 | Pick the local VLM brain for the CUA harness                    |
| T-040 | TTS track: swappable protocol + code-switch engine              |
| T-041 | Phase 5 CUA: find the open computer-use runtime path            |
| T-042 | Fork choice: `clicky-astro` vs `openclicky`                     |
| T-043 | Reconcile `clicky_client.rs` against Clicky's real routes       |
| T-044 | Wire the loop: route utterances to `/ask`, `/capture`, `/point` |
| T-045 | Stand up cua-driver and wire it to the brain                    |
| T-047 | Evaluate Perplexity `lily` + Spark-X2.5-4B                      |
| T-048 | Peekaboo: how it gives a model app context                      |
| T-049 | Perception design: what Astro feeds the model                   |
| T-050 | Agent loop harness: MCP client, turn loop, refusal path         |
| T-051 | LFM VLM as the CUA brain: verify or kill                        |
| T-052 | TTS bake-off on quality AND efficiency                          |
| T-053 | Two-tier memory budget: M5 Pro 48GB vs M4 16GB                  |
| T-054 | De-risk T-046: confirm cua-driver's real MCP surface            |

### Todo (unowned)

| ID    | Title                                                     | Note                                |
| ----- | --------------------------------------------------------- | ----------------------------------- |
| T-019 | Code-switched baseline sweep                              | Target: beat Srota's 15.85%         |
| T-024 | E1 pass 1 — hand-transcribe the 27-clip set               | **Needs the human**                 |
| T-035 | Reconcile auto-company/gbrain records with the hive board |                                     |
| T-046 | Build the MCP client half                                 | Designed + de-risked; **needs TCC** |

### Blocked

| ID    | Title                                  | Blocker                                                 |
| ----- | -------------------------------------- | ------------------------------------------------------- |
| T-005 | GitHub default branch `main` → `astro` | `gh` token stale; needs `gh auth refresh -h github.com` |
| T-010 | Tray icon redesign                     | Parked by the human; all candidates rejected            |
| T-022 | Switch Astro to the in-repo ASR server | Needs published weights                                 |

---

## 3. Changes made in the repository

### New Rust code

- `src-tauri/src/managers/cua_driver.rs` — `CuaDriverClient`: override → env →
  bundled → well-known-path resolution, `ensure_running()`/`is_running()`, `Drop`
  that kills the child, `take_stdio()` seam for the future MCP client.
- `src-tauri/src/settings.rs` — `cua_driver_enabled` (default **false**),
  `cua_driver_binary_path` (default `""`).

### Fixed in Rust / Swift-adjacent

- Stable code signing (TCC grants survive rebuilds).
- ASR server ownership check (refuses foreign servers on the port).
- Pluggable HTTP ASR backends; authenticated local ASR endpoint.
- Shared migration list (second launch no longer crashes).
- Tray model reload after the idle timer unloads it.
- Accessibility permission re-check on focus regain.

### Frontend

- Model tab Download button, live/indeterminate progress, auto-load.
- Activity tab uses generated binding types; pagination call corrected.
- Agent session store + Activity audit trail.

### Python / eval (`eval/`)

- In-repo ASR server + pinned deps + venv ignored.
- Corpus triage, code-switch-aware scorer, orthography policy.
- Reference-free benchmark across 5 backends + reproducibility check.
- E1 worksheet, read-aloud recording harness, two-speaker split (17 tests pass).
- Local static results site.

### Documentation (`docs/`)

`AGENT-LOOP.md` · `CLICKY-INTEGRATION.md` · `CUA-BRAIN.md` · `CUA-RUNTIME.md` ·
`CUA-WIRING.md` · `FRESH-INSTALL.md` · `LFM-VLM-EVAL.md` · `LILY-EVAL.md` ·
`MCP-SURFACE.md` · `MEMORY-BUDGET.md` · `PEEKABOO-PERCEPTION.md` ·
`PERCEPTION-DESIGN.md` · `PROVENANCE.md` · `TTS-BAKEOFF.md` · `TTS-TRACK.md`

---

## 4. Findings that changed the plan

1. **Phases 0–2 of the original integration plan were already ~85–90% built** and
   merely renamed. Implementing from the plan verbatim would have conflicted with
   live code.
2. **The "closed" 23MB `ClickyComputerUseRuntime` is upstream MIT `cua-driver`**,
   already on disk. No reimplementation needed.
3. **Gemma 4 12B's 256K context dissolved the context gate.** Pruning became a
   throughput lever, not a survival requirement.
4. **`lily` (Perplexity) is unusable**: requires Apple GPU family 10+ (M5 and newer)
   and macOS 26+ — M4 is family 9 — _and_ its API rejects both images and `tools`.
   Two independent disqualifiers.
5. **Spark-X2.5-4B is text-only.** Cannot read a screenshot. Its benchmarks measure
   tool-call syntax and planning; none measure UI grounding.
6. **LFM2.5-VL-3B has real ScreenSpot-v2 numbers** (Desktop 78.7 / Mobile 81.2 /
   Web 82.2) — more published UI-grounding evidence than Gemma 4 12B has on file.
   Licence is **LFM Open License v1.0, not Apache-2.0** ($10M/yr revenue threshold).
7. **Astro is now a two-tier product.** `CUA-BRAIN.md`'s 16GB table compared
   brain+ASR+KV against _total_ RAM without subtracting TTS, the macOS floor, or the
   app process. Counted properly, the large-brain config does not fit, and even LFM at
   2.2GB leaves near-zero KV room. **A smaller model alone does not rescue the 16GB
   tier** — it needs a companion policy.
8. **Chatterbox has an Apple Silicon memory leak** (~222–800MB per generation,
   issue #218) and no official Apple Silicon build. On a 16GB machine where brain +
   ASR already commit 11.5GB, a per-utterance leak is fatal. If the soak test fails
   there is **zero fallback** with Gujarati + voice cloning.
9. **Astro's client-side tool filter is load-bearing.** The coordinate/drag block is
   server-side but lives in a _Clicky-specific_ `ToolPolicy` module, not proven present
   in a plain `trycua/cua` build. Never trim the client filter as redundant.
10. **`take_stdio()` returns sync handles** while the designed `McpClient` needs tokio
    async ones. Switching `cua_driver.rs` to `tokio::process::Command` is T-046's
    first task.
11. **No model evaluated — roughly ten — has any mid-utterance code-switching
    evidence.** Every "200+ languages" claim lacked Indic specifics. This is the
    product's core differentiator and must be demonstrated, not inherited.

---

## 5. Open decisions for the human

1. **Does the 16GB tier ship?** Gates the Chatterbox soak test and the `hardware_tier`
   setting.
2. **Grant TCC?** T-046 is designed and de-risked but cannot be verified against a live
   driver without it. Exact tool JSON-Schema types are the one thing static inspection
   could not recover.
3. **`gh auth refresh -h github.com`** — token stale, blocking T-005.
4. **Rishi's M4 unified memory** — unconfirmed; decides whether Tier B is 16GB or 24GB.
5. **The 3-part TTS listening spike** — now 4-part, with the leak soak test added.

---

## 6. Standing constraints

- Fully on-device; no audio leaves the machine.
- Workers commit **locally only** — never push. God is the sole integrator.
- Base branch is `astro`, never `main`.
- macOS builds use `bun run build:macos`, never bare `bun run tauri build`.
- Never run `xcodebuild` from a terminal — it invalidates TCC.
- Never execute `cua-driver` to probe it: it ignores flags including `--help` and
  launches, reaching for TCC.
- `history.db`, `recordings/` and `settings_store.json` are live user data: read-only.
- Do not merge or cherry-pick `origin/rishi` — predates the HTTP-ASR work.
- No WER may be computed or reported until human reference transcripts exist.
