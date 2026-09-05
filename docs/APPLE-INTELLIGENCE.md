# Apple Intelligence for Astro — T-086 evaluation

**Research only. No code touched.** Companion to `docs/CUA-BRAIN.md` (CUA brain pick,
established the ~59,400-token AX-tree-context requirement that disqualified LFM at
16,384) and the TTS docs (`TTS-BAKEOFF.md`, `TTS-HINGLISH.md`, `TTS-TRACK.md`).

**Methodology note, read before trusting any [hard] tag below:** Apple's developer
docs are JS-rendered and this session's fetch tool could not retrieve full page
bodies for most `developer.apple.com` / `security.apple.com` / `machinelearning.apple.com`
URLs — it returned title-only. Every claim below is therefore sourced from a search
engine's indexed snippet *of* an Apple-owned domain, not a directly-rendered page I
read myself. I'm tagging by domain trust, not by "I personally read the HTML":
`[hard]` = the search snippet quotes or closely paraphrases text from an
apple.com/developer.apple.com/security.apple.com/machinelearning.apple.com page, URL
given. `[soft]` = third-party blog/forum, no Apple-domain corroboration. `unverified`
= I could not find an Apple-domain source either way. Before any of this is acted on,
**re-verify the [hard]-tagged API surface by actually opening the docs pages in a
browser** — this pass could not do that itself.

---

## QUESTION 0 — does Apple Intelligence ever leave the device without an opt-out?

