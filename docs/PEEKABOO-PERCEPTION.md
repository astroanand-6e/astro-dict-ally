# Peekaboo's perception layer — T-048

**Repo verified:** `github.com/steipete/peekaboo` — "Peekaboo is a macOS CLI & optional
MCP server that enables AI agents to capture screenshots of applications, or the
entire system, with optional visual question answering through local or remote AI
models." **License: MIT.**

**Method note:** `gh` auth is stale in this environment (`gh auth status` → "The token
in keyring is invalid", confirmed independently of this task — `gh repo view` also
failed with a TLS error before that). Per the task's fallback instruction, everything
below was read via `WebFetch` against `api.github.com` (contents/trees JSON) and
`raw.githubusercontent.com` (file bodies) on the `main` branch, `2026-09-02`. `WebFetch`
converts each page to markdown and answers a prompt against it with a small model
before returning it to me — I did not see raw file bytes directly. I cross-checked
every quoted line against at least the surrounding function/file described by the
tool's own quote, but I could not `diff` against a second independent reader. Treat
short quoted identifiers (constant names, string literals) as reliable; treat my
paraphrased _values_ for anything not quoted verbatim as lower-confidence.

Read first per instructions: `docs/CUA-RUNTIME.md` §1 (our `cua-driver` tool contract:
`get_window_state` returns `tree_markdown` + screenshot, `[N]`-tagged actionable
elements, `capture_mode` ∈ `som`/`ax`/`vision`) and `docs/CUA-WIRING.md` §4 (perception
is the one piece not yet "considered" — `cua-driver` + `astro-screeneye` cover capture
mechanically, but there's no design behind _what_ gets sent to the brain).

## 1. What does Peekaboo actually send a model?

**A mix, assembled in a fixed pipeline, not a single artifact.** The `see` command
(`Apps/CLI/Sources/PeekabooCLI/Commands/AI/SeeCommand*.swift`, 18 files split by
concern — pipeline, capture, detection, output, menu-bar, pixel-focus) produces a
`SeeResult` JSON with (from `SeeCommand+Output.swift`):

- `screenshot_raw` — path to the unannotated screenshot
- `screenshot_annotated` — path to a Set-of-Mark-style annotated screenshot (numbered
  boxes drawn over detected elements — see `ObservationAnnotationRenderer.swift`,
  `ObservationLabelPlacer.swift` + `ObservationLabelPlacer+Scoring.swift` /
  `+Filtering.swift` for the label-placement/collision-avoidance logic)
- `ui_map` — path to a `snapshot.json` holding the structured element list
- `ui_elements` — inline array of `UIElementSummary` (id, role, title, label, value,
  bounds, actionability flags) — a **flat list, not a nested tree**
- `element_count`, `interactable_count`, `truncation` (see §2), `capture_mode`,
  `application_name`, `window_title`, `is_dialog`, `menu_bar` summary,
  `coordinate_context`, `snapshot_id` (+ `snapshot_reusable`,
  `mutation_targeting_available`) and an optional `analysis` field (the VQA answer,
  when a model was actually asked a question about the image)

So the answer to "what gets sent" is: **raw screenshot + annotated/marked screenshot +
a flattened, pre-flattened element list (not the raw AX tree) — all three together**,
plus enough session metadata (`snapshot_id`) to make a later click refer back to this
exact observation. It is deliberately _not_ "dump the AX tree and let the model parse
it" — the AX tree is consumed internally by `AXTreeCollector` and turned into
`DetectedElement`s before anything reaches JSON; nothing in the traced code path
serializes the raw `AXUIElement` hierarchy for the model to read.

Order of assembly (from the `SeeCommand+*` file split): capture pixels
(`+PixelCapturePipeline`) → run detection (`+DetectionPipeline`, which invokes
`AXTreeCollector` and, for browsers, DOM/OCR helpers per `+MenuBarOCR`) → build the
flat `ui_elements` list + annotated overlay (`+Output`) → return the composed
`SeeResult`.

## 2. How does it handle the size problem? (the ~47,500-token Finder-tree problem)

This is the most transferable finding, and it's structural, not a summarization
model. `AXTreeCollector` (`Services/UI/AXTreeCollector.swift`) enforces a hard
**`AXTraversalBudget`** with four independent caps checked during a single recursive
walk (`processElement`):

1. **Depth cap** — `guard depth < budget.maxDepth` — stop descending past N levels.
2. **Total element cap** — `guard state.elements.count < budget.maxElementCount` —
   stop the whole walk once the flat output list hits a ceiling, regardless of where
   in the tree that happens.
3. **Per-node fan-out cap** — `if children.count > budget.maxChildrenPerNode` →
   `children.prefix(budget.maxChildrenPerNode)` — a node with, say, 500 table rows
   contributes at most `maxChildrenPerNode` of them, not all 500.
4. **Wall-clock deadline** — `guard Date() < deadline` — a real timeout independent of
   the three structural caps, so a pathological tree (deep _and_ wide) can't blow the
   time budget even if it stays under the count caps.

Plus **cycle protection** — `guard state.visitedElements.insert(element).inserted` —
AX trees can legitimately contain reference cycles (menu-bar extras cross-linking to
their owning app, etc.), and revisiting one would otherwise not be caught by depth/count
alone.

Every trigger sets a corresponding flag in a `TruncationFlags` struct
(`maxDepthReached`, `maxElementCountReached`, `maxChildrenPerNodeReached`,
`deadlineReached`, `incompleteAccessibilityRead`), and that whole struct is exposed
back to the model in `SeeResult.truncation` (only present `if !self.isEmpty`) — **the
caller is told when and how it was cut, not left to silently trust a partial tree.**
On a partial/failed AX read of a specific element, the collector keeps that element's
already-discovered descendants and only omits the failing container itself
(`incompleteAccessibilityRead`), rather than dropping the whole subtree.

Two more targeted mechanisms narrow scope _before_ the budget even matters:

- **Role filtering at the leaf level.** `textualRoles` (`AXStaticText`, `AXText`,
  `AXButton`, `AXLink` per the tool's read of the file) and `textFieldRoles`
  (`AXTextField`, `AXTextArea`, `AXSearchField`) get special-cased; a helper
  `textualDescendants()` does a bounded **deep** scan (depth ≤ 3, result cap 4) only
  when a container needs its text summarized, rather than emitting every descendant
  node into the main flat list.
- **Elements with no readable role or no frame are skipped outright** — a `nil`
  `descriptor.frame` (from `AXDescriptorReader`) means it can't be clicked or pointed
  at, so it's not worth a token.

There is a second, orthogonal mechanism worth noting even though it isn't tree
pruning: `AXTraversalPolicy` gates a **web-content focus fallback**
(`shouldAttemptWebFocusFallback`) — only tried when the AX walk already found ≤20
elements (`maxElementsBeforeWebFocusFallback`), no text field is present, and it hasn't
already been retried past `maxWebFocusAttempts = 2`. This is Peekaboo recognizing that
Chromium/Electron content sometimes AX-exposes almost nothing, and falling forward to
a different capture strategy rather than trying to squeeze more out of AX.

**Net technique, generalized:** don't summarize a tree after building it — bound the
_walk itself_ on four independent axes (depth, total-count, per-node fan-out, wall
clock), report what got cut as structured metadata alongside the payload, and route
text-heavy/nested content through a separately-bounded deep-scan helper instead of
letting it inflate the main flat list.

## 3. How does it identify a clickable target, and how does an answer become a click?

**IDs are opaque, sequential, and session/snapshot-scoped — not AX paths, not stable
coordinates.** In `AXTreeCollector.processElement`:

```swift
let elementId = "elem_\(state.elements.count)"
```

i.e. `elem_0`, `elem_1`, … assigned in traversal order for _this_ detection pass, held
in an `elementIdMap: [String: DetectedElement]` alongside the flat list
(`ElementDetectionService`). The README's own framing of this is "a structured UI map
with opaque element IDs" — Peekaboo does not promise the ID means anything outside its
originating snapshot, and does not reuse coordinates or AX indices as the identifier.

Turning a model's answer (an `elem_N` string) back into a click
(`UIAutomationService+ElementActions.swift`):

1. Look up the _snapshot_, not just the element: `snapshotManager.getDetectionResult(snapshotId:)` — the id is meaningless without the `snapshot_id` `see` returned earlier, which is why `SeeResult` carries `snapshot_id`/`snapshot_reusable` explicitly.
2. Resolve the id inside that snapshot's result: `detectionResult.elements.findById(normalized)`, with a fallback attribute-matcher (`findDetectedElement(matching:in:)`) if the exact id isn't found — the tool read this as a resilience path for a slightly stale id, not the primary lookup.
3. The matched `DetectedElement` carries (or resolves to) the live `AutomationElement`/`AXUIElement` reference, and the actual action goes through `actionInputDriver.tryPerformAction(element:actionName:)` — a real `AXUIElementPerformAction`-style call on the AX object, **not** a synthesized click at stored coordinates.
4. Staleness is checked explicitly — the tool's read surfaced a guard requiring "a current UI snapshot" and a check that the element still belongs to the original process generation before acting, i.e. if the app relaunched or the window changed generation since the snapshot, the action is refused rather than clicking whatever now happens to be at that AX reference.

This is architecturally the same shape as our own `cua-driver` contract in
`docs/CUA-RUNTIME.md` §1: `get_window_state` populates an `element_index` cache keyed
per `(pid, window_id)` and every `[N]`-tagged element in `tree_markdown` is looked up
in that cache before acting — Peekaboo's `elem_N` + `snapshot_id` is the same idea
(opaque handle + scoped cache + resolve-then-act) with the scope keyed on
"detection pass" instead of "(pid, window_id)". Neither system trusts the model to
supply real coordinates or a durable path.

## 4. Permissions and macOS APIs — and degradation

Three permissions, one required-pair and one optional (`PermissionHelpers.swift` +
`PermissionsService.swift`):

| Permission                               | Required?                | Check API                                                                                                                                                      | Request API                                         |
| ---------------------------------------- | ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
| Screen Recording                         | Yes                      | `CGPreflightScreenCaptureAccess()`                                                                                                                             | `CGRequestScreenCaptureAccess()`                    |
| Accessibility                            | Yes                      | `AXPermissionHelpers.hasAccessibilityPermissions()` (wraps `AXIsProcessTrusted`-family checks; the exact call wasn't visible in the file the tool quoted from) | `AXPermissionHelpers.askForAccessibilityIfNeeded()` |
| Event Synthesizing (posting clicks/keys) | No — `isRequired: false` | `CGPreflightPostEventAccess()`                                                                                                                                 | `CGRequestPostEventAccess()`                        |

Two degradation notes worth carrying over:

- **Event Synthesizing is explicitly optional and the tool documents why it can't
  always self-heal**: a source comment the fetch surfaced says
  `CGPreflightPostEventAccess is process-cached and no live probe API exists` for
  detecting a settings-only grant while the process is already running — i.e. once a
  process starts, it may not be able to _detect_ a permission the user granted after
  launch without restarting. Screen Recording checks are separately rate-limited
  (per the same file), presumably because `CGPreflightScreenCaptureAccess` is cheap but
  frequent polling of it is still discouraged/noisy.
- **Remote/bridge mode has its own capability ceiling**: a user-facing hint string the
  tool surfaced — _"Remote bridge host cannot request Event Synthesizing permission.
  Update the host or run --no-remote..."_, with the further hint that
  `--no-remote --capture-engine cg` "works when the caller process already has
  permission" — implies that when Peekaboo runs against a remote/bridged host process
  rather than locally, it can still capture pixels (Screen Recording, CG engine) but
  loses the ability to synthesize input from that path, i.e. it degrades to
  observation-only rather than failing outright.

I could not verify from the files fetched whether missing Accessibility (as opposed to
missing Event Synthesizing) triggers a _partial_ mode — e.g. dropping to `capture_mode:
vision`-equivalent, pixels without any AX tree — or whether `see`/detection simply
errors. The task's own hypothesis (graceful vision-only fallback) is plausible given
the CLI has a documented all-pixels path, but I did not find code proving the two are
wired together as a fallback rather than being independent user-selected modes. Marked
below as unverified.

## 5. What's genuinely reusable for us

We're Rust/Tauri, already have `cua-driver`'s `get_window_state`/`screenshot` (MIT,
already wired per `docs/CUA-WIRING.md`) and `astro-screeneye`. Peekaboo is Swift/AXKit
and MIT-licensed, so the license question splits cleanly:

**License verdict: ideas only, not code.** Peekaboo's perception logic
(`AXTreeCollector`, `ElementDetectionResultBuilder`, the annotation renderer) is
Swift/AppKit/AXUIElement-based — there is nothing here that ports into a Rust binary
by copying source; MIT would _permit_ copying if the language matched, but it doesn't,
so the honest framing is "reuse the technique, reimplement in Rust against `cua-driver`
or raw AX bindings," not "vendor a file."

Concrete, reusable pieces, ranked by leverage:

1. **The four-axis traversal budget (§2) is the single highest-value idea and directly
   answers our own `docs/CUA-RUNTIME.md` Finder/47,500-token problem.** `cua-driver`'s
   `capture_mode: ax` already returns `tree_markdown`, but nothing in our notes
   describes it enforcing depth/count/fan-out/deadline caps _during_ the AX walk —
   only that the output can be huge. If `cua-driver` doesn't expose budget controls
   (`get_config`/`set_config` in our tool table doesn't list anything cap-shaped), the
   concrete next step is: either (a) find out if upstream `trycua/cua`'s `cua-driver`
   already has hidden traversal limits we haven't hit, or (b) if we ever write our own
   AX walker (e.g. for a capability `cua-driver` doesn't expose), bound it exactly this
   way — count + depth + fan-out + deadline, with truncation reported as structured
   metadata back to the brain rather than silently clipping.
2. **Report truncation as data, not silence.** Whatever perception layer we settle on
   for the Gemma-4 brain (`docs/CUA-BRAIN.md`) should surface a `truncation`-shaped
   field when a view is cut, so the model knows to ask for a narrower observation
   (e.g. "zoom into this one panel") instead of confidently reasoning from a silently
   incomplete tree. This is a data-shape decision we can make in our own Rust glue
   code regardless of what `cua-driver` returns natively.
3. **Opaque scoped-id + resolve-then-act, with a staleness guard, is exactly what
   `cua-driver` already does** (`element_index` keyed per `(pid, window_id)`,
   `docs/CUA-RUNTIME.md` §1) — nothing to change here, but Peekaboo's explicit
   process-generation staleness check is a good acceptance-test idea to add to
   `skills/cua-driver/TESTS.md`: assert that acting on an `element_index` from before
   an app relaunch is refused, not silently mis-clicked.
4. **Send three things together, not one.** Our `capture_mode` is currently an
   either/or switch (`som` / `ax` / `vision`) per the tool table in
   `docs/CUA-RUNTIME.md` §1. Peekaboo's default posture is closer to "always compose
   raw screenshot + annotated screenshot + flat element list, let the caller ignore
   what it doesn't need" — worth revisiting whether `som` mode already does this or
   whether it's still a real either/or in the underlying `cua-driver` binary; if the
   latter, that's a concrete upstream feature request instead of something we build.
5. **Nothing to take from Peekaboo's permission layer.** Our permission story is
   already handled by `cua-driver`'s `check_permissions({"prompt": false})`
   (`docs/CUA-RUNTIME.md` §1) sitting behind the same macOS TCC model Peekaboo also
   uses (Accessibility + Screen Recording, both keyed to the calling binary's code
   signature) — Peekaboo's optional-third-permission (Event Synthesizing) split is
   interesting context but doesn't change anything we'd build, since `cua-driver`
   already folds input-posting into the same grant surface it already manages.

## What I could not verify

- **Exact Accessibility check API.** `AXPermissionHelpers.hasAccessibilityPermissions()`
  is a wrapper; the tool's fetch of `PermissionHelpers.swift` did not surface the
  underlying `AXIsProcessTrusted`/`AXIsProcessTrustedWithOptions` call directly (it may
  live in a different file, e.g. inside `PeekabooAutomationKit`'s permission service
  internals, which I did not separately fetch).
- **Whether missing Accessibility triggers an automatic pixels-only fallback** in `see`,
  versus the CLI simply erroring and requiring the user to pick `--capture-engine cg`
  / a vision-only mode manually. Discussed in §4; not confirmed either way from the
  files read.
- **Exact numeric values of `AXTraversalBudget`** (what `maxDepth`, `maxElementCount`,
  `maxChildrenPerNode`, and the deadline actually are in the shipped default config).
  The tool's summarized read surfaced the _field names and guard logic_, not the
  literal default numbers — I did not find (or specifically re-query for) the config
  file/initializer that sets them.
- **Whether the annotated screenshot's bounding-box/number rendering (Set-of-Mark
  style) is literally what's shown to the _language_ model, or only to a human/VQA
  step.** `SeeResult.analysis` (the VQA answer) implies at least one path sends the
  image to a model; I did not trace whether the CLI's own agent-facing consumers (vs.
  a human running `peekaboo see` at a terminal) always attach `screenshot_annotated` to
  the model call or sometimes just the flat JSON.
- **Everything here comes through `WebFetch`'s markdown-conversion + small-model
  summarization of GitHub API responses**, not a raw `git clone` + direct file read
  (blocked by this task's boundaries and by the stale `gh` token). Every quoted
  identifier and string literal above was returned as a quote by that tool from a
  specific file I named: high confidence on those exact tokens, lower confidence on my
  own connective narrative between them, and effectively zero on anything I did not
  quote verbatim (default numeric values, above).
- **Repo scale/complexity sanity check.** The directory listing surfaced names like
  `PeekabooBridgeCertificationCrashInventoryPayload.swift`,
  `PeekabooBridgeOperationReceipts.swift`, and `MutationProof`-shaped types — a much
  larger, more heavily audited-automation-framework shape than "a screenshot CLI." I
  did not independently confirm repo size (star count, commit count, contributor
  count) or investigate what that certification/receipt/attestation layer is for; it
  wasn't relevant to the five questions asked, but it means "Peekaboo" today is a
  substantially bigger project than its README's one-line description suggests, and a
  future deeper dive into this repo should budget for that.
