# TTS track: the swappable seam, and the code-switch engine question

Scope: T-040. Two independent halves — (a) a protocol seam in Clicky's Swift
companion so TTS is no longer hardwired to ElevenLabs, and (b) an engine
recommendation for the thing this product is actually for: Hindi/Gujarati/
English mixed **within a single utterance**, on-device.

Sources read: `leanring-buddy/ElevenLabsTTSClient.swift`,
`CompanionManager.swift`, `CompanionVisionModelClient.swift` (the
`CompanionModelProvider` pattern this seam copies), `CompanionHTTPServer.swift`,
`Info.plist`, and this repo's `HANDOFF.md` §7b (control pane) and §9.8, which
already flags the open question this doc closes: _"does Chatterbox handle
code-switched Devanagari/Gujarati at all?"_ Engine claims below are checked
against vendor docs/repos, not assumed; each has a confidence note.

---

## (a) The swappable seam

### The problem

`ElevenLabsTTSClient` (`leanring-buddy/ElevenLabsTTSClient.swift`) is a
concrete `final class`, not a protocol conformer. `CompanionManager` holds it
as a typed `lazy var`:

```swift
private lazy var elevenLabsTTSClient: ElevenLabsTTSClient = {
    return ElevenLabsTTSClient(proxyURL: "\(Self.workerBaseURL)/tts")
}()
```

...and calls `elevenLabsTTSClient.speakText(_:)`, `.isPlaying`, and
`.stopPlayback()` directly at four call sites (`CompanionManager.swift:610,
750, 866, 900`). There is no seam to swap in a second engine — every new
engine means editing `CompanionManager` again. Compare
`CompanionModelProvider` (`CompanionVisionModelClient.swift:96`), which
_does_ have a clean seam: an enum resolved once from Info.plist, each case
carrying a `CompanionModelProviderConfiguration` (display name, base URL,
model id, wire format). `CompanionTTSClient` copies that shape for TTS.

### The protocol

```swift
/// Anything that can speak text out loud and report/interrupt its own
/// playback. `CompanionManager` talks to exactly this surface — never to a
/// concrete engine class — so a second TTS engine is a new conformer, not a
/// `CompanionManager` edit.
@MainActor
protocol CompanionTTSClient: AnyObject {
    /// Synthesizes and plays `text`. Returns once playback has started (not
    /// once it has finished) — callers observe `isPlaying` to wait for
    /// completion, matching `ElevenLabsTTSClient`'s existing contract.
    /// Cancellation-safe: a `Task` cancellation during synthesis must stop
    /// before playback starts, not after.
    func speakText(_ text: String) async throws

    /// Whether audio is currently playing back.
    var isPlaying: Bool { get }

    /// Stops any in-progress playback immediately and releases the player.
    func stopPlayback()
}
```

`ElevenLabsTTSClient` already matches this shape exactly (see the read above:
`speakText`, `isPlaying`, `stopPlayback` are already its three public
members) — the file only needs `: CompanionTTSClient` added to its
declaration, no method changes.

### Selection, mirroring `CompanionModelProvider`

```swift
/// Which engine renders spoken output. Resolved once at startup from
/// Info.plist, exactly like `CompanionModelProvider`.
enum CompanionTTSProvider: String {
    /// ElevenLabs over the Cloudflare Worker proxy. The upstream default —
    /// an unconfigured build behaves exactly as before.
    case elevenlabs
    /// On-device, code-switch-capable engine. See engine comparison below
    /// for which model backs this case.
    case local

    /// Reads `CompanionTTSProvider` from Info.plist, defaulting to
    /// `.elevenlabs` so an unconfigured build is unchanged.
    static func resolvedFromAppBundle() -> CompanionTTSProvider {
        guard let rawValue = AppBundleConfiguration.stringValue(forKey: "CompanionTTSProvider"),
              let provider = CompanionTTSProvider(rawValue: rawValue.lowercased()) else {
            return .elevenlabs
        }
        return provider
    }

    /// Builds the concrete client for this provider. `CompanionManager`
    /// calls this once, at the same point it currently constructs
    /// `elevenLabsTTSClient` lazily, and stores the result as
    /// `any CompanionTTSClient` — not as a concrete type.
    @MainActor
    func makeClient(workerBaseURL: String) -> CompanionTTSClient {
        switch self {
        case .elevenlabs:
            return ElevenLabsTTSClient(proxyURL: "\(workerBaseURL)/tts")
        case .local:
            return LocalTTSClient() // engine TBD — see comparison below
        }
    }
}
```

### File-by-file change list

All paths relative to `~/Github_project_portfolio/clicky-astro/leanring-buddy/`:

| File                             | Change                                                                                                                                                                                                                                                                                                                                                                           |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CompanionTTSClient.swift` (new) | The protocol above, plus `CompanionTTSProvider` enum. Mirrors `CompanionVisionModelClient.swift`'s split of "provider enum" from "client protocol".                                                                                                                                                                                                                              |
| `ElevenLabsTTSClient.swift`      | Add `: CompanionTTSClient` to the class declaration. No method bodies change — it already satisfies the protocol.                                                                                                                                                                                                                                                                |
| `LocalTTSClient.swift` (new)     | New conformer wrapping whichever engine part (b) selects. Same three members; internally may shell out to a bundled sidecar process or an embedded model runtime — that's this file's private concern, invisible to `CompanionManager`.                                                                                                                                          |
| `CompanionManager.swift`         | Change `private lazy var elevenLabsTTSClient: ElevenLabsTTSClient` to `private lazy var ttsClient: any CompanionTTSClient = CompanionTTSProvider.resolvedFromAppBundle().makeClient(workerBaseURL: Self.workerBaseURL)`. Rename the four call sites (`elevenLabsTTSClient.speakText` → `ttsClient.speakText`, etc. at lines ~610, 750, 866, 900) — pure rename, no logic change. |
| `Info.plist`                     | Add `CompanionTTSProvider` key (string, default `elevenlabs`), placed next to the existing `CompanionModelProvider` key for discoverability.                                                                                                                                                                                                                                     |
| `CompanionPrivacyPolicy.swift`   | Optional follow-up, not required for the seam itself: if the local engine ever needs a privacy gate analogous to `assertMaySend(images:to:)`, add a TTS-specific check keyed on `CompanionTTSProvider.isRemote` (only `.elevenlabs` is remote — mirrors `CompanionModelProvider.isRemote` at `CompanionVisionModelClient.swift:161`).                                            |

No change needed to `CompanionHTTPServer.swift` — it doesn't reference TTS
today. No change to `CompanionKeychainStore.swift` unless the chosen local
engine needs its own API key (Chatterbox/Kokoro/IndicF5 below do not; they
run offline).

This is a design-only pass — **no Swift was compiled and no Xcode build was
run**, per this task's boundaries.

---

## (b) The code-switch-capable engine

### The actual question

The Desktop control pane (`HANDOFF.md` §7b) already lists Chatterbox as the
default TTS row and flags the unresolved gate: _does it handle code-switched
Devanagari/Gujarati at all?_ That's the wrong first question, though — the
harder one, and the one this product needs answered, is narrower: **does the
engine keep one voice consistent across a script change inside a single
call** (Devanagari → Latin → Gujarati), or does it require the caller to
split the utterance and call the engine three times — and if it's the
latter, does re-cloning per-segment actually stay timbre-consistent, or drift?

Every engine below turns out to answer that the same way, which is itself
the finding.

### Engine comparison

| Engine                                                                      | Hindi                                  | Gujarati                                                                                 | English                                                                     | Native mid-utterance code-switch                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Voice cloning                                                                                                  | On-device                                                                                                                                                                  | License                                                                                         | Confidence                                                                                                                                                                                                                                                                             |
| --------------------------------------------------------------------------- | -------------------------------------- | ---------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ElevenLabs** (current)                                                    | ✅ cloud                               | ✅ cloud                                                                                 | ✅                                                                          | Unverified, but irrelevant — cloud-only, contradicts the on-device goal already recorded in `HANDOFF.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | ✅                                                                                                             | ❌ cloud                                                                                                                                                                   | proprietary                                                                                     | — (out of scope, control baseline only)                                                                                                                                                                                                                                                |
| **Kokoro-82M**                                                              | ❌ not in language list                | ❌                                                                                       | ✅                                                                          | N/A — no Indic support at all                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | ❌ (fixed voice bank, no cloning — matches the Desktop plan's existing "Kokoro cannot clone voices" note)      | ✅ (Apache-2.0, ONNX, 82M params)                                                                                                                                          | Apache-2.0                                                                                      | High — language list and no-cloning claim both confirmed against the model card/CLI docs                                                                                                                                                                                               |
| **Chatterbox Multilingual (base, v2/v3)**                                   | ✅ (one of the 23 supported languages) | ❌ not in the base 23-language list                                                      | ✅                                                                          | ❌ — open feature request (`resemble-ai/chatterbox` issue #346, filed 2025-11-07): the API takes one `language_id` per call, forces secondary-language words through the primary language's phonetics, and the maintainers' own workaround is "segment by language, synthesize separately, concatenate" — which the issue itself says produces inconsistent prosody and **voice-characteristic mismatches** across segments                                                                                                                                                                                                                                                                                                                                                                                | ✅ zero-shot from 10s reference audio, and cross-language (clone in one language, speak in another)            | ✅ (MIT, 0.5B, ~3GB — this is the model already downloaded per `HANDOFF.md`)                                                                                               | MIT                                                                                             | High — the no-code-switch gap is confirmed by an open upstream issue, not inferred                                                                                                                                                                                                     |
| **Chatterbox + community Indic LoRA** (`reenigne314/chatterbox-indic-lora`) | ✅                                     | ✅ (adapter adds Gujarati, Marathi, and other Indic graphemes on top of base Chatterbox) | ✅                                                                          | Same ❌ as base Chatterbox — the LoRA adds grapheme coverage, not a code-switch mechanism                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Inherits base Chatterbox cloning                                                                               | ✅                                                                                                                                                                         | Base MIT; adapter is a third-party community upload — its own license/quality bar is unverified | Low-medium — adapter existence and claimed language coverage confirmed on Hugging Face, but no independent quality or license audit done here                                                                                                                                          |
| **XTTS-v2 (Coqui)**                                                         | ✅ native                              | ❌ not in the 17-language list                                                           | ✅                                                                          | "Partial" — Coqui's own docs describe feeding code-switched text with a matrix-language ID token, i.e. still requires the caller to mark the switch point, not automatic detection                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | ✅ zero-shot, 6s reference, cross-language                                                                     | ✅                                                                                                                                                                         | Code MIT; pretrained weights CC-BY-NC (non-commercial)                                          | Medium — language list and cloning confirmed; "partial" code-switch behavior is Coqui's own characterization, not independently tested here                                                                                                                                            |
| **IndicF5 (AI4Bharat)**                                                     | ✅ native                              | ✅ native (1 of 11 trained Indic languages)                                              | ❌ **not supported in the base model** — no English in its 11-language list | Ambiguous, flagged explicitly: AI4Bharat's own demo shows a Telugu→English→Telugu utterance rendered correctly, because the training corpora (Rasa, IndicVoices-R) contain naturally-occurring code-mixed speech with English loanwords already written in Indic script. That is **not** the same claim as "hands it raw Latin-script English and it works." A community fork (`Saravananravi/indicf5-hinglish`) exists specifically because it doesn't: the base model allocates synthesis time by **UTF-8 byte count**, and Devanagari runs ~3 bytes/char vs. ASCII's 1, so Roman-script spans get ~3× too little time and get truncated — the fork's write-up reports 21/30 silent outputs on the unpatched model. The fork adds a duration patch + IndicXlit script normalization to fix exactly this. | ✅ zero-shot, from one reference clip + its transcript (3 inputs required, not 2 — extra integration friction) | ✅, but slow on Apple silicon: AI4Bharat's own benchmark reports RTF 5.56 on MPS (i.e. ~5.6× slower than real-time to render 10s of speech) — CPU numbers aren't published | Base MIT                                                                                        | Medium — language coverage and the byte-count truncation bug are both independently documented (model card + fork's own bug writeup); the community fork's fix quality is not independently verified, and no CPU/ANE performance number exists to confirm real-time viability on a Mac |

### What this comparison actually shows

**No engine here does native mid-utterance code-switching.** Every one of
them resolves language either per-call (`language_id` argument) or per
training-corpus script convention, not per-token inside one synthesis pass.
The honest options are:

1. **Segment-and-concatenate**, with the same cloned-voice reference audio
   reused for every segment, regardless of which engine is chosen. This is
   what Chatterbox's own maintainers point to as the current workaround, and
   it is the only path that's actually verified to exist today for any of
   these engines.
2. Accept an engine whose training data already contains naturally-occurring
   code-mixing (IndicF5) and hope the _within-script_ loanword case is
   common enough to not need segmentation — but this doesn't cover a
   Devanagari→Latin _script_ boundary (the case in T-040's own example),
   only same-script code-mixing, so it's not a substitute for (1).

Given that, the choice isn't really "which engine avoids segmentation" —
none do — it's "which engine gives the segmentation wrapper the fewest gaps
to paper over": needs Gujarati natively (rules out Kokoro, base Chatterbox,
XTTS-v2), needs a workable English span (rules out base IndicF5 unless the
hinglish patch is adopted), and needs voice cloning so the concatenated
segments don't audibly change speaker (rules out Kokoro entirely).

### Recommendation

**Chatterbox Multilingual + the Indic LoRA adapter, driving a
segment-and-concatenate wrapper inside `LocalTTSClient`, with a mandatory
spike before committing further engineering.**

Reasoning: it is the only candidate that is (a) already downloaded and
integrated as the render engine in the user's separate Full-Cast Audiobook
Pipeline work — zero net-new infra — (b) MIT-licensed at the base, (c) has
verified voice cloning that is explicitly cross-language (clone once, speak
Hindi/Gujarati/English from the same reference), which is the property that
actually matters for "one consistent voice across the mid-sentence switch."
Gujarati coverage rides on a third-party LoRA whose quality is unverified —
that's the one open risk, and it's exactly the "afternoon spike nobody has
run" `HANDOFF.md` §7b already called for. IndicF5 is the runner-up and
should be the fallback if the LoRA's Gujarati quality doesn't hold up in
that spike: it has native (not adapter) Gujarati and Hindi, but its
unsupported English, byte-count truncation bug, and unverified on-Mac
real-time performance (RTF 5.56 on MPS from AI4Bharat's own numbers) are
three separate open risks rather than Chatterbox's one.

**Concretely, the spike `HANDOFF.md` flags should now test:** (1) does the
Indic LoRA's Gujarati output pass a native-speaker sniff test, (2) does
segment-and-concatenate with the same reference clip actually sound like one
speaker across a Devanagari→Latin→Gujarati sentence or does prosody visibly
seam at the joins, (3) real-time factor on the actual target Mac hardware,
which no vendor publishes for this exact case. All three are cheap to check
before writing `LocalTTSClient.swift` for real — this doc's job was picking
the seam and the candidate, not proving the candidate works.

Because of the seam in part (a), this choice is not a lock-in: if the spike
fails, swapping `CompanionTTSProvider.local`'s `makeClient` target to IndicF5
(or a future engine) touches one file (`LocalTTSClient.swift`), not
`CompanionManager.swift`.

---

## The Speechify-style browser extension — what it would share

**Correction found while double-checking sources:** this is not a future
ambition — it already exists and is installable, at
`~/Github_project_portfolio/read-aloud/` ("Read Aloud (local)", MV3 Chrome
extension). Its own README status table: system voices and **Kokoro-82M**
are both done end-to-end, with article extraction, a registry-driven model
picker, and seam-aware audio stitching between chunks. It runs entirely
client-side (Transformers.js / ONNX in an offscreen document, chosen
specifically because MV3 service workers can't hold a persistent
`AudioContext` or WebGPU context). Flagging only the overlap with T-040, not
re-designing the extension:

- **Shares the engine choice, if Kokoro is ever revisited for it.** It
  currently uses Kokoro, which this doc's comparison table rules out for
  Clicky because Kokoro has no Hindi/Gujarati and no voice cloning — and
  `read-aloud`'s own model registry (`src/engines/registry.js`) confirms this
  independently: its `languages` field for the Kokoro entry is English-only
  (`en-us`/`en-gb`) today. So there is **no current code-switch overlap** —
  read-aloud doesn't need Hindi/Gujarati/English mixing the way Clicky does,
  since it's reading whatever a web page already is (usually single-language
  per page). If the user later wants it to read Hindi/Gujarati pages, the
  same engine bake-off in this doc applies, but that's a separate spike.
- **The registry pattern is worth borrowing for `LocalTTSClient` internals.**
  `read-aloud`'s `ModelEntry` shape — id, adapter, `bytes`, `license`,
  `languages`, `streaming`, honest `ttfa` (time-to-first-audio) class — is a
  clean precedent for how `LocalTTSClient.swift` should expose engine
  metadata if Clicky ever needs to pick between more than one local engine
  at runtime, rather than baking a single choice into `CompanionTTSProvider`.
  Not required for T-040's scope, but worth keeping in mind if `.local`
  grows more than one backend later.
- **Does not share the protocol seam's Info.plist mechanism** — a browser
  extension has no app bundle to read `CompanionTTSProvider` from; it has its
  own storage (`chrome.storage`) for its picker state already. The _shape_ of
  `speakText`/`isPlaying`/`stopPlayback` doesn't need to transfer either,
  since the extension is JS/WASM-based, not a Swift app talking to
  `CompanionManager` — these are two separate codebases with no shared
  runtime today.
- **Does not share** anything about voice _cloning_ — `read-aloud` wants a
  good default reading voice per language, not the user's own cloned voice,
  so the "keep one cloned voice consistent across a script switch"
  requirement driving this doc's recommendation is specific to Clicky's
  companion persona and doesn't apply to `read-aloud`.

No changes were made to the `read-aloud` repo — this section is a note for
future scoping, per this task's boundaries.