**Answer: for the surface Astro would actually use (`SystemLanguageModel`, the
on-device Foundation Model), no — and it is not a policy promise, it's a type-system
one. `SystemLanguageModel` and `PrivateCloudComputeLanguageModel` are two distinct
Swift types in the `FoundationModels` framework; a developer must explicitly
instantiate the PCC type to reach Private Cloud Compute at all — there is no
documented automatic escalation path from the on-device model to PCC.** `[hard]`
`SystemLanguageModel.default` is documented as "an on-device Apple Foundation Model
capable of text generation tasks" with "no data leaving the device and no network
round trip required"
([developer.apple.com/documentation/foundationmodels/systemlanguagemodel](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel)).
`PrivateCloudComputeLanguageModel` is a separate documented type
([developer.apple.com/documentation/foundationmodels/privatecloudcomputelanguagemodel](https://developer.apple.com/documentation/foundationmodels/privatecloudcomputelanguagemodel))
that WWDC26 session 319 describes developers opting into by "changing just 1 line of
code" — i.e., changing *which type you instantiate*, not a runtime decision the
framework makes for you.
([developer.apple.com/videos/play/wwdc2026/319](https://developer.apple.com/videos/play/wwdc2026/319/))

**So the disqualifier the task worried about does not apply to `SystemLanguageModel`
as long as Astro's code never instantiates `PrivateCloudComputeLanguageModel`.** That
is an easy invariant to enforce (one type name, grep-able, could be a lint rule if we
ever adopt this). This is different from, and safer than, e.g. Siri's server-side
routing decisions on iOS, which historically *are* made by the OS at runtime based on
request complexity — the Foundation Models framework instead exposes on-device and PCC
as two separately-named APIs.

Caveat on confidence: I could not directly read the primary docs page bodies (see
methodology note above), so this is `[hard]`-by-domain rather than `[hard]`-by-me-
having-read-the-actual-page. **This is the single highest-value fact in this whole
report to have a human re-verify by opening
`developer.apple.com/documentation/foundationmodels/systemlanguagemodel` and
`.../privatecloudcomputelanguagemodel` directly** before anyone builds against it.

Separately, and independent of PCC: **the on-device model's context window
disqualifies it for the CUA-brain use case regardless of the privacy question** — see
§1 below. So even if Question 0 had gone the other way, surface #1 was dead on context
size alone.

Apple's own consumer framing, for what it's worth: "the cornerstone of Apple
Intelligence is on-device processing" and PCC is described as invoked only for
"advanced features that need to reason over complex data with larger foundation
models" `[hard]`
([security.apple.com/blog/private-cloud-compute](https://security.apple.com/blog/private-cloud-compute/)),
with data "not retained, including via logging or for debugging, after the response is
returned" `[hard]` (same URL) and third-party auditability promised: Apple publishes
PCC software "so security researchers can inspect Private Cloud Compute software,
verify its functionality, and help identify issues" `[hard]` (same URL). As of AFM 3
(WWDC26, 2026), Apple also extended PCC's *server* tier onto Google Cloud/NVIDIA
hardware for the heaviest cloud model (AFM 3 Cloud Pro) while claiming the same
guarantees `[hard]`
([security.apple.com/blog/expanding-pcc](https://security.apple.com/blog/expanding-pcc/)) —
irrelevant to Astro either way, since that tier requires the same explicit
`PrivateCloudComputeLanguageModel` opt-in Astro would never take.

---

## 1. FoundationModels framework — CUA brain or dictation post-processor?

| Property | Value | Tag |
|---|---|---|
| On-device model size | ~3B params (2025, iOS/macOS 26); AFM 3 "Core Advanced" on-device successor described as 20B sparse MoE, activating 1–4B params/request (2026, third-gen) | `[hard]` — [machinelearning.apple.com/research/introducing-third-generation-of-apple-foundation-models](https://machinelearning.apple.com/research/introducing-third-generation-of-apple-foundation-models), [developer.apple.com/documentation/foundationmodels](https://developer.apple.com/documentation/foundationmodels) |
| **Context window** | **4,096 tokens** on `SystemLanguageModel` (macOS/iOS 26.x). One search-indexed forum/blog claims 8,192 on newer devices under a future "iOS 27" — **unverified**, treat 4,096 as the number to plan against today. `PrivateCloudComputeLanguageModel` (a different, non-on-device type) is reported at 32,768 — still short of the requirement, and off the table anyway per Q0. | `[hard]` for 4,096 — [developer.apple.com/documentation/foundationmodels/systemlanguagemodel/contextsize](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel/contextsize), [TN3193](https://developer.apple.com/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window); 8,192/32,768 figures `unverified` (third-party synthesis only) |
| **Disqualifier check** | `docs/CUA-BRAIN.md` measured an AX-tree-based CUA turn at **~59,400 tokens** (skill file + screenshot + Finder AX tree), which is what disqualified LFM's 16,384-token window. 4,096 is **~14.5x too small** even against LFM's already-disqualifying number, and would need context-window management tricks (windowing, summarization) just to hold a single tool-call schema plus a short system prompt. | derived from this doc + `docs/CUA-BRAIN.md` |
| Tool/function calling | Yes — `Tool` protocol, model emits typed tool calls, framework executes them and re-inserts results into the transcript. | `[hard]` — [developer.apple.com/documentation/foundationmodels/expanding-generation-with-tool-calling](https://developer.apple.com/documentation/foundationmodels/expanding-generation-with-tool-calling) |
| Guided generation / structured output | Yes — `@Generable` macro on Swift structs/enums generates a compile-time schema; constrained decoding enforces it (`Guides` add per-field constraints/ranges/NL hints). | `[hard]` — [developer.apple.com/documentation/foundationmodels/adding-intelligent-app-features-with-generative-models](https://developer.apple.com/documentation/foundationmodels/adding-intelligent-app-features-with-generative-models) |
| Vision input | Yes on the on-device model as of AFM 3 (2026) — described as "natively multimodal," cited for "expressive voices and higher-accuracy dictation" and image understanding. The original 2025 on-device model (iOS/macOS 26.0) was **text-only**; a separate `Vision` framework / VLM path existed for image tasks. | `[hard]` (2026 gen) — machinelearning.apple.com link above |
| Languages (does it do Hindi/Gujarati/Hinglish?) | 2025 launch: 16 languages, **no Hindi, no Gujarati** (English, French, German, Italian, Portuguese-BR, Spanish, Chinese-Simplified, Japanese, Korean + Danish, Dutch, Norwegian, Portuguese-PT, Swedish, Turkish, Chinese-Traditional, Vietnamese). Third-gen (AFM 3, WWDC26/2026) added a locale group reported as "Arabic, Finnish, Indonesian, Hebrew, **Hindi**, Malay, Polish, Russian, Thai, Ukrainian" — **Hindi lands in 2026, Gujarati never appears in any generation.** No source anywhere claims joint Hindi+English code-switching within one request; the framework's language handling is per-locale like everything else Apple ships (see §2, §3). | `[hard]` for the 16-language 2025 list — [apple.com/newsroom/2025/09](https://www.apple.com/newsroom/2025/09/apples-foundation-models-framework-unlocks-new-intelligent-app-experiences/); `[hard]`-by-domain for the 2026 Hindi addition — machinelearning.apple.com link above; Gujarati absence and no-code-switching: `unverified` (absence is hard to prove definitively from search, but no source claims otherwise, consistent with the AVSpeechSynthesizer finding in §2 and the project's own prior finding in `ASTRO-VOICE-TRACKS.md`) |
| Latency | Not independently measured here; Apple markets on-device as sub-second for short generations on Neural Engine. No token/sec numbers found in Apple-domain sources. | `unverified` |
| Memory footprint alongside ASR | Not documented by Apple in a form giving resident MB for the on-device model. Given the RAM-tier gating below, budget it as "another resident model" the same way `docs/CUA-BRAIN.md` §4 budgeted Gemma 4 12B alongside Astro's 5.18 GB ASR weight — but Apple does not publish the number to plan against precisely. | `unverified` |
| Minimum OS version | iOS/iPadOS/macOS/visionOS 26+, Apple Silicon only (A17 Pro+ on iPhone, M1+ on Mac). Advanced (AFM 3, 20B) tier requires M4-class or M3+ with 12GB+ unified memory, or M5 Vision Pro. | `[hard]`-by-domain (developer.apple.com Foundation Models framework adapter page) |
| Entitlements | No entitlement needed to call the base on-device model. A separate **Foundation Models Framework Adapter Entitlement** (Apple Developer Program account holder must request it) is only needed if you ship a custom LoRA-style adapter — not needed for base usage. | `[hard]`-by-domain — [developer.apple.com/apple-intelligence/foundation-models-adapter](https://developer.apple.com/apple-intelligence/foundation-models-adapter/) |
| Runtime availability signal | `SystemLanguageModel.Availability` exposes three distinct `unavailableReason`s apps must branch on separately: `deviceNotEligible` (permanent — hide the feature), `appleIntelligenceNotEnabled` (user setting — one-time prompt is fair), `modelNotReady` (usually still downloading — retry, don't error). | `[hard]` — [developer.apple.com/documentation/foundationmodels/systemlanguagemodel/availability-swift.enum/unavailablereason/devicenoteligible](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel/availability-swift.enum/unavailablereason/devicenoteligible) |

**Verdict: reject for CUA brain** (context window ~14.5x too small for our AX-tree
workload — this alone ends the discussion, independent of the language gap).
**Reject for dictation post-processor on Hindi/Gujarati/Hinglish input** (no Gujarati
in any generation; Hindi arrived only in the 2026 third-gen model and no source
claims mixed-script handling). **Evaluate further, narrowly, for English-only
short-form post-processing** (e.g. cleaning up a short English dictation snippet,
applying `@Generable` structured output to turn free text into a settings command) —
4,096 tokens is plenty for a single short utterance, tool-calling and guided
generation are both genuinely good fits for that narrow job, and Question 0 clears it
for privacy. But that's a small slice of Astro's actual dictation traffic (Hindi,
Gujarati, Hinglish, long-form), so treat it as a possible "polish an English sentence"
utility, never a primary pipeline stage.

---

## 2. Speech synthesis — AVSpeechSynthesizer / newer Apple TTS

| Property | Value | Tag |
|---|---|---|
| Gujarati voice | **Still absent.** No source (Apple-domain or third-party) lists a `gu-IN` `AVSpeechSynthesisVoice` in any year searched, including 2026 GitHub gists enumerating `AVSpeechSynthesisVoice.speechVoices()` output. This matches the prior finding in `ASTRO-VOICE-TRACKS.md` and I could not find anything that contradicts it. | `[soft]` (absence-of-evidence across multiple community-maintained voice-list gists; no Apple-domain page enumerates the full voice list either way) |
| Hindi + English joint `supportedLanguages` | No source found claiming any built-in `AVSpeechSynthesisVoice` declares a mixed Hindi+English `supportedLanguages` set. Consistent with the prior finding: mixed-script input gets Hindi phonology applied to English words, or garbles. **Still true, as far as this pass can verify.** | `unverified` (no new contradicting evidence found; not independently re-tested on-device this pass since that would require running the app, out of scope) |
| Per-word timing callback | **Confirmed available and exactly as strong as previously believed.** `AVSpeechSynthesizerDelegate.speechSynthesizer(_:willSpeakRangeOfSpeechString:utterance:)` fires "just before each unit of text (mostly a word)" with the `NSRange` of that unit — usable as a first-class word-timing output for T-085's span segmenter without a forced aligner. | `[hard]` — [developer.apple.com/documentation/avfaudio/avspeechsynthesizerdelegate/speechsynthesizer(_:willspeakrangeofspeechstring:utterance:)](https://developer.apple.com/documentation/avfaudio/avspeechsynthesizerdelegate/speechsynthesizer(_:willspeakrangeofspeechstring:utterance:)) |
| Newer Apple TTS API | No evidence of a Foundation-Models-adjacent TTS API replacing `AVSpeechSynthesizer` as of this search pass (AFM 3's "expressive voices" claim in §1 is about Siri/dictation quality, not a new public synthesis API). `AVSpeechSynthesizer` remains the only public on-device TTS surface found. | `unverified` for "no newer API exists" (can't prove a negative), but nothing found in this pass |
| On-device guarantee | `AVSpeechSynthesizer` is a local AVFAudio API; no PCC-style cloud routing has ever been documented for it. | `[hard]`-by-domain (long-standing framework, consistently documented as on-device across all Apple materials found) |

**Verdict: adopt, narrowly, as a fallback sink behind the span segmenter — exactly as
already planned in `ASTRO-VOICE-TRACKS.md` §1.2.** It is free, on-device, ships with
the OS, has the best-in-class word-timing API on the platform (better than anything
Kokoro or Indic Parler-TTS expose natively), and is "worth wiring even though it
cannot do Gujarati" per the existing plan — this pass found nothing to change that
conclusion, only confirms it. Do not route Gujarati or mixed Hindi/English text
through it; keep it as the English-only leg (or Hindi-only leg via `hi-IN`) behind the
same segmenter that already routes Hindi/Gujarati to Indic Parler-TTS and English to
Kokoro.

---

## 3. Speech recognition — SFSpeechRecognizer vs SpeechAnalyzer/SpeechTranscriber

| Property | Value | Tag |
|---|---|---|
| What it is | `SpeechAnalyzer` + `SpeechTranscriber` (introduced WWDC25, 2025) is a new on-device transcription stack built on a purpose-built Apple model, replacing the older `SFSpeechRecognizer`. | `[hard]`-by-domain — [developer.apple.com/videos/play/wwdc2025/277](https://developer.apple.com/videos/play/wwdc2025/277/) |
| On-device flag | Runs on-device; third-party comparisons report it beating a local Whisper Large-V3-Turbo baseline by ~2.2x speed with "no noticeable difference in transcription quality" in at least one benchmark. | `[soft]` (comparison is a third-party benchmark, not an Apple claim) |
| Hindi support | "Apple's speech-to-text framework now supports only Hindi of Indian regional languages" per one 2026 developer write-up — i.e. Hindi yes, **Gujarati no**, consistent with §2. | `[soft]` |
| Code-switching | **Not natively supported.** A `SpeechTranscriber` instance transcribes one locale at a time, same limitation as the old `SFSpeechRecognizer` — mixed Hindi/English utterances require the app to manually switch locales between utterances, which is not the same as in-utterance code-switching. Use `SpeechTranscriber.supportedLocale(equivalentTo:)` to resolve arbitrary locale requests to the supported list, per Apple's own guidance. | `[hard]`-by-domain (documented API behavior) for the locale-resolution API; `[soft]` for the "no code-switching" characterization (third-party synthesis, but consistent with the pattern seen across every Apple speech/language surface in this report) |
| Does it beat our stack? | **No basis to claim it does for Astro's actual workload.** Every comparison found benchmarks English (vs Whisper); none tests Hindi/Gujarati/Hinglish code-switching, which is Astro's differentiator per `ASTRO-VOICE-TRACKS.md` §0 ("the only system that natively code-switches in one forward pass is Sarvam Bulbul v3, proprietary and cloud" — that finding was about TTS, but the same one-locale-per-call limitation applies to Apple's ASR here). Astro's own code-switch ASR is explicitly called out elsewhere in this repo as "the differentiated part, and it is already yours." | derived from this doc + `ASTRO-VOICE-TRACKS.md` §3.3 |

**Verdict: reject as a replacement for Astro's ASR.** It may be a fine *fallback* for
English-only dictation in a pinch (free, fast, on-device, no model download), but it
cannot touch Astro's actual differentiator (Hindi/Gujarati/Hinglish code-switching in
one pass), and swapping it in would throw away exactly the capability the product is
built around. Not worth the integration cost for a capability we already have.

---

## 4. Writing Tools / system-level text APIs

| Property | Value | Tag |
|---|---|---|
| What it is | System-level text tools (Proofread: grammar/spelling/punctuation/word-choice fixes as an acceptable/rejectable diff; Rewrite: Friendly/Professional/Concise presets + custom-prompt rewrite) that work automatically in any standard `UITextView`/`WKWebView`, with a `UIWritingToolsCoordinator` API only needed for custom text-rendering engines. | `[soft]` (consistent across multiple third-party dev write-ups; no direct Apple-domain page body read this pass) |
| Invocation model | **User-invoked, not a headless/batch API.** Writing Tools is a system UI surface (Edit menu / selection popover) the user triggers on selected text — there is no documented API to programmatically call "clean this dictation transcript" from a background service without the user selecting text and choosing an action. This is the key finding for Astro: it does not fit a pipeline stage. | `unverified` as an absolute (no direct negative-proof source), but no source found describing a headless/programmatic invocation path, and the API shape described (`UIWritingToolsCoordinator` hooking into a *text view's* editing session) is consistent with "in-place UI feature," not "callable service" |
| Platform | Described in iOS/iPadOS terms (`UITextView`, `UIWritingToolsCoordinator`) in every source found; no macOS/AppKit-specific API name turned up in this pass — `unverified` whether an AppKit equivalent (e.g. `NSTextView`) exists with the same coordinator shape for the Mac app Astro actually ships as. | `unverified` |
| Summarization | Explicitly **not available** as a direct API; Apple's own guidance (per one source) is to file an enhancement request. | `[soft]` |

**Verdict: reject for Astro's pipeline use case.** Writing Tools is built for "user
selects text, invokes a system menu action" inside a text view Astro doesn't own in
the relevant sense (Astro pastes finished dictation into *other* apps' text fields,
it isn't editing inside a Writing-Tools-aware view of its own in the dictation-cleanup
moment). There's no evidence of a background/batch entry point that would let a
dictation post-processing service call "proofread this" without a user click. If
Astro ever grows an in-app text editor (e.g. a transcript-review pane) that's a
`NSTextView`, hooking it up could be a nice-to-have polish item, but it doesn't
replace or feed the ASR→cleanup pipeline itself.

---

## Verdict table

| Surface | On-device guaranteed? | Usable for us? | Blocker |
|---|---|---|---|
| FoundationModels — CUA brain | Yes (`SystemLanguageModel`, if `PrivateCloudComputeLanguageModel` is never instantiated) `[hard, needs human re-verify]` | **No** | Context window 4,096 tokens vs. ~59,400 needed — ~14.5x short, worse than the LFM disqualifier |
| FoundationModels — dictation post-processor (Hindi/Gujarati/Hinglish) | Yes, same caveat | **No** | No Gujarati ever; Hindi only since 2026 third-gen; no evidence of code-switching support |
| FoundationModels — English-only short-text polish | Yes, same caveat | **Evaluate further** (narrow) | Small win, not a pipeline stage; low priority |
| AVSpeechSynthesizer (TTS fallback + word timings) | Yes, always has been | **Yes** | No Gujarati voice; no Hindi+English joint voice — English/Hindi-only leg, as already planned |
| SpeechAnalyzer/SpeechTranscriber (ASR) | Yes | **No** (as a replacement) | One locale per session, no code-switching — would throw away our differentiator |
| Writing Tools | Yes (system UI feature) | **No** | User-invoked UI action, not a callable/batch API; no confirmed macOS/AppKit surface |

## Adopt / evaluate further / reject, per surface

1. **FoundationModels as CUA brain — reject.** Context window alone ends it (4,096 vs.
   ~59,400 tokens needed); Question 0's privacy answer turned out to not even matter
   here because this fails on a harder, unconditional constraint first.
2. **FoundationModels as dictation post-processor for Hindi/Gujarati/Hinglish —
   reject.** No Gujarati, Hindi only as of 2026, no code-switching evidence anywhere.
3. **FoundationModels for narrow English-only text polish — evaluate further,** low
   priority, only if a concrete need shows up (e.g. turning a spoken command into a
   structured settings action via `@Generable` — genuinely a good fit for guided
   generation on short English input).
4. **AVSpeechSynthesizer — adopt**, exactly as already planned in
   `ASTRO-VOICE-TRACKS.md`: fallback sink behind the span segmenter, word-timing
   source, English/Hindi-only leg, never for Gujarati or mixed script.
5. **SpeechAnalyzer/SpeechTranscriber — reject** as an ASR replacement; not worth
   evaluating further given it can't do the one thing that differentiates Astro's
   own ASR.
6. **Writing Tools — reject** for the current pipeline shape; revisit only if Astro
   grows its own in-app `NSTextView`-based transcript editor.

## The honest cost of depending on Apple, if any surface above is adopted

Only §2 (AVSpeechSynthesizer) is being adopted, so this mostly matters for that:

- **OS-version floor:** the newer surfaces evaluated here (FoundationModels,
  SpeechAnalyzer) require macOS 26+ and Apple Silicon — not relevant since neither is
  being adopted. `AVSpeechSynthesizer` itself is old and has no meaningful floor
  concern.
- **Entitlements:** none needed for `AVSpeechSynthesizer`. FoundationModels needs no
  entitlement for base use either (only for shipping a custom adapter, which isn't in
  scope for the narrow use considered above).
- **No control over model updates:** N/A for `AVSpeechSynthesizer` (it's not a model
  we depend on evolving); would be a real cost if we ever depended on
  `SystemLanguageModel`'s language list improving — Apple added Hindi on its own
  schedule (2026, not on Astro's schedule) and could as easily never add Gujarati.
  Don't build a roadmap around Apple closing that gap.
- **Behavior when Apple Intelligence is disabled:** `AVSpeechSynthesizer` is unaffected
  — it's not gated behind the Apple Intelligence toggle at all, it's a base AVFAudio
  API that predates Apple Intelligence entirely. This is actually a point in its favor
  as the one surface adopted here: zero dependency on the user having Apple
  Intelligence turned on.

## Sources

- [developer.apple.com/documentation/foundationmodels/systemlanguagemodel](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel)
- [developer.apple.com/documentation/foundationmodels/privatecloudcomputelanguagemodel](https://developer.apple.com/documentation/foundationmodels/privatecloudcomputelanguagemodel)
- [developer.apple.com/videos/play/wwdc2026/319](https://developer.apple.com/videos/play/wwdc2026/319/)
- [security.apple.com/blog/private-cloud-compute](https://security.apple.com/blog/private-cloud-compute/)
- [security.apple.com/blog/expanding-pcc](https://security.apple.com/blog/expanding-pcc/)
- [machinelearning.apple.com/research/introducing-third-generation-of-apple-foundation-models](https://machinelearning.apple.com/research/introducing-third-generation-of-apple-foundation-models)
- [developer.apple.com/documentation/foundationmodels/systemlanguagemodel/contextsize](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel/contextsize)
- [developer.apple.com/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window](https://developer.apple.com/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window)
- [developer.apple.com/documentation/foundationmodels/expanding-generation-with-tool-calling](https://developer.apple.com/documentation/foundationmodels/expanding-generation-with-tool-calling)
- [developer.apple.com/documentation/foundationmodels/adding-intelligent-app-features-with-generative-models](https://developer.apple.com/documentation/foundationmodels/adding-intelligent-app-features-with-generative-models)
- [apple.com/newsroom/2025/09/apples-foundation-models-framework-unlocks-new-intelligent-app-experiences](https://www.apple.com/newsroom/2025/09/apples-foundation-models-framework-unlocks-new-intelligent-app-experiences/)
- [developer.apple.com/apple-intelligence/foundation-models-adapter](https://developer.apple.com/apple-intelligence/foundation-models-adapter/)
- [developer.apple.com/documentation/foundationmodels/systemlanguagemodel/availability-swift.enum/unavailablereason/devicenoteligible](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel/availability-swift.enum/unavailablereason/devicenoteligible)
- [developer.apple.com/documentation/avfaudio/avspeechsynthesizerdelegate/speechsynthesizer(_:willspeakrangeofspeechstring:utterance:)](https://developer.apple.com/documentation/avfaudio/avspeechsynthesizerdelegate/speechsynthesizer(_:willspeakrangeofspeechstring:utterance:))
- [developer.apple.com/videos/play/wwdc2025/277](https://developer.apple.com/videos/play/wwdc2025/277/)
- Prior internal finding: `/Users/anand/.aside/u/0/sessions/2026-09-03_Od1L828k8wdSdGz8/artifacts/ASTRO-VOICE-TRACKS.md`
- `docs/CUA-BRAIN.md` (59,400-token AX-tree measurement, LFM 16,384 disqualifier precedent)
