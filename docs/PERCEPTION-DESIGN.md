# Perception design — what Astro feeds its model per turn — T-049

Architecture card sitting above T-048. This is not a survey: one recommended design,
the arithmetic behind it, the alternatives it beats and why, and what remains
unverified because this task ran no code.

## 0. Inputs, reconciled

- `docs/CUA-RUNTIME.md` §1 — `cua-driver`'s tool contract. `get_window_state` returns
  `{tree_markdown, screenshot_*, ...}`, shape gated by `capture_mode` ∈ `som` (tree+PNG,
  default) / `ax` (tree only) / `vision` (PNG only). Every actionable element in
  `tree_markdown` is tagged `[N]` = `element_index`, cached per `(pid, window_id)`.
  Measured costs (Phase 5 numbers, restated in `docs/CUA-BRAIN.md` §3): a Finder AX tree
  ≈ **47,500 tokens**; a screenshot ≈ **978 tokens**.
- `docs/CUA-BRAIN.md` — brain is **Gemma 4 12B, MLX 4-bit, native 256K (262,144) window**,
  encoder-free, trained for screen/UI understanding, OCR, and pointing.
- `docs/CUA-WIRING.md` §4 — Swift Clicky's own screen-capture ("the eye") is redundant
  once `cua-driver`'s `get_window_state`/`screenshot` and `astro-screeneye` are both
  reachable from Astro's Rust side; not independently re-verified here, carried forward
  as a design premise.
