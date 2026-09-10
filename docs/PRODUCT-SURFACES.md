# Product-shape spec: Astro's two surfaces — T-092

Spec + research only. No `.rs`/`.py` touched, nothing built, no weights downloaded.

**The one-line correction, up front:** the human's reference name, "GPT-6 Astra," is a
**real, just-shipped OpenAI product** (rolled out Sept 3, 2026) — but it is **not** the
ambient, always-on, screen-aware voice assistant the human is describing. That product
is Google DeepMind's **Project Astra**. GPT-6 Astra is a frontier _model_ (ChatGPT
Work/Codex, API) whose headline feature is agentic **computer use** — operating a
browser/files/tools for long-horizon tasks — plus a bolt-on desktop **voice mode**
(shared with other ChatGPT surfaces), not an ambient always-listening companion. The
interaction properties the human is actually describing — always-on, screen-aware,
proactive, memory-carrying, interruptible conversation — are Project Astra's, not GPT-6
Astra's. Both are named below; the spec that follows targets the _interaction model_,
which is what the human actually asked to copy, regardless of which product name is
attached to it.

---

## 1. Ground truth on the two reference products

### 1.1 GPT-6 Astra (OpenAI) — what the human actually named

- **`[hard]`** Rolled out starting Sept 3, 2026, to ChatGPT Plus/Pro/Business/Enterprise
  and via API/Azure/Bedrock. Headline capabilities: state-of-the-art **computer use**
  (operates a browser, files, connected tools directly), longer multi-step agentic
  tasks, strong coding/cyber/science benchmarks (ARC-AGI-3 human-parity action
  efficiency). ([openai.com/index/gpt-6-astra](https://openai.com/index/gpt-6-astra/),
  [9to5mac](https://9to5mac.com/2026/09/04/openai-releasing-major-upgrade-to-chatgpt-and-codex-with-gpt-6-astra-details-here/))
- **`[hard]`** "GPT-6 Astra sits in front of a screen, moves the cursor, types, and
  performs tasks that would normally need a human at a desk" — this is the CUA
  (computer-use-agent) framing, requiring Screen & Audio Recording + Accessibility
  permissions, same OS-permission shape Astro's own `cua_driver_enabled` already needs.
  ([9to5mac](https://9to5mac.com/2026/09/04/openai-releasing-major-upgrade-to-chatgpt-and-codex-with-gpt-6-astra-details-here/))
- **`[hard]`** Voice is a _separate_, adjacent feature: "ChatGPT Voice adds a live voice
  interface to Work and Codex in the ChatGPT desktop app" (macOS/Windows) — not part of
  the Astra model card itself, and no source found describing it as always-on or
  ambient. ([9to5mac](https://9to5mac.com/2026/09/04/openai-releasing-major-upgrade-to-chatgpt-and-codex-with-gpt-6-astra-details-here/))
- **`[hard]`** OpenAI's separate full-duplex voice tech, **GPT-Live**, is the thing that
  actually has the barge-in property: "the model listens and speaks simultaneously, so
  you can interrupt it, pause mid-sentence, or talk over it" — continuous audio in/out,
  not turn-by-turn silence detection. This is a distinct product from GPT-6 Astra, not
  one of its named capabilities. ([openai.com/index/introducing-gpt-live](https://openai.com/index/introducing-gpt-live/),
  [deeplearning.ai](https://www.deeplearning.ai/the-batch/one-model-talks-another-one-thinks))
- No source found describing GPT-6 Astra itself as always-listening, proactive
  (summons-itself vs. summoned), or screen-aware in the ambient sense (it _acts_ on a
  screen when given a task; it does not _watch_ the screen passively and comment
  unprompted). **Unverified** beyond what's cited above.

### 1.2 Project Astra (Google DeepMind) — what the human is actually describing

- **`[hard]`** "Takes in a constant stream of audio and video input, interprets things
  about its environment in real time, and interacts with the user in a conversational
  manner." Screen-aware via phone camera or screen-share.
  ([deepmind.google/models/project-astra](https://deepmind.google/models/project-astra/))
- **`[hard]`** "Can intuitively start conversations, and respond in the moment — without
  interrupting or time lag" — proactive, not purely summoned.
  ([deepmind.google/models/project-astra](https://deepmind.google/models/project-astra/))
- **`[hard]`** Cross-session and cross-device memory: "learns and retains user
  preferences," "cross-device memory means you can switch devices and carry on the same
  conversation." ([deepmind.google/models/project-astra](https://deepmind.google/models/project-astra/))
- **`[hard]`** "Improved audio input and output for smooth communication... without
  interruptions" and "ignores distractions, like background conversation and irrelevant
  speech" — reads as low-latency, continuous listening with noise/attention filtering,
  though the page does not use the term "barge-in" explicitly. **`[soft]`** whether this
  extends to true full-duplex (user interrupting Astra mid-reply) — not directly quoted
  on the page checked; inferred from "smooth communication... without interruptions"
  language, not confirmed.
  ([deepmind.google/models/project-astra](https://deepmind.google/models/project-astra/))
- Invocation method (wake word vs. button vs. always-on mic) — **unverified**, not
  stated on the page checked.

### 1.3 The 5–8 interaction properties worth copying (ignoring anything cloud-scale)

These are picked because they're properties of an _interaction model_, not properties
that require cloud compute — each is annotated with whether it's cheap or expensive
on-device:

1. **Screen-awareness on demand** (share/point at what you're looking at) — cheap,
   Astro already has this primitive via `cua_driver`/AX tree + screenshot capture.
2. **Conversational voice out, not just transcript** — cheap at small-model scale
   (Kokoro-82M, already wired per `docs/TTS-TRACK.md`/T-085/T-089), though code-switch
   voice cloning (the Chatterbox path) is the more expensive version of this property.
3. **Proactive-or-summoned duality** — cheap to _design_ (a policy choice, not a model
   size requirement), but risky to _get right_ (see §2's boundary discussion — the
   proactive half is exactly what must be refused for Surface B, see §2.4).
4. **Full-duplex / barge-in** — **expensive**: GPT-Live's continuous listen-while-speak
   architecture is a purpose-built model family, not a wrapper over a normal
   request/response LLM. Astro's realistic on-device version is half-duplex with fast
   turn-taking (interrupt-to-cancel, not true simultaneous listen+speak) — see §2.3.
5. **Cross-session memory** — cheap in principle (a local store), expensive in scope
   discipline (deciding what's remembered and for how long is a product decision, not
   an engineering one — out of scope for this doc beyond flagging it).
6. **Low-latency turn-taking without waiting for a long silence** — the "two-second
   thinking pause makes it barge in" failure mode GPT-Live's own writeup names as the
   thing it fixed — worth copying as a _design constraint_ on Surface B's turn-end
   detection (§2.3), independent of whether Astro ever gets true full-duplex.
7. **Acting on the screen it's aware of** (computer use), not just describing it — this
   is GPT-6 Astra's actual headline property and Astro already has the equivalent
   design (`cua_agent`) even if the brain differs.
8. **NOT worth copying: ambient/always-on listening as a default.** Both references
   frame this as a privacy-heavy, cloud-supported default. Astro's own standing
   constraint (`docs/PROJECT-SUMMARY.md`: "fully on-device, no audio leaves the
   machine") doesn't prohibit always-on _locally_, but always-on capture of a shared
   mic that also feeds the shipping dictation tool is exactly the boundary problem in
   §2 — copying this property naively is the single biggest risk in this whole spec.

---

## 2. The two surfaces and their boundary

### 2.1 Surface A — the dictation app (shipping, do not redesign)

**Owns:** press-hotkey → speak → release/re-press → transcript typed into whatever app
has OS focus. Invisible, instant, no back-and-forth. This is Astro's actual daily-use
product for the human right now (per `docs/PROJECT-SUMMARY.md`, 101 commits of work
have gone into making this reliable and honest about its own state).

**Must never grow into:**

- A conversation. Dictation has no turns, no replies, no memory of what was said last
  time. If Surface B's code ever adds a reply, a wake-word listener, or a "did you mean"
  clarification to Surface A's hotkey path, that is scope creep into a different
  product, and it is the single most damaging mistake this spec can enable.
- A place that decides "was that dictation or a command to you." Surface A's contract
  is: whatever is spoken while its hotkey is held/toggled gets typed, verbatim, always.
  No intent classification, no silent redirection, ever, inside Surface A itself.
- Continuous/ambient listening. Surface A is pull-based (human presses a key); it has
  no "always on" mode today and this spec does not propose adding one to it.

### 2.2 Surface B — the assistant (new)

Conversational + agentic: the human talks, it talks back (Kokoro TTS per the existing
seam), it can see the screen (screenshot/AX tree via `cua_driver`) and act on it (via
the `cua_agent` turn loop and MCP tool surface already designed in
`docs/CUA-BRAIN.md`/`docs/HARNESS-ARCHITECTURE.md`).

- **Invocation: a separate hotkey, not a wake word.** Recommendation, with reasoning in
  §2.4 below.
- **Visual form:** a distinct always-available affordance — not reusing the dictation
  overlay. Concretely: a menu-bar icon/small floating panel (parallel to the existing
  recording overlay's `OverlayWindowManager`-style pattern already proven for Surface A)
  that shows listening/thinking/speaking state distinctly from dictation's own overlay,
  so the human's eyes can tell which surface is live without reading text. Reusing
  Surface A's recording indicator for Surface B would recreate exactly the
  boundary-confusion problem §2.3 exists to prevent — a different indicator is a
  cheap, high-value guardrail, not a nice-to-have.
- **Barge-in:** realistic on-device target is _interrupt-to-cancel_, not GPT-Live's true
  full-duplex (§1.3 item 4) — speaking while Astro is talking stops playback and starts
  a new capture, rather than the model continuing to compose while listening
  simultaneously. This is a scope-honest downgrade from the reference, not an oversight:
  full-duplex needs a model built for continuous audio in/out; Astro's reply LLM (per
  `docs/REPLY-BRAIN.md`, in flight — see §3) is a standard turn-based chat/tool model.
- **How a turn ends:** VAD-based end-of-utterance (Astro already has Silero VAD wired
  for Surface A's own pipeline) plus a hard cap, mirroring GPT-Live's own stated fix for
  "silence-based turn detection barges in during a thinking pause" — i.e. don't rely on
  silence alone if it's cheap to avoid, but this is a smaller, well-understood problem
  compared to full duplex, and Astro's VAD is already production-tested on Surface A's
  audio path.

### 2.3 The boundary — one microphone, two surfaces, one primary risk

**The primary risk, named plainly:** getting this wrong makes the shipping dictation
tool worse. Surface A is in heavy daily use; any latency, false-positive redirection, or
even perceived unpredictability introduced by Surface B sharing its input path is a
regression on a tool the human depends on today. This is why §2.1 says "must never
grow into" — the failure mode to design against is not "the assistant doesn't work
well," it's "dictation stops being instant and gets slower or wrong because the system
is now guessing at intent."

**Candidate disambiguation mechanisms, enumerated with failure modes:**

| Mechanism                                                                                        | How it'd work                                                                                                                                                                               | Failure mode                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Separate hotkeys** (recommended)                                                               | `ctrl+space` (existing) = dictation; a new distinct binding (e.g. `ctrl+option+space`) = assistant. Two independent code paths, two independent audio captures, zero shared decision logic. | Requires the human to remember/reach a second key combo. Mitigated: Astro already trains this muscle-memory pattern — `ctrl+space` vs `ctrl+shift+space` (dictation vs. dictation+post-process) already exist as sibling bindings in `settings.rs` today, so a third binding is an established UX pattern, not a new one.                                                                                                                                                                                                                                                                                                   |
| **Wake word** (e.g. "Hey Astro")                                                                 | Always-on lightweight keyword spotter listening continuously; on detection, opens the assistant surface.                                                                                    | (a) Requires a continuously-running mic listener — directly collides with §2.1's "Surface A must never grow ambient listening" and doubles battery/CPU cost for a feature running at all times, not just when invoked. (b) False positives/negatives on a wake-word spotter are exactly the "system started guessing" failure the primary risk warns about — an accidental trigger during dictation would visibly break the shipping tool's trust. (c) On-device wake-word spotters have a real false-accept rate; the cost of a false accept here is not "wrong answer," it's "interrupted the human's current dictation." |
| **Focus/app context** (e.g. assistant activates only when no text field has focus)               | Infer intent from which app/element currently has keyboard focus.                                                                                                                           | Fragile and silent: many legitimate dictation targets (Slack, Notes, a browser address bar) have focus states that are hard to distinguish reliably from "no target," and a wrong inference fails _silently_ — the human doesn't get an error, they get their words typed into the wrong place or spoken back instead of typed. Silent failure modes are worse than a loud one for a tool used many times a day.                                                                                                                                                                                                            |
| **Intent classification on the transcript**                                                      | Run ASR first (shared with dictation), then classify the resulting text as "dictation" vs. "command to assistant."                                                                          | Requires committing to full ASR _before_ knowing which surface should have received the audio — adds latency to Surface A's instant-typing contract for every utterance, not just assistant ones (this alone violates "must never grow into" in §2.1). Also a genuine ambiguity problem: "remind me to call Sarah tomorrow" is plausibly dictation (typing a note) or a command (assistant sets a reminder) with no reliable linguistic signal separating the two without more context than a single utterance provides.                                                                                                    |
| **Explicit mode toggle** (a persistent on/off switch, e.g. menu-bar toggle "Assistant mode: on") | Human explicitly flips a mode; while on, the _same_ hotkey routes to the assistant instead of dictation.                                                                                    | Removes today's zero-ambiguity contract for Surface A ("this hotkey always dictates") and replaces it with a stateful "which mode am I in right now" burden — worse for exactly the daily-use case the human values Surface A for, since a forgotten toggle state means dictation silently doesn't dictate.                                                                                                                                                                                                                                                                                                                 |

**Recommendation: separate hotkeys, no shared decision logic between the two paths.**
This is the only mechanism in the table with zero inference, zero added latency to
Surface A, and zero silent-failure mode — the human's own keypress _is_ the
disambiguation, decided before any audio is even captured. It costs a second
muscle-memory binding to learn, which is the cheapest failure mode of the five listed
and is already a pattern the human has adopted once before (`ctrl+space` vs
`ctrl+shift+space`). Concretely: keep Surface A's existing `default_shortcut` /
`default_post_process_shortcut` untouched, add a third binding (e.g.
`cua_agent_shortcut`, mirroring the existing `ShortcutBinding` struct shape in
`settings.rs`) gated behind `cua_agent_enabled`, defaulting to something that does not
collide (e.g. `ctrl+option+space` on macOS). No new shared code path is needed between
Surface A and Surface B's hotkey handlers — they should stay as independent as `cua_agent_enabled`/`cua_driver_enabled` already are from the dictation manager today.

### 2.4 On "proactive" (§1.3 item 3) — explicitly refused for v1

Project Astra's "intuitively starts conversations" property is **not recommended for
Surface B's first build.** A locally-running assistant that decides on its own to speak
requires exactly the kind of ambient, always-evaluating listening loop §2.3 just ruled
out for disambiguation reasons, plus a much harder open question (when is it
_appropriate_ to interrupt) that has no on-device answer proposed anywhere in this
project's docs today. Surface B should be **purely summoned** (hotkey-invoked) for the
first build; proactive behavior is a possible future direction, not part of this spec's
recommendation, and reintroducing it later would need its own boundary analysis against
Surface A, not an assumption that §2.3's hotkey answer still holds once the assistant
can also speak unprompted.

---

## 3. What we already have vs. what is missing

Read directly, not re-derived: `docs/PROJECT-SUMMARY.md`, `docs/CUA-BRAIN.md`,
`docs/TTS-TRACK.md`, `docs/MEMORY-BUDGET.md`, `docs/HARNESS-ARCHITECTURE.md`,
`server/tts/`, `src-tauri/src/managers/cua_agent/`.

| Surface B needs                                                               | Status                                                      | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ----------------------------------------------------------------------------- | ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Speech in (ASR)                                                               | **(a) exists and works**                                    | Shipping code-switch ASR is Surface A's core; same pipeline is the obvious reuse for Surface B's capture, per a separate hotkey (§2.3) rather than a separate model.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Screen perception (screenshot + AX tree)                                      | **(a) exists and works**                                    | `cua_driver` manager + `element_resolution.rs`'s AX-tree-only grounding (proven by _removing_ a worse pixel-coordinate approach, T-067) — `docs/HARNESS-ARCHITECTURE.md` §3.                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Agentic tool-use loop (perceive→decide→act)                                   | **(a) exists and works, Rust, unit-tested**                 | `src-tauri/src/managers/cua_agent/turn_loop.rs` + `policy.rs` + `mcp_client.rs`, 5,677 LOC, step cap + rejection-abort + fail-closed parsing all present (`docs/HARNESS-ARCHITECTURE.md` §3 table). Retry/backoff, token budget, and context compaction were the three gaps that doc found — **now closed**: `retry.rs` (T-087) and `budget.rs` (T-088, includes compaction) both exist in `cua_agent/` per this repo's recent commits.                                                                                                                                                                 |
| A brain to reason over screen + tools                                         | **(b) exists but unwired to a "conversational reply" role** | Two `InferenceEngine` implementations exist (`gemma_engine.rs`, `lfm_engine.rs`) but both are built for the CUA tool-calling loop (decide-a-click), not for generating a spoken conversational reply. **Which model generates Surface B's spoken replies is `docs/REPLY-BRAIN.md`'s open question, being written concurrently — this doc treats that as an unresolved dependency and does not pre-empt it.**                                                                                                                                                                                            |
| Speech out (TTS)                                                              | **(b) exists, partially wired, English-only today**         | `server/tts/` has a real router/segmenter seam (T-085) and a now-actually-synthesizing Kokoro-82M engine (T-089, `kokoro_mlx.py` — a real bug fix landed, not just plumbing). Kokoro has **no Gujarati voice at all** and no voice cloning; Hindi voices exist but are off by default pending a quality check. Code-switched (Hindi/Gujarati/English mixed) speech output has **no verified working engine** — `docs/TTS-TRACK.md`'s own finding is that _no_ evaluated engine does native mid-utterance code-switch; Chatterbox+Indic-LoRA is the recommended path but is an unrun spike, not shipped. |
| A distinct invocation + visual surface for the assistant                      | **(c) does not exist**                                      | No second hotkey binding, no assistant-specific overlay/menu-bar UI exists in the codebase today — `cua_agent_enabled`/`cua_driver_enabled` are backend flags with no user-facing invocation surface yet.                                                                                                                                                                                                                                                                                                                                                                                               |
| Barge-in / interrupt-to-cancel during playback                                | **(c) does not exist**                                      | No mechanism found to stop in-progress TTS playback on new speech input; Surface A has no analogous need (it never talks back) so nothing to reuse.                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Hardware-tier-aware model swapping (so Surface B degrades gracefully on 16GB) | **(b) designed, not implemented**                           | `docs/MEMORY-BUDGET.md` §4 specifies a `hardware_tier` + `cua_brain_variant` settings design (detect-then-override) but states plainly this is a recommendation, not existing code.                                                                                                                                                                                                                                                                                                                                                                                                                     |

---

## 4. The on-device memory wall — does it fit on a 16GB M4?

**No — not for the full concurrent experience. Say that plainly, because the human
uses a 16GB machine daily** (per `docs/MEMORY-BUDGET.md`, "Tier B — Rishi's machine,"
and the task's own framing that a 16GB Mac is a real daily target).

Restating `docs/MEMORY-BUDGET.md`'s arithmetic (Tier B, 16GB), since that doc already
did this work and this section should not re-derive it:

| Component                                             | Resident          | Note                                                                                                                      |
| ----------------------------------------------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------- |
| ASR (code-switch, Surface A + B share it)             | 5.18 GB           | measured/task-stated figure                                                                                               |
| TTS (current pick, Chatterbox 0.5B, pending T-052)    | ~3.0 GB           | placeholder; Kokoro alone would be far smaller (~630MB per this task's own stated figure) but Kokoro can't cover Gujarati |
| Astro app itself (Tauri/WebView)                      | 0.3–0.5 GB        | assumption, unmeasured                                                                                                    |
| macOS floor (WindowServer, daemons)                   | 4–6 GB            | assumption, unmeasured, general Apple Silicon experience                                                                  |
| **Fixed cost before any reasoning brain loads**       | **~12.5–14.7 GB** | out of 16 GB total                                                                                                        |
| **Remaining budget for a VLM/reply brain + KV cache** | **~1.3–3.5 GB**   |                                                                                                                           |

Gemma 4 12B (4-bit, 6.3GB) does not fit in that remaining budget at all. Even
LFM2.5-VL-3B (2.2GB, the smallest currently-cached candidate) fits only in the wider
end of that range and leaves near-zero room for KV cache — i.e. essentially no
multi-turn conversation memory once loaded.

**Doing the arithmetic honestly for Surface B specifically** (ASR + reply brain + TTS +
possibly a vision model, all wanting to be resident at once, per this task's framing):
even before adding a _fourth_ resident model (a vision-language model distinct from
whatever `docs/REPLY-BRAIN.md` picks for spoken replies, if that turns out to be a
separate model from the CUA brain), the fixed ASR+TTS+OS+app cost alone already
consumes 12.5–14.7GB of 16GB. There is no configuration in which Surface B runs at full
capability (screen-aware + conversational + acting) concurrently with Surface A's ASR
resident, on a 16GB machine, without an unload/sequencing policy.

**What has to be swapped or shed on 16GB**, per `docs/MEMORY-BUDGET.md` §3's own
recommendation, restated here as it applies to Surface B specifically:

1. **Sequence, don't co-reside.** Keep ASR always-warm (Surface A's core loop must not
   regress). Load the reasoning brain only for the duration of an active Surface B
   session; unload it when Surface B is dismissed. Treat TTS as load-on-demand, not
   always-resident — it's only needed after the brain has already produced a reply.
2. **Smallest available brain**, and even then with near-zero KV cache room — meaning
   very short retained conversation history on Surface B (single-digit turns), not the
   ~24-turn figure the 48GB tier can afford.
3. **Accept load/unload latency** as a visible, named cost of the 16GB tier rather than
   a silent degradation — the human should see "loading assistant…" the first time
   Surface B is invoked in a session, not experience an unexplained multi-second stall.

**What tier makes this effortless:** a 48GB tier (e.g. M5 Pro/M4 Pro-Max 48GB, per
`docs/MEMORY-BUDGET.md` §1) fits ASR + TTS + Gemma 4 12B (even 8-bit) + a real KV cache
simultaneously with 10–20GB to spare, and needs none of the sequencing tricks above —
Surface B can simply always be warm.

**Bottom line for the human's daily 16GB machine: the full always-ready experience does
not fit. A sequenced, session-scoped, short-memory version of Surface B does fit, with
a visible cold-start cost each time it's invoked.** This is a product decision the
human should make consciously (ship the degraded 16GB experience vs. treat Surface B as
a 48GB-tier feature), not something this spec can resolve unilaterally.

---

## 5. Phased build order — what makes Surface B minimally real first

1. **Hotkey + visual affordance only, no brain.** Wire the second hotkey (§2.3), a
   distinct overlay/menu-bar state, and a stub that just transcribes-and-echoes back via
   TTS (no tool use, no screen). Proves the invocation/boundary design (§2) end-to-end
   before any brain complexity — this is also the cheapest place to catch a
   hotkey-collision or overlay-confusion problem, before it's entangled with model
   loading.
2. **Wire in the reply brain once `docs/REPLY-BRAIN.md` lands**, English-only replies via
   Kokoro (already synthesizing, T-089). No screen awareness yet — a talking-only
   assistant, still summoned-only (§2.4), still no code-switch TTS.
3. **Add screen perception + the existing `cua_agent` turn loop** — Surface B can now see
   and act, reusing `turn_loop.rs`/`policy.rs`/`mcp_client.rs` as-is (§3 — this layer is
   already built and tested).
4. **Add interrupt-to-cancel barge-in** (§2.2) once the basic turn-taking loop is proven
   stable — this is a UX-polish layer on top of a working conversational loop, not a
   blocker to shipping something real.
5. **Hardware-tier sequencing policy** (§4) — implement the `hardware_tier` +
   `cua_brain_variant` settings `docs/MEMORY-BUDGET.md` §4 already designed, so the 16GB
   degraded path is a deliberate, tested mode rather than an accidental out-of-memory
   crash discovered by a real user.
6. **Code-switched TTS** (Hindi/Gujarati/English in one reply) — last, because
   `docs/TTS-TRACK.md`'s own finding is that no engine does this natively; it needs the
   segment-and-concatenate spike that doc calls for, independent of everything else in
   this list, and English-only replies (step 2) already make the assistant usable.

## 6. The 3 riskiest unknowns

1. **`docs/REPLY-BRAIN.md`'s outcome is a hard dependency for step 2 above**, and this doc
   deliberately does not guess at it. If the chosen reply model is large, §4's memory
   arithmetic gets worse on the 16GB tier, possibly worse than the CUA-brain-only
   numbers used here (which don't yet assume a _fourth_ resident model beyond
   ASR+TTS+CUA-brain).
2. **No disambiguation mechanism has been tested against a real human's actual usage
   pattern.** §2.3's recommendation (separate hotkeys) is the lowest-inference,
   lowest-risk choice on paper, but whether a second muscle-memory binding actually
   sticks for daily use — versus becoming a source of missed invocations or accidental
   dictation-hotkey presses — is unverified and should be checked with the human
   directly before large amounts of engineering go into Surface B's invocation path.
3. **Code-switched TTS has zero verified working implementation anywhere in this
   project.** Every engine `docs/TTS-TRACK.md` evaluated fails at native mid-utterance
   code-switching; the recommended fallback (segment-and-concatenate with Chatterbox +
   an unverified third-party Indic LoRA) is an un-run spike, not a proven path. If that
   spike fails, Surface B's voice-out for Hindi/Gujarati content has no known good
   answer today — this is a real risk to the product's stated differentiator
   (code-switching), not just to Surface B's polish.
