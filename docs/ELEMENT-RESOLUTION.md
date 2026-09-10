# Label-to-element resolution — T-062

The model says "click Submit". `docs/PERCEPTION-DESIGN.md` (T-049) assumed the
model would address controls by the `element_index` SoM tag (`[N]`) that
`cua-driver`'s tree already assigns it. **T-055's actual, measured output
contradicts that assumption**: given a synthetic UI whose prompt supplied
`submit_btn` as the control's id, LFM2.5-VL-3B emitted

```
<|tool_call_start|>[click(element_id='Submit')]<|tool_call_end|>
```

— `'Submit'`, the button's _visible label_, not the id it was given. The
tool-call format parsed cleanly; the argument did not address anything our
current tree contract knows how to look up directly. This card designs and
prototypes the translation layer that sits between "the model's opinion of
what a control is called" and "the one AX element that is."

**This module never touches a live AX tree, `cua-driver`, or a real screen.**
Everything below runs against hand-authored AX-tree JSON fixtures
(`server/element_resolution/tests/fixtures/*.json`) that embody each failure
mode. It is a reference implementation and executable spec for the Rust port,
not a running integration.

## 0. Conflict with `docs/PERCEPTION-DESIGN.md` — read this first

PERCEPTION-DESIGN.md §3 states plainly: _"Set-of-Mark numbering and 'AX
element ids' are the same mechanism, not two competing schemes"_ — i.e. it
assumes the model will emit `[N]` and that number becomes the `element_index`
argument, full stop. T-055's transcript shows that assumption does not hold
even when:

- the prompt explicitly supplied the control's id (`submit_btn`), and
- the tool-call schema was followed correctly (proof the model _can_ emit
  well-formed structured output when it wants to).

The model still chose to name the target the way a human would: by what it
can read on the screen. This is not a formatting bug fixable by a stricter
schema or a firmer system-prompt instruction — vision-language models are
trained on and biased toward referring to what's visually salient, and a
button's printed text is more salient to a model reasoning over a screenshot
than an opaque id it was merely handed in a text prompt it may not
attend to as strongly as the image.