- `~/Github_project_portfolio/astro-screeneye` — a second, already-proven capture path,
  independent of `cua-driver`: `Sources/screeneye/main.swift`, capped at **1280px** max
  dimension (`maxDimension`, explicitly matched to Clicky's own cap — "vision token cost
  scales with pixels"), **978 prompt tokens, 1.68s cold / 0.43s warm** per the task brief.
  Its own doc (`docs/CLICKY-INTEGRATION.md`) flags those exact numbers as
  **unverified in this repo** (no local model was run to confirm them) — treated here as
  a directionally-trustworthy estimate, not a measured fact.

Note the 978-token screenshot figure appears twice, independently sourced
(`CUA-RUNTIME.md`'s `cua-driver` measurement and `astro-screeneye`'s own figure) at the
same 1280px cap — that agreement is the strongest evidence point in this whole card,
because two different capture paths converged on the same number under the same cap.

## 1. Screenshot-only vs AX-tree-only vs hybrid

**Recommendation: hybrid, screenshot-by-default, tree-on-demand — i.e. `cua-driver`'s
own `capture_mode: som` semantics, but invoked so the tree is not paid for on every
turn.** Concretely: default per-turn capture is `vision`-only (screenshot, ~978 tokens);
the full `tree_markdown` (AX walk) is fetched only when a turn's action target cannot be
resolved from the screenshot alone.

Why not the pure alternatives:

- **AX-tree-only (`capture_mode: ax`) always** — rejected as the default. 47,500 tokens
  for one Finder window is ~49x a screenshot's cost. At that rate a handful of turns
  burns a meaningful fraction of the 256K window on tree text alone (see §4), and the
  tree cannot see canvas/Electron/game content at all (§5) — so paying its cost on every
  turn buys nothing on exactly the surfaces where it matters most.
- **Screenshot-only always** — rejected as _always_, kept as the _default_. A raw
  screenshot has no `element_index`, no programmatic click target, and no guaranteed
  correspondence between "what the model points at" and "what AX-level click event
  fires" (see §3). It is cheap and it is what a general encoder-free VLM is good at
  reading, but with nothing to click by, every action still needs _some_ structured
  handle, even if that handle is not the full tree.
- **Hybrid, tree by default** — rejected as the default because it pays the 47,500-token
  tax on turns that a screenshot alone would have resolved (e.g. "click the send
  button" when the send button is visually unambiguous and already on-screen).

When each wins, concretely:

- **Screenshot wins** for anything the model can visually disambiguate: buttons/icons
  with unique appearance, reading text on screen, confirming a previous action's visual
  result, canvas/game/Electron content the AX tree cannot enumerate anyway (§5).
- **Tree wins** (worth the 47,500-token spend) when: the screenshot is visually
  ambiguous (multiple similar-looking targets, e.g. a list of rows with identical icons
  differing only in off-screen or truncated text), the target is off-screen/scrolled out
  of the captured viewport, or the action needs a _keyboard-commit_ path (`set_value`,
  `type_text` with `element_index`) that specifically requires an `element_index`, not
  pixel coordinates — coordinate `click` is blocked in HeyClicky's config per
  `CUA-RUNTIME.md` §1, and no pixel-native alternative is being proposed here either
  (see §3 on why coordinates are the fallback, not the primary, addressing scheme).
- **Hybrid within a single turn** wins when the first (screenshot-only) attempt fails to
  resolve — i.e. tree-fetch is a _retry escalation_, not a standing per-turn cost.

## 2. If hybrid: triggers and pruning

**Triggers for fetching the tree** (any one is sufficient):

1. The model's response names a target with no confident visual match in the last
   screenshot (ambiguous label, generic icon, or text the model expects but the
   screenshot doesn't show clearly enough to point at with confidence).
2. The action type itself requires `element_index` rather than a point — `set_value`
   (only reliable write path on minimized windows) or `type_text`/`press_key` targeting
   a specific field rather than "current focus."
3. A prior click at derived screenshot coordinates returned an AX error / no-op (see §5,
   failure mode "off-by-one coordinates") — escalate to tree-based `element_index`
   addressing rather than retrying blind.
4. Window resize or app switch since the last tree fetch — `element_index` is cached
   per `(pid, window_id)` and is not guaranteed stable across a resize (§3), so a resize
   invalidates any previously-cached tree, not just the screenshot.

**Pruning, so a 47,500-token Finder-scale tree doesn't have to be spent whole:**

- `get_window_state` returns `tree_markdown` for the _whole_ window; there is no
  documented server-side filter in `cua-driver`'s contract (`CUA-RUNTIME.md` §1 lists no
  region/depth argument) — so pruning has to happen client-side, in Astro's Rust layer,
  before the tree text is added to the model's context, not by asking `cua-driver` for a
  smaller tree.
- Concrete pruning strategy, in priority order: (a) drop subtrees for windows/panes that
  are `is_on_screen: false` or off the current Space per the `list_windows`/
  `get_window_state` fields already in the contract; (b) collapse repeated sibling
  structures (e.g. 200 identical list-row subtrees) to first-N + count, since a VLM that
  can already see the list visually in the screenshot doesn't need every row's full AX
  subtree, only the row(s) near the point of interest; (c) cap by viewport — keep only
  elements whose AX frame intersects the captured screenshot's bounds, dropping
  off-viewport scrollback the model isn't looking at this turn. None of (a)-(c) is
  implemented or measured here — this is the pruning strategy to build against, not a
  verified token-reduction number.
- Explicitly **not** proposed: aggressive token-budget-driven pruning as the primary
  design constraint. See §4 — 256K changes this.

## 3. Addressing scheme — how the model names a target, how that becomes a click

**Recommendation: `element_index` (the `cua-driver` SoM tag) is the primary addressing
scheme; raw x/y coordinates are a fallback that is not even reliably available (see
below); AX element ids are not a separate scheme, they're what `element_index` already
is.**

> **AMENDMENT (god, 2026-09-05, T-062).** This section originally treated `element_index`
> as the _only_ addressing scheme the model would use. **Measurement contradicts that.**
> T-055's transcript shows LFM2.5-VL-3B emitting `click(element_id='Submit')` — the
> button's **visible label** — even though the prompt supplied the internal id
> `submit_btn`. The model addresses controls the way a human reads them, and it does so
> unprompted. Label resolution is therefore a **required translation layer, not optional
> polish**: any tool-call argument that is not an integer or a valid cached
> `element_index` must be treated as a label and routed through the resolver in
> `server/element_resolution/` (see `docs/ELEMENT-RESOLUTION.md`) before it reaches
> `cua-driver`. The rest of this section stands unchanged — `element_index` remains what
> is actually sent to the driver; the resolver's job is to produce one.

Reasoning:

- `cua-driver`'s `click`/`right_click`/`set_value`/`type_text`/`press_key` all take
  `element_index`, not raw coordinates, as the primary argument (`CUA-RUNTIME.md` §1).
  Coordinate `x/y` click exists upstream but is **blocked in HeyClicky's config** — and
  nothing in this design proposes unblocking it or building a parallel pixel-coordinate
  click path, because that would mean re-deriving exactly the pixel-to-AX-element
  mapping `cua-driver` already solves internally via its tree walk.
- This makes **Set-of-Mark numbering and "AX element ids" the same mechanism**, not two
  competing schemes to choose between: `tree_markdown` tags every actionable element
  `[N]`, and that `[N]` _is_ the `element_index` sent back to `click`/etc. There's no
  separate raw-AX-id addressing exposed by the contract to weigh against it.
- **Survival across scrolling:** `element_index` is cached "per `(pid, window_id)`" and
  is documented as **stale across turns and across windows** (`CUA-RUNTIME.md` §1). A
  scroll changes what's visible but the underlying AX element identity for a
  still-attached, still-mounted element does not necessarily change — but the contract
  gives no guarantee either way, and "stale across turns" is stated plainly enough that
  the safe design assumption is: **re-fetch `get_window_state` after any scroll before
  clicking**, rather than trusting a pre-scroll `element_index` to still resolve to the
  same visible element. This is a conservative reading, not something this task
  verified by scrolling a real window.
- **Survival across resizing:** not documented either way in the contract. Treated the
  same as scrolling — resize invalidates the cached tree, re-fetch before the next
  click (see §2, trigger 4). A resize can also change what's on-screen at all (elements
  entering/leaving the visible viewport), which is a second reason to re-fetch, not just
  a coordinate-drift concern.
- **Why not pure screenshot-coordinate addressing** (model outputs `x,y`, Astro converts
  to a click): rejected as the primary scheme because (a) it's blocked in the actual
  runtime config this design has to target, and (b) even if unblocked, it reintroduces
  exactly the "off-by-one coordinate" failure class (§5) that `element_index` avoids by
  routing through AX rather than raw pixels — a point click can land 1-2px into the
  wrong sibling element at high DPI or after any scaling the screenshot pipeline applies
  (astro-screeneye's own 1280px downscale is exactly such a scaling step, see §0), while
  an AX-resolved `element_index` click does not depend on pixel-perfect model output.

## 4. Token budget per turn, and what 256K actually buys

Per-turn cost, worst case (screenshot + full untriggered tree, which per §1/§2 should be
the _exception_ not the default):

| Component                                                 | Tokens                                        |
| --------------------------------------------------------- | --------------------------------------------- |
| Screenshot (1280px cap)                                   | ~978                                          |
| Full AX tree (Finder-scale, worst case measured)          | ~47,500                                       |
| **Worst-case single turn**                                | **~48,478**                                   |
| Typical turn (screenshot only, tree not triggered)        | **~978**                                      |
| Skill/system prompt (per `CUA-BRAIN.md` §3, "skill file") | ~10,900 (paid once, not per turn — see below) |

The skill-file cost is a **one-time system-prompt cost per session**, not a per-turn
multiplier — it does not compound across turns the way screenshot/tree costs do, so it
is excluded from the per-turn line above and instead subtracted once from the 256K
budget below.

Arithmetic against Gemma 4 12B's native 256,144-token window (256K, using the exact
figure from `CUA-BRAIN.md` §2, 262,144):

- Usable budget after the one-time skill/system prompt: 262,144 − 10,900 ≈ **251,244
  tokens**.
- At the **typical** per-turn cost (~978 tokens, screenshot-only, no tree fetch):
  251,244 / 978 ≈ **~257 turns** of history before the window fills, _before_ accounting
  for the model's own output tokens (click decisions, reasoning) or conversation text —
  so treat this as an optimistic upper bound, not a working number to build a UI limit
  from.
- At the **worst-case** per-turn cost (~48,478 tokens, screenshot + full tree every
  turn): 251,244 / 48,478 ≈ **~5 turns** before the window fills — which is the number
  that would apply if the "tree on every turn" alternative from §1 were chosen instead
  of the recommended trigger-based hybrid.
- At a **mixed realistic rate** — say 1 tree-fetch per 5 turns (4 screenshot-only turns
  - 1 tree-fetch turn, per the escalation triggers in §2): average cost per turn ≈
    (4×978 + 48,478) / 5 ≈ **~10,478 tokens/turn** → 251,244 / 10,478 ≈ **~24 turns**.
    This is the number this design should actually be evaluated against, not the
    optimistic 257 or the pessimistic 5.

**Does the 256K window change the answer? Yes, plainly — and the task is right to flag
it.** The plan `CUA-BRAIN.md` superseded (Phase 5's own framing, "configured
16,384-token window") would have forced tree-fetches to be pruned aggressively on
_every_ turn just to survive a single exchange (47,500 tokens alone is ~2.9x a
16K-token window). Against 256K, even the worst-case single-turn cost (~48,478 tokens)
is under 20% of the total window — the design no longer needs pruning to _survive one
turn_, it needs pruning (§2) purely to _afford more turns of history_, which is a much
weaker, throughput-oriented constraint rather than a correctness-of-a-single-call
constraint. Concretely, this is why §1's recommendation is "screenshot-by-default,
tree-on-demand" rather than "screenshot-only, no tree ever" — the 256K window means
Astro can afford to fetch the expensive tree whenever a trigger fires, without needing
to invent a cheaper partial-tree API first. The pruning strategy in §2 remains worth
building because it stretches ~24 turns toward ~257, not because skipping it would
break turn 1.

## 5. Failure modes

- **Stale screenshots.** A screenshot is a point-in-time capture; if the model reasons
  over it across a multi-step exchange (e.g. plans two clicks off one capture) and the
  first click changes the UI, the second click's target coordinates/element may no
  longer correspond to what's visible. Mitigation implied by `CUA-RUNTIME.md` §1's own
  invariant: "every action must be bracketed before/after by [`get_window_state`]" — the
  design here should enforce a fresh capture before every single action, not just at
  turn start, rather than letting the model act twice off one screenshot.
- **Off-by-one / drifted coordinates.** Only relevant if coordinate-based addressing is
  ever used (§3 argues against it as primary) — a screenshot downscaled to 1280px
  (astro-screeneye, §0) means any model-estimated pixel coordinate has to be rescaled
  back to native resolution before it would mean anything, and any rounding error there
  compounds with HiDPI (Retina 2x) scaling. This is the concrete reason §3 recommends
  `element_index`/AX addressing as primary — it sidesteps this failure class entirely
  by construction, since AX resolution doesn't require the model to emit pixel-accurate
  coordinates at all.
- **Elements the AX tree cannot see.** Canvas-rendered UI (a `<canvas>` element, most
  browser-based games, custom-drawn widgets) exposes no AX subtree — the tree is blind
  to anything drawn as pixels rather than composed of real AX-role controls. Electron
  apps are a partial case: `page`'s DOM access (`query_dom`/`execute_javascript`) works
  for the **main process only** and gets **no `document`** for sandboxed renderer
  content (`CUA-RUNTIME.md` §1) — so an Electron app's AX tree can be present but
  incomplete, and its DOM-access fallback can be blocked by sandboxing in a way that
  isn't visible from the tree alone. For all of these, screenshot-based visual reasoning
  is not just the cheaper option, it is the _only_ option — reinforcing §1's design that
  screenshot must be the always-available default, with tree as a strict on-demand
  add-on rather than a required baseline.
- **Cache staleness / cross-window reuse.** `element_index` is explicitly documented as
  keyed per `(pid, window_id)` and stale "across turns and across windows"
  (`CUA-RUNTIME.md` §1) — a design that caches and reuses an `element_index` from an
  earlier turn or a different window without re-fetching risks clicking the wrong
  element or erroring. §3's re-fetch-after-scroll/resize rule is one instance of this
  broader rule: treat every `element_index` as valid only for the `get_window_state`
  call that produced it, never carried forward speculatively.
- **Ambiguous visual targets with no tree escalation.** If the trigger logic in §2
  under-fires (screenshot looks unambiguous to the model but isn't, e.g. two visually
  identical "Send" buttons in different panes), a screenshot-only turn could click the
  wrong one with no error surfaced — the AX action would succeed, just on the wrong
  element. This is a silent-failure class, not a hard error, and is not something
  pruning or a trigger heuristic fully closes; it's a residual risk of preferring
  screenshot-by-default and is worth flagging as an eval scenario (§ "what I could not
  verify" below and Test-suite work, `TESTS.md`'s existing test list per
  `CUA-RUNTIME.md` §3 step 5) rather than something this card can design away.

## What I could not verify

This is a design-only task; nothing below was run.

- The 47,500-token Finder-tree and 978-token-screenshot figures are restated from
  `docs/CUA-BRAIN.md`/`docs/CUA-RUNTIME.md`, not independently re-measured here — no
  `cua-driver` invocation was made (boundary: it launches on any flag, including
  `--help`, per this task's own restriction).
  See `docs/CUA-WIRING.md` §3 for the prior `--help`-launch incident this restriction is
  based on.
- The astro-screeneye **978 prompt tokens / 1.68s cold / 0.43s warm** figures are stated
  in the task brief and are flagged as unverified in `docs/CLICKY-INTEGRATION.md`
  ("would require running the local Qwen model, out of scope for a docs card") — carried
  forward here under the same caveat, not re-verified.
- The client-side pruning strategy in §2 ((a)-(c): off-screen drop, sibling collapse,
  viewport cap) is a proposed design, not an implemented or measured token-reduction
  number — no tree was actually pruned in this task.
- Whether `element_index` actually survives a scroll or resize for a still-mounted
  element is inferred conservatively from the contract's "stale across turns and
  windows" wording, not from observing a real scroll/resize against a live
  `cua-driver` session.
- The "mixed realistic rate" of 1 tree-fetch per 5 turns (§4) is an assumption used to
  produce a plausible middle number (~24 turns), not a measured interaction-log
  statistic — real usage could trigger tree-fetches far more or less often depending on
  UI complexity and how good Gemma 4 12B's screenshot-only disambiguation turns out to
  be in practice, which this task did not test.
- Gemma 4 12B's actual pointing/OCR accuracy against a real screenshot, and therefore
  how often the §2 triggers would really fire, is not tested here — `docs/CUA-BRAIN.md`
  §5 already flags this as unverified for model _selection_; it is equally unverified
  for _this_ card's trigger-rate assumption, which inherits the same gap.

## References

- `docs/CUA-RUNTIME.md` §1 (tool contract, measured tree/screenshot tokens), §3 (verdict).
- `docs/CUA-BRAIN.md` §2-3 (model pick, 256K window, Phase 5 token arithmetic), §5.
- `docs/CUA-WIRING.md` §4 (Swift eye redundancy argument).
- `~/Github_project_portfolio/astro-screeneye/Sources/screeneye/main.swift` (1280px cap,
  rationale comment on vision-token-cost scaling with pixels).
- `docs/CLICKY-INTEGRATION.md` (astro-screeneye verification status, flags the
  978-token/1.68s/0.43s figures as unverified).
