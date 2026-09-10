# Two-tier memory budget: M5 Pro 48GB vs M4 16GB — T-053

Architecture card, not a survey. Astro now has two real hardware targets that are not
the same product:

- **Tier A — dev machine:** M5 Pro, 48GB unified memory, Apple GPU family 10,
  macOS 26-capable.
- **Tier B — Rishi's machine:** M4 MacBook, 16GB unified memory, Apple GPU family 9.

`docs/CUA-BRAIN.md` §4 already flagged the 16GB config as **~13.5–15.5GB for brain +
ASR + KV cache alone, "tight — no other apps, no margin. Not recommended."** — and that
figure didn't yet include macOS's own floor, the Astro app process, or TTS. This card
adds those in, gives both tiers a full table, and states a policy. Nothing here was
measured; every number is either restated from an existing doc (cited) or a clearly
labelled estimate/assumption. This budget is **parameterised on brain size** — T-051
(LFM as the small-tier VLM) is in flight and treated as unresolved throughout; both a
large-brain and small-brain row are carried so neither answer invalidates this doc.

## 0. Inputs, cited

| Component                                                                     | Figure                                                                            | Source                                                                                         |
| ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Gemma 4 12B, MLX 4-bit                                                        | 6.3 GB resident (measured)                                                        | `docs/CUA-BRAIN.md` §2                                                                         |
| Gemma 4 12B, MLX 8-bit                                                        | ~12 GB (not measured; ~2x the 4-bit figure, extrapolated here, not in source doc) | extrapolated from `CUA-BRAIN.md` §2's 4-bit measurement                                        |
| LFM2.5-VL-3B, MLX 4-bit                                                       | 2.2 GB resident (measured), 128,000 max context                                   | `docs/CUA-BRAIN.md` §2                                                                         |
| Astro ASR (code-switch model)                                                 | 5.18 GB resident (task-stated figure, treated as authoritative)                   | `docs/CUA-BRAIN.md` §4                                                                         |
| TTS — Chatterbox Multilingual 0.5B                                            | ~3 GB (MIT, already downloaded per the repo's own handoff doc)                    | `docs/TTS-TRACK.md` line 154                                                                   |
| Skill/system prompt                                                           | ~10,900 tokens, one-time per session (not per-turn)                               | `docs/CUA-BRAIN.md` §3, restated in `docs/PERCEPTION-DESIGN.md` §4                             |
| Per-turn cost, typical (screenshot only)                                      | ~978 tokens                                                                       | `docs/PERCEPTION-DESIGN.md` §4                                                                 |
| Per-turn cost, worst case (screenshot + full AX tree)                         | ~48,478 tokens                                                                    | `docs/PERCEPTION-DESIGN.md` §4                                                                 |
| Per-turn cost, mixed realistic rate (1 tree-fetch per 5 turns)                | ~10,478 tokens/turn avg                                                           | `docs/PERCEPTION-DESIGN.md` §4                                                                 |
| Turns before a 256K window fills, mixed realistic rate                        | ~24 turns (≈251,244 tokens used)                                                  | `docs/PERCEPTION-DESIGN.md` §4 — "the number this design should actually be evaluated against" |
| KV cache @ ~60K tokens, Gemma 4 12B                                           | "+2–4 GB (rough)" — order-of-magnitude only, not runtime-verified                 | `docs/CUA-BRAIN.md` §4–§5                                                                      |
| `lily` (unrelated Qwen inference server, T-047) gates on Apple GPU family 10+ | M4 = family 9, cannot run `lily` regardless of memory                             | `docs/LILY-EVAL.md` §1–2                                                                       |

**TTS pick is itself in flight** (T-052 is re-opening Chatterbox vs Kokoro/Piper/XTTS/F5/
CSM on "resident memory and time-to-first-audio" per `tasks.json`) — the 3GB Chatterbox
figure is this doc's placeholder, not a locked number. If T-052 lands on something
smaller (e.g. Kokoro-82M, ONNX, sub-1GB class per its own params count in
`docs/TTS-TRACK.md` line 153), every total below that includes TTS gets easier, not
harder — this card is conservative by using the current, larger pick.

**Assumptions this card is making that no source doc states** (flagged per the task's
requirement to mark macOS's own floor as an assumption):

- **macOS + WindowServer + background daemons floor: assumed 4–6 GB.** Not sourced from
  any Astro doc or measured on either machine — this is general Apple Silicon operating
  experience, not a project figure. Treated as roughly flat across both tiers (a 16GB
  machine doesn't get a _smaller_ OS floor just because it has less RAM to spare — if
  anything real-world 16GB Macs run tighter because Spotlight/iCloud/notification
  daemons etc. are unaffected by total RAM).
- **The Astro app process itself (Tauri/Rust + WKWebView), excluding all managers
  above: assumed 0.3–0.5 GB resident.** Not measured in this task; Tauri's own baseline
  is typically small relative to a WebView's overhead, but no `Activity Monitor` reading
  was taken.
- **GPU family (9 vs 10) is a compute, not memory, distinction for Astro's actual brain
  candidates.** `mlx-vlm`'s `gemma4_unified` and `lfm2_vl` architectures are not
  documented anywhere in this repo as gated by GPU family (unlike `lily`, which is
  explicitly family-10-gated per `docs/LILY-EVAL.md` and is not part of this stack) — so
  this budget treats both Gemma 4 12B and LFM2.5-VL-3B as loadable on the M4's family-9
  GPU. This is an inference from silence in the source docs, not a confirmed compatibility
  statement — flagged again in §5.

## 1. Resident-memory table — Tier A: M5 Pro, 48GB

Large-brain config (the CUA-BRAIN.md recommendation, no memory pressure to downsize):

| Component                                                         | Resident                                                                                                    | Note                                                                |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| VLM brain — Gemma 4 12B, 4-bit                                    | 6.3 GB                                                                                                      | measured, `CUA-BRAIN.md` §2                                         |
| ASR (code-switch)                                                 | 5.18 GB                                                                                                     | `CUA-BRAIN.md` §4                                                   |
| TTS (Chatterbox 0.5B)                                             | 3.0 GB                                                                                                      | `TTS-TRACK.md`, pending T-052                                       |
| KV cache, modest session (~60K tok)                               | 2–4 GB                                                                                                      | `CUA-BRAIN.md` §4, itself an unverified order-of-magnitude estimate |
| KV cache, long session (~24 turns, ~251K tok, window nearly full) | ~8–17 GB (this doc's linear extrapolation from the 60K/2–4GB point — **not sourced, not verified**, see §5) | scaled from `CUA-BRAIN.md`'s own caveated figure                    |
| Astro app (Tauri/Rust + WebView)                                  | 0.3–0.5 GB                                                                                                  | assumption, unmeasured                                              |
| macOS floor                                                       | 4–6 GB                                                                                                      | assumption, unmeasured                                              |
| **Total, modest session**                                         | **~21–25 GB**                                                                                               |                                                                     |
| **Total, long session (window nearly full)**                      | **~27–38 GB**                                                                                               |                                                                     |

Both fit inside 48GB with room to spare — even the long-session, worst-case-extrapolated
total leaves 10–20GB free. `CUA-BRAIN.md` §4's own bottom line ("could run the 8-bit
Gemma 4 12B instead for better fidelity and still fit easily") holds even after adding
TTS, the app, and the OS floor that its own table omitted: swap the 4-bit row for 8-bit
(~12 GB) and the modest-session total becomes ~27–31 GB, long-session ~33–44 GB — still
under 48GB, though the long-session/8-bit combination now has meaningfully less margin
than the headline "plenty of headroom" framing in `CUA-BRAIN.md` suggested when TTS and
the OS floor weren't in that arithmetic.

## 2. Resident-memory table — Tier B: M4, 16GB

This is the tier `docs/CUA-BRAIN.md` §4 already called "tight — not recommended" using
**only** brain + ASR + KV (13.5–15.5 GB out of 16). Adding the components that table
omitted makes the picture worse, not better:

| Component                               | Resident          | Note                                               |
| --------------------------------------- | ----------------- | -------------------------------------------------- |
| ASR (code-switch)                       | 5.18 GB           | fixed cost, same on both tiers — `CUA-BRAIN.md` §4 |
| TTS (Chatterbox 0.5B)                   | 3.0 GB            | pending T-052; this is the current placeholder     |
| Astro app                               | 0.3–0.5 GB        | assumption                                         |
| macOS floor                             | 4–6 GB            | assumption                                         |
| **Fixed cost before any brain loads**   | **~12.5–14.7 GB** | this doc's sum, not sourced                        |
| **Remaining budget for VLM + KV cache** | **~1.3–3.5 GB**   | 16 GB − fixed cost above                           |

That remaining budget is the entire constraint. Gemma 4 12B's 6.3 GB 4-bit weights
alone don't fit in it — confirming and sharpening `CUA-BRAIN.md`'s "not recommended"
verdict once TTS and the OS floor are counted (its own table only checked brain+ASR+KV
against total RAM, not against RAM _after_ TTS/OS/app are also resident). LFM2.5-VL-3B
at 2.2 GB (T-051, unresolved) fits inside the wider end of that remaining-budget range
but leaves near-zero room for any KV cache at all — meaning even the small-brain answer
does not clear this tier without a companion policy (§3–§4), not just a smaller model.

**Bottom line, sharper than CUA-BRAIN.md's original framing:** 16 GB is not "tight for
the 12B brain," it is **too small to hold ASR + TTS + brain + any working KV cache
simultaneously, regardless of which brain T-051 picks**, once macOS's own floor and the
app itself are counted. The fix is not model size alone — see §3.

## 3. What each tier can actually run

- **Tier A (48GB): bigger brain AND longer retained history, not a tradeoff between
  them.** Gemma 4 12B (4-bit or 8-bit) stays resident continuously alongside ASR and
  TTS; the ~24-turn mixed-realistic-rate session (`PERCEPTION-DESIGN.md` §4) is
  affordable in both tokens and the memory that context implies (§1's long-session row
  still fits). No unload-between-turns policy is needed.
- **Tier B (16GB): needs all three levers, not just one.**
  1. **Smaller VLM.** T-051's LFM2.5-VL-3B (2.2 GB, 128K context) is the only
     currently-cached candidate that has a chance of fitting at all — Gemma 4 12B does
     not, per §2. This doc does not assume T-051's verdict; if LFM is killed on
     UI-grounding grounds (the stated decisive question for that task), Tier B has **no
     currently-known brain that fits**, which is itself a finding this card surfaces
     rather than papers over.
  2. **Far fewer retained turns.** `PERCEPTION-DESIGN.md`'s ~24-turn figure is computed
     against Gemma 4 12B's 256K window; LFM2.5-VL-3B's window is half that (128K) before
     memory is even considered, and Tier B's ~1.3–3.5 GB remaining budget (§2) cannot
     absorb the same KV-cache growth Tier A can. Retained history on Tier B should be
     budgeted in low single-digit turns of _worst-case_ (tree-fetch) cost, not the
     24-turn mixed-rate figure — this doc does not have a source-cited GB-per-token
     figure for LFM2.5-VL-3B's KV cache to compute an exact number (flagged in §5).
  3. **An unload-between-components policy**, because §2 shows ASR+TTS+app+OS floor
     alone can consume ~12.5–14.7 GB before the brain loads. Concretely: TTS need not be
     resident while the VLM is actively reasoning over a screenshot (speech output only
     happens after the agent loop produces a final answer, per `docs/AGENT-LOOP.md`'s
     perceive→decide→act→verify loop), and the VLM need not stay resident between CUA
     sessions (Astro's core dictation flow doesn't need a vision model at all). Sequence
     rather than co-reside: keep ASR always-warm (it's the product's core loop), load
     the VLM only for the duration of a CUA session, unload it after, and treat TTS as
     load-on-demand rather than always-resident.

## 4. Model-swap policy

**Recommendation: detect by default, let the user override — same shape as
`cua_driver_enabled`'s "off by default, deliberate user action" pattern and
`clicky_orchestrator`'s descriptive-string-field pattern**
(`src-tauri/src/settings.rs`, both cited in the task).

- Add a `hardware_tier: String` setting (values `"auto"` / `"high"` / `"low"`,
  mirroring `clicky_orchestrator`'s free-string-with-known-values style rather than a
  bool, since a third tier is plausible later) with `default_hardware_tier() -> "auto"`.
- On `"auto"`, detect once at startup via unified memory size (the Rust equivalent of
  `sysctl hw.memsize`) and pick the tier's default brain/context/retained-turn config;
  do **not** re-detect or hot-swap mid-session — model loads are multi-second-to-tens-
  of-seconds events (per the cold/warm timing figures already in
  `docs/PERCEPTION-DESIGN.md` §0 for astro-screeneye: 1.68s cold vs 0.43s warm, and
  brain loads are larger than a screenshot capture), so a live downgrade under memory
  pressure mid-conversation would itself be a disruptive, user-visible event, not a
  silent optimization.
  - Pair this with a `cua_brain_variant: String` setting (`"gemma4-12b-4bit"` /
    `"gemma4-12b-8bit"` / `"lfm2.5-vl-3b"` / …, same shape as `cua_driver_binary_path`'s
    "explicit path, empty string = auto-resolve" pattern) so a user on either tier can
    manually override the auto-picked brain — e.g. a 48GB user who wants to run the
    smaller model for speed, or a 16GB power user who's willing to accept degraded
    everything-else to try the bigger brain.
- **Why detect-then-let-override rather than pure user choice:** the whole point of this
  card is that an under-informed user on Tier B who manually selects Tier A's config
  gets a machine that starts swapping (§5) — auto-detection with an explicit override
  (not a hidden default) means the safe path is the path of least resistance, matching
  `cua_driver_enabled`'s stated rationale ("must stay a deliberate, user-initiated
  action") for exactly this kind of resource-footprint-changing setting.
- Where it lives in Settings UI: alongside the existing Clicky/`cua_driver` section
  (`clicky_orchestrator`, `cua_driver_enabled` are already there) — a "Performance /
  Hardware" subsection showing the detected tier, the active brain variant, and the
  override control, not buried in a separate page, since it's the same "which brain
  answers agent requests" concern `clicky_orchestrator`'s doc comment already describes.

## 5. Degradation story — what a 16GB user concretely loses

Stated so the human can decide if that product is worth shipping, per the task:

1. **A brain with confirmed UI-grounding capability, or possibly no working brain at
   all.** Gemma 4 12B's pointing/OCR-for-UI training is _stated_ by Google's model card
   (`CUA-BRAIN.md` §3) but not locally verified against a real screenshot either
   (`CUA-BRAIN.md` §5); the 16GB tier can't even attempt that model (§2) and instead
   depends entirely on T-051's still-open verdict on a 3B model for the same job — "small
   VLMs break exactly [at UI grounding]" per T-051's own task description in `tasks.json`.
   If T-051 kills LFM, this tier currently has **no known fitting brain** at all.
2. **Roughly half the context window at best** (128K vs 256K) even in the case where
   LFM2.5-VL-3B is viable, before memory forces further pruning.
3. **A fraction of Tier A's retained conversation history.** Not the ~24-turn figure —
   this doc cannot state an exact turn count for Tier B because no source doc gives
   LFM2.5-VL-3B's KV-cache-per-token figure (§5.1 below), but the remaining ~1.3–3.5 GB
   budget after fixed costs (§2) is far smaller than Tier A's tens of GB of slack, so the
   safe design assumption is single-digit retained turns of worst-case (tree-fetch) cost,
   an order of magnitude below Tier A.
4. **Always-warm components.** ASR, TTS, and the VLM cannot all be resident together
   (§2, §3.3) — a 16GB user experiences load/unload latency each time the CUA agent
   engages (VLM load) or speaks (TTS load, if not kept warm), where a 48GB user
   experiences none of that.
5. **No margin for anything else running.** Even the constrained Tier B budget in §2
   assumes nothing else is open — no browser, no second app — which is a real product
   constraint for a machine's _primary_ user, not just an edge case.

## 6. Swap-death threshold

**Threshold: the point where combined resident memory (ASR + TTS + brain + KV + app +
macOS's own footprint, including its compressor) exceeds physical RAM and macOS begins
sustained paging of large weight/KV pages to SSD.** This is qualitatively different from
generic "the Mac feels slow" memory pressure — Apple Silicon's memory compressor absorbs
moderate pressure gracefully (RAM usage above the naive sum, not disk I/O), but once
compression can't keep pace and actual GPU-resident model weight or KV-cache pages get
evicted to swap, every inference step that touches an evicted page pays SSD-round-trip
latency instead of unified-memory bandwidth — this turns "slow" into "unusable" because
it's not a constant slowdown, it's per-token stalls of unpredictable, multi-second
length exactly when the model needs to read the pages that got pushed out.

- On Tier A (48GB), §1's own worst-case extrapolated total (~38 GB) leaves 10GB+ of
  headroom before this threshold is even approached — not a near-term risk on current
  numbers.
- On Tier B (16GB), §2 shows the **fixed** cost alone (ASR+TTS+app+OS, no brain, no KV)
  is already ~12.5–14.7 GB out of 16 — meaning this tier sits close to the swap-death
  line _before a brain is even loaded_, and any brain plus any non-trivial KV cache
  plausibly crosses it. This is the single sharpest number in this whole card: on Tier
  B, the fixed always-on costs are the risk, not the model choice.
- **What the app should do before reaching it, concretely:**
  1. Query macOS's own memory-pressure signal (`DISPATCH_MEMORYPRESSURE_WARN` /
     `_CRITICAL` via a dispatch source, or `host_statistics64`'s page-out counters) —
     don't wait for the OS to start swapping silently.
  2. On `WARN`, proactively prune retained conversation turns (oldest-first, per
     `PERCEPTION-DESIGN.md` §2's pruning-strategy direction, applied here to whole turns
     rather than tree text) and/or unload TTS if idle, before the kernel is forced to.
  3. On `CRITICAL`, or on Tier B specifically before starting a new CUA session at all,
     surface a visible warning rather than let the session start and degrade
     mid-conversation — a user finding out a session is unusable 20 turns in is worse
     than being told up front that this machine can't hold a long one.
  4. None of steps 1–3 is implemented anywhere in the codebase today (checked: no
     `DISPATCH_MEMORYPRESSURE`/`host_statistics` reference in `src-tauri/src`) — this is
     a recommendation for future work, not a description of existing behavior.

## What I could not verify

This is a design-only card; nothing below was measured, and no model was loaded,
per the task's boundaries.

- **The long-session KV-cache GB estimates in §1 (~8–17 GB) are this doc's own linear
  extrapolation** from `CUA-BRAIN.md`'s already-caveated "+2–4 GB (rough)" figure at
  ~60K tokens, scaled by token-count ratio to ~251K tokens. `CUA-BRAIN.md` §5 itself
  states Gemma 4's mixed local/global sliding-window attention makes a naive linear
  scaling suspect (a full-dense-attention estimate at 60K tokens alone would be an
  "implausible ~20+ GB" by its own accounting) — so this doc's extrapolation inherits
  that same uncertainty and should not be treated as more precise than "order of
  magnitude, get a real number by running `mlx_lm.server` with a long prompt and reading
  actual RSS," which is exactly what `CUA-BRAIN.md` §5 already recommended and this task
  did not do either.
- **LFM2.5-VL-3B's KV-cache-per-token footprint** — no source doc gives this figure (its
  architecture, head-dim/kv-head counts, or attention pattern aren't stated anywhere in
  this repo), so §3.2 and §5.3's "single-digit retained turns" claim for Tier B is a
  qualitative judgment from the remaining-budget arithmetic in §2, not a computed number.
- **The macOS floor (4–6 GB) and Astro app footprint (0.3–0.5 GB)** are this doc's own
  assumptions, explicitly flagged as such in §0 — neither is sourced from any Astro doc
  or measured with Activity Monitor / `vm_stat` on either machine.
- **Whether `mlx-vlm`'s `gemma4_unified`/`lfm2_vl` architectures actually run on Apple
  GPU family 9 (M4)** — inferred from the absence of a stated gate in `CUA-BRAIN.md`
  (contrast with `lily`, which explicitly gates on family 10+ per `docs/LILY-EVAL.md`),
  not confirmed by running either model on family-9 hardware.
- **T-051's verdict on LFM2.5-VL-3B's UI-grounding accuracy** — explicitly treated as
  unresolved throughout this card, per the task's instruction not to wait for or assume
  it. If T-051 kills LFM, §2–§5's "smaller brain" lever has no known replacement today,
  which this card states as a finding (§5.1) rather than resolving.
- **T-052's TTS bake-off outcome** — this card uses Chatterbox's current 3 GB figure as
  a placeholder per `docs/TTS-TRACK.md`; if T-052 lands on a smaller model, every total
  in §1–§2 that includes TTS shrinks, which only helps Tier B's numbers.
- **Real-world memory-pressure behavior on either machine** — the swap-death mechanism
  described in §6 is general Apple Silicon operating knowledge, not something profiled
  on Rishi's M4 or the M5 Pro dev machine in this task; no `DISPATCH_MEMORYPRESSURE`
  telemetry was captured.

## References

- `docs/CUA-BRAIN.md` §2–§5 (model sizes, ASR figure, KV-cache caveat, M4/16GB verdict).
- `docs/PERCEPTION-DESIGN.md` §4 (per-turn token arithmetic, ~24-turn mixed-rate figure,
  256K window math), §0 (astro-screeneye cold/warm timing).
- `docs/TTS-TRACK.md` line 154 (Chatterbox Multilingual size/license), line 153 (Kokoro
  as a smaller alternative).
- `docs/LILY-EVAL.md` §1–2 (Apple GPU family-to-chip mapping, family-gating precedent).
- `docs/AGENT-LOOP.md` (perceive→decide→act→verify loop shape, referenced for the
  TTS-after-final-answer sequencing argument in §3.3).
- `src-tauri/src/settings.rs` lines 440–471 (`clicky_orchestrator`, `cua_driver_enabled`,
  `cua_driver_binary_path` — the settings patterns this card's §4 policy follows).
- `tasks.json` (T-051, T-052 status as in-flight, used to avoid assuming their answers).