**Conclusion: `element_index`/SoM-tag addressing cannot be the _only_
addressing path Astro accepts. A label-resolution layer is not optional
polish on top of PERCEPTION-DESIGN.md's scheme — it is a required
translation step the design is currently missing.** Recommended fix to that
design, not made here (PERCEPTION-DESIGN.md is Erin's card): treat any
`click`/`set_value`/etc. argument that is _not_ a bare integer already known
to be a valid, currently-cached `element_index` as a **label**, and route it
through this resolver before it ever reaches `cua-driver`. The two designs
now agree once that one sentence is added; until it is, they contradict each
other on what a tool-call argument means.

## 1. Failure modes (what "which Submit?" actually decomposes into)

| #   | Failure mode                                                                                                                                                                                                                                                     | Why it breaks naive string matching                                                                                                                                                                                                                                                                                  | Fixture                                                             |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| 1   | **Duplicate labels, different windows/panes.** Three "Open" buttons across three open windows.                                                                                                                                                                   | Exact string match returns 3 hits; no signal in the string itself picks one.                                                                                                                                                                                                                                         | `three_open_buttons_ambiguous.json` / `..._resolved_by_window.json` |
| 2   | **Icon-only control, no visible text.** A close/X button has no `AXTitle` at all — only `AXDescription` ("Close") carries the human-readable name, and the model can only have gotten "Close" from having seen the icon and inferred/read a tooltip or alt text. | A resolver that only looks at `AXTitle` (the most common "label" field) sees nothing and reports NOT_FOUND on a control that is in fact uniquely identifiable.                                                                                                                                                       | `icon_only_button.json`                                             |
| 3   | **`AXTitle` vs `AXDescription` vs `AXValue` vs `AXHelp` disagree.** One element's `AXTitle` is "OK" but its `AXDescription` is "Confirm"; a decorative `AXStaticText` caption elsewhere also says "Confirm".                                                     | Which field is "the label a human reads" is role- and app-dependent, not a fixed field; a naive resolver that only checks one field misses real matches or matches the wrong (non-clickable) element.                                                                                                                | `title_vs_description_conflict.json`                                |
| 4   | **Truncated labels.** UI shows "Save Doc…"; the model reads/reconstructs "Save Document".                                                                                                                                                                        | Exact and even case/whitespace-normalized matching both fail; the _shorter_ string is a true prefix of the _longer_ one (or vice versa, if the model itself truncated what it read), so only a truncation-aware comparison catches it.                                                                               | `truncated_label.json`                                              |
| 5   | **Duplicated labels across windows or panes.** Same as #1, generalized: two "Submit" buttons in two independent windows with no other distinguishing text.                                                                                                       | Same ambiguity as #1; solved (when solvable at all) only by out-of-band context — which window is frontmost/active — not by anything in the label string.                                                                                                                                                            | `three_open_buttons_*.json`                                         |
| 6   | **Localized / RTL text.** The only plausible "Save" control is actually labeled `حفظ` (Arabic), with no English `AXDescription`/`AXHelp` fallback.                                                                                                               | The model's English guess has _nothing_ in the tree to match against. The correct behavior is to say so, not to guess "well, there's only one save-shaped button here."                                                                                                                                              | `localized_no_match.json`                                           |
| 7   | **Whitespace and case.** Model emits `"  SUBMIT  "`; AX title is `"Submit"`.                                                                                                                                                                                     | Naive `==` comparison fails on a semantically identical label.                                                                                                                                                                                                                                                       | `whitespace_and_case.json`                                          |
| 8   | **Invisible or offscreen elements that still match.** A background/minimized pane still has a mounted, matching "Cancel" button in the AX tree even though it's not on screen.                                                                                   | Counting it as a real candidate manufactures ambiguity (or worse, a wrong click) for a control the user cannot even see.                                                                                                                                                                                             | `offscreen_excluded.json`                                           |
| 9   | **Enabled vs disabled controls, as a tie-break, not a filter.** Two "Delete" buttons in one window, one grayed out.                                                                                                                                              | The disabled one is a real UI state, not noise — it must not be silently dropped as a candidate if it is the _only_ one (a disabled Submit is still "Submit"; whether the caller may click a disabled control is a separate policy question this resolver doesn't own), but it should lose a tie to an enabled twin. | `disabled_tiebreak.json`, `sole_disabled_still_matches.json`        |
| 10  | **Mnemonic/accelerator markers and stray punctuation.** Menu-style labels carry `&Submit` or `_Submit`; AX text sometimes carries a trailing colon or ellipsis that isn't part of the "name".                                                                    | A marker character in the _field_ text (not the model's guess) must not prevent a match, but must not be so aggressively stripped that it eats legitimate ampersands ("Save & Close").                                                                                                                               | `normalize.py` unit tests                                           |
| 11  | **Genuine typos / near-misses in what the model read.** Model emits "Sbumit" for a button titled "Submit" (misread a screenshot, or transliteration noise).                                                                                                      | Worth resolving when the match is close and unambiguous; worth refusing when it isn't (see failure mode below).                                                                                                                                                                                                      | `fuzzy_typo_match.json`                                             |
| 12  | **No real match at all.** Model's label bears no resemblance to anything in the tree (hallucinated a control, or is describing an app/window Astro isn't looking at).                                                                                            | The failure mode symmetric to #11: fuzzy matching must have a floor, below which it reports NOT_FOUND rather than picking the least-bad string in the tree.                                                                                                                                                          | `dissimilar_label_not_found.json`                                   |

## 2. The resolution algorithm

Implemented in `server/element_resolution/resolver.py`. Two phases: **scored
text match**, then **AX-native disambiguation** among anything tied for best
score. _(T-062 originally added a third phase — a visual/grounding signal as
a last-resort, explicitly weak tiebreaker — but it is no longer part of this
algorithm; see §3 and §7 for why it was removed.)_

### Phase 1 — scored match, per candidate element

For each on-screen AX element, compare the model's label against _all four_
of `AXTitle`, `AXDescription`, `AXValue`, `AXHelp` (not just one "the" label
field — failure mode #3) and keep the best-scoring field. Tiers, best to
worst:

1. **`EXACT_RAW`** — byte-for-byte identical to some field, no normalization
   at all. The strongest possible signal.
2. **`EXACT_NORMALIZED`** — identical after normalization: NFKC unicode
   normalize, collapse whitespace, strip a single leading mnemonic marker
   (`&`/`_` immediately before a letter — narrow enough not to eat "Save &
   Close"), strip trailing punctuation/ellipsis, casefold. Handles failure
   modes #7 and #10.
3. **`PREFIX_TRUNCATION`** — after normalizing and stripping any trailing
   ellipsis from _both_ sides, one string is a prefix of the other. Handles
   failure mode #4 in either direction (model truncated what it read, or the
   UI truncated what it displays).
4. **`FUZZY`** — `difflib.SequenceMatcher` ratio on the normalized strings, at
   or above **0.82**. Below that floor, the field does not count as a match
   at all — this is the line between failure mode #11 (resolve) and #12
   (refuse). The threshold is a starting point, not a tuned-on-a-corpus
   constant; see "What I could not verify."

`AXValue` is included deliberately even though it's usually a control's
_content_ rather than its _name_ (a text field's typed text, a checkbox's
0/1) — cheap to check, and it is exactly the field a model might read for a
toggle/label-less control, at the cost of one extra comparison per element.

Elements that are `on_screen: false` are dropped from the candidate pool
_before_ scoring, by default (failure mode #8) — a hidden duplicate must
never manufacture ambiguity for a control the user can actually see.

### Phase 2 — disambiguation among tied candidates

If exactly one element has the best tier, it wins — done. If more than one
ties, apply disambiguators in this order, each only narrowing the _tied_ set
(never discarding the sole remaining candidate):

1. **Active window.** If the caller supplies which window/pane the model was
   actually looking at (this is nearly free — Astro already knows the
   frontmost window from the same `get_window_state` call that produced the
   tree), narrow to elements in that window. Resolves failure modes #1/#5
   without any extra model round-trip.
2. **Role.** Prefer AX roles a human would actually click
   (`AXButton`, `AXMenuItem`, `AXMenuButton`, `AXCheckBox`, `AXRadioButton`,
   `AXLink`, `AXPopUpButton`, `AXTab`, `AXCell`) over decorative roles like
   `AXStaticText` that happen to repeat the same word. Resolves failure mode
   #3's "decoy caption" case.
3. **Enabled state.** Among elements still tied, prefer `enabled: true` —
   but only as a tiebreaker, never a filter that removes the last standing
   candidate (failure mode #9).

Anything still tied after all three is reported as **AMBIGUOUS** (§3), never
guessed. _(A fourth disambiguator — a grounding hint point — was part of
T-062's original design and is described, with the reason it was removed, in
§6. It is gone from both the Rust port and this Python reference; the chain
above is window → role → enabled, full stop.)_

## 3. The AMBIGUOUS contract, and the recovery path

**A wrong click is worse than a refusal.** This system has hands
(`docs/AGENT-LOOP.md`'s structural safety model is built on exactly that
premise for destructive actions) — the same principle applies here: an
under-confident resolver that clicks _something_ is strictly worse than one
that stops and asks, because the former's failure is silent (the AX action
succeeds, just on the wrong element — PERCEPTION-DESIGN.md §5 already flags
this as "ambiguous visual targets with no tree escalation," the closest prior
art to this exact risk).

`resolve()` returns one of three outcomes, never raises on ambiguity:

- **`MATCH`** — a `Candidate` (element + which field matched + tier +
  disambiguation reason), plus the full sorted candidate list for audit.
- **`AMBIGUOUS`** — no `best`; the full tied candidate list, sorted, is the
  payload. This list _is_ the recovery mechanism (see below), not just a
  debug artifact.
- **`NOT_FOUND`** — nothing cleared the fuzzy floor. Distinct from
  `AMBIGUOUS`: "nothing looks like this" is a different problem (hallucinated
  target, wrong window, localization gap) than "several things look like
  this," and the two deserve different recovery prompts.

### Recommended recovery path: **re-prompt the model with the candidate list**

When `AMBIGUOUS`, the recommended recovery is to hand the model back a short,
structured list of the tied candidates — role, window/pane, and whichever
field matched, e.g.:

```
Ambiguous: "Open" matches 3 elements.
  1. Open — AXButton, window "Downloads"
  2. Open — AXButton, window "Recents"
  3. Open — AXButton, window "Untitled Folder"
Which one? Reply with the window name or element_index.
```

**Why this over the alternatives:**

- **Grounding-coordinate tiebreak** (ask the VLM to point/box the intended
  target, use proximity to pick among the AMBIGUOUS candidates) was T-062's
  original disambiguator #4 — opportunistic, applied only after AX-native
  signals were exhausted, and only when it produced a clear winner (nearest
  candidate within a fixed radius **and** a clear margin over the runner-up).
  It is **no longer part of this chain.** `docs/LFM-GROUNDING.md`'s original
  3/4-in-box synthetic-UI measurement looked good enough to justify a weak,
  last-resort tiebreak; `docs/LFM-GROUNDING-REAL.md` then measured the same
  signal against real screenshots and found 32% in-box overall and **0/14 on
  small targets** — exactly the regime (duplicate labels, small icons) where
  this tiebreak used to fire. §6 records the full account and the removal
  from both the Rust port and this Python reference. The fixtures
  `grounding_tiebreak_resolves.json` / `grounding_tiebreak_still_ambiguous.json`
  now both assert AMBIGUOUS for the scenarios they name, for that reason —
  there is no hint point left to consider, clear tie or near tie alike.
- **Ask the user** is the right fallback only when the resolver keeps
  hitting AMBIGUOUS repeatedly for the same target (or the target action is
  independently gated by `AGENT-LOOP.md`'s `DestructiveActionNeedsConfirmation`
  structural check) — surfaced through that same `ConfirmationRequired`
  event path, not a bespoke prompt-the-human path invented here. It is not
  the _default_ AMBIGUOUS recovery because every ambiguous label would then
  stall the loop on a human round-trip, defeating the point of an autonomous
  agent for the overwhelmingly common case (three "Open" buttons, re-prompted
  with window names, is very likely resolvable by the model on the very next
  turn without waking a human at all).
- **Re-prompting the model** costs one extra turn (cheap relative to a wrong
  click) and keeps the loop autonomous — the model already knows what it
  meant to click, it just needs the disambiguating context (which window)
  that the resolver has and the model's one-line output didn't carry. This is
  the recommended default recovery path.

`NOT_FOUND` recovery is a re-prompt too, but a different one — surface that
no element matches at all (rather than "pick one of these"), since the right
next step is usually "did you mean a different window/app, or is this
control not currently visible" rather than a disambiguation menu.

## 4. Cross-check against PERCEPTION-DESIGN.md's token budget

This resolver runs entirely client-side, against a tree Astro already
fetched — it adds **zero extra tokens** to the model's context on the common
path (the model still just says a label; the resolver never needs to be told
about it). The one place it changes the token-budget arithmetic in §4 of
PERCEPTION-DESIGN.md: an `AMBIGUOUS` recovery re-prompt adds a small,
bounded number of extra output/input tokens (a handful of candidate lines,
not a tree re-fetch) — cheap enough not to be worth its own line in that
budget table, but worth noting it is not literally free either. It does not
change the recommendation that screenshot-only is the default per-turn
capture; resolution happens against whatever tree was already triggered and
fetched under PERCEPTION-DESIGN.md §2's existing rules.

## 5. Prototype

`server/element_resolution/` — `model.py` (data shapes: `AXElement`,
`ResolutionQuery`, `Candidate`, `ResolutionResult`, `Outcome`), `normalize.py`
(text normalization), `resolver.py` (the algorithm, §2-3 above).
`tests/fixtures/*.json` — one fixture per failure mode in §1, each loaded and
asserted by `tests/test_resolver.py` (17 tests, `python -m unittest discover
-s server/element_resolution/tests -t .`, all passing as of this commit).

## What I could not verify

- **The fuzzy-match floor (0.82) and grounding-tiebreak radius/margin
  (60px / 30px) are chosen defensively, not tuned against any real
  model-output corpus.** No real LFM2.5-VL-3B (or any model) transcripts of
  _labels_ (as opposed to T-057's grounding-_coordinate_ transcripts) were
  available to calibrate against — this task authored fixtures by hand from
  the failure-mode list, not from observed model mistakes at scale. Treat
  both constants as a documented starting point to revisit once real
  mislabeled-click transcripts exist.
- **Whether real AX trees actually populate `AXHelp`/`AXDescription` as
  richly as the fixtures assume** is not verified against a live tree — no
  live AX query was made (out of this task's boundaries by design). The
  fixture shapes are inferred from `docs/PEEKABOO-PERCEPTION.md`'s
  description of the AX surface, not observed directly here.
- **The PERCEPTION-DESIGN.md conflict (§0) is flagged, not resolved in that
  document** — this task does not edit PERCEPTION-DESIGN.md (Erin's card);
  it states the contradiction and the one-sentence fix so the two documents
  can be reconciled by whoever owns that edit.
- **No Rust port exists yet.** This is explicitly the reference
  implementation/spec for one, per the task brief — algorithmic fidelity
  (tiers, disambiguator order, AMBIGUOUS contract) is what should port, not
  this file's Python idioms.

## 6. T-067 amendment — the Rust port dropped disambiguator #4 (grounding)

**This section documents a deliberate divergence between the Rust port
(`src-tauri/src/managers/cua_agent/element_resolution.rs`) and the Python
reference described above.** The Python reference in `server/` is unchanged
and still documents disambiguator #4 as designed by T-062; the Rust port no
longer implements it, for a measured reason this section records.

§3 above justified keeping the grounding tiebreak "as a free bonus signal"
because `docs/LFM-GROUNDING.md` (T-057-era) measured LFM2.5-VL-3B's grounding
at **3/4 in-box on a four-button synthetic UI** — large, evenly-spaced,
800x500 flat buttons. That was the only evidence available when §2's
disambiguator order was designed, and it directly motivated placing grounding
last in the chain as a "weak but sometimes decisive" tiebreaker.

**T-064 then measured the same grounding path against 8 real macOS
screenshots (34 targets, both Retina/non-Retina backing-scale families) —
see `docs/LFM-GROUNDING-REAL.md`. Result: 32% in-box overall, and 0/14 (zero)
on small targets** (≤24px: menu-bar items, toolbar icons, window controls),
on both prompt shapes tested and both scale families. The coordinate pipeline
itself was cleared (`error_physical/error_point ≈ 1.999` mean across 68
measurements — exactly the backing-scale factor, no drift); the failure is
the model's small-target localization, not a units/coordinate-space bug.

This inverts §2's design rationale rather than merely weakening it: small,
visually-similar controls (icons, toolbar buttons, duplicate menu items) are
_exactly_ where AX-text disambiguators #1-3 tie and disambiguator #4 gets
invoked — and that is exactly the regime T-064 measured at 0%. A tiebreaker
that is 0% accurate precisely where it's used does not just fail to help: it
converts a would-be AMBIGUOUS refusal into a confident wrong click, which
§3's own premise ("a wrong click is worse than a refusal") already ranks as
the single worst outcome available to a system driving the real mouse.

**Disposition:** disambiguator #4 was removed outright from the Rust port
(not gated behind a flag) — `try_grounding_tiebreak`, `distance_to_hint`,
`GROUNDING_TIEBREAK_RADIUS_PX`, and `ResolutionQuery::hint_point` are all
gone from `element_resolution.rs`; the disambiguator chain there is now
window → role → enabled, full stop. Anything still tied after those three is
`AMBIGUOUS`, matching §3's contract exactly — no replacement tiebreaker was
added to fill the gap, and ties do not fall through to "first match wins."
The expected effect is a _higher_ AMBIGUOUS rate than before, which is the
intended outcome, not a regression: every case that used to be silently
resolved by a 0%-accurate signal now correctly re-prompts instead.
`lfm_engine.rs` (the one other consumer of the VLM's bbox hint point) still
parses it to confirm a bbox-shaped response, but no longer threads it into
`element_resolution` at all.

The Python reference in `server/` is intentionally left as-is by this
amendment (out of this task's boundaries) — a future task reconciling the
two should either port this removal into `resolver.py` too or explicitly
decide the two are allowed to diverge on this point.

## 7. T-068 — the Python reference ported the removal too

T-068 took the "port this removal into `resolver.py` too" branch from §6's
closing sentence. `resolver.py`, `model.py`, and `tests/` under
`server/element_resolution/` no longer implement or reference disambiguator
#4 at all: `_try_grounding_tiebreak`, `_GROUNDING_TIEBREAK_RADIUS_PX`,
`Candidate.distance_to_hint`, `AXElement.center()`, and
`ResolutionQuery.hint_point` are gone, mirroring the Rust port's removal
exactly. The disambiguator chain in `resolver.py` is now window → role →
enabled, full stop, matching `element_resolution.rs`.

`tests/fixtures/grounding_tiebreak_resolves.json` (which used to assert a
grounding-resolved `MATCH`) now asserts `AMBIGUOUS` for the same two-button
scenario, since there is no tiebreaker left to resolve it; the test method
that runs it was renamed from `test_grounding_hint_breaks_a_clear_tie` to
`test_grounding_hint_no_longer_breaks_a_tie` to describe the outcome it now
checks, not the one it used to. `grounding_tiebreak_still_ambiguous.json`
already asserted `AMBIGUOUS` and needed only its now-meaningless
`hint_point` key dropped. §2 and §3 above have been edited to describe the
current three-disambiguator chain as it now stands for both implementations;
this section and §6 remain the historical record of _why_ and _when_ each
implementation dropped disambiguator #4 — §6 for the Rust port, this section
for the Python reference — and are deliberately not rewritten to read as if
grounding were never part of the design. `server/` and `src-tauri/` no
longer diverge on this point.
