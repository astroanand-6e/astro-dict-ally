# Eval-set corpus triage — 630 real dictation recordings (Phase 0)

Scope: **triage only.** No transcription, no WER, no model runs. Per
`Hinglish Dictation MVP.md` §4 the E1 gate (hand-transcribe every utterance
twice, weeks apart, measure self-disagreement) is the user's own job, and no
reference transcripts exist yet — so every number below describes _hypotheses_
produced by the shipping ASR, never accuracy.

Reproduce with `python3 eval/triage.py .` (stdlib only). It opens the user's
`history.db` via `file:…?mode=ro` and reads WAV headers only; it never writes,
moves, or decodes anything under `~/Library/Application Support/com.anand.astro/`.
No audio and no transcript text leaves the machine (HANDOFF §11).

Source: `~/Library/Application Support/com.anand.astro/recordings/` +
`history.db` table `transcription_history`. Snapshot taken 2026-09-01.

---

## 1. Join and inventory

|                                 |                                                                                                                   |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| WAV files on disk               | **631**                                                                                                           |
| `transcription_history` rows    | **631**                                                                                                           |
| Joined on `file_name`           | **631 (100 %)**                                                                                                   |
| Orphaned audio (WAV, no row)    | **0**                                                                                                             |
| Orphaned rows (row, no WAV)     | **0**                                                                                                             |
| Unreadable WAV headers          | **0**                                                                                                             |
| Total audio                     | **56.3 min** (3375 s)                                                                                             |
| Date span                       | **2026-08-11 → 2026-09-01**, 21 active days                                                                       |
| Rows with `post_processed_text` | **0** — every hypothesis is raw ASR, unedited by an LLM. Good: the corpus measures the ASR, not a cleanup prompt. |

The brief said 630 clips from 2026-08-12; the actual count is **631 from
2026-08-11**. The join is perfect in both directions — there is no missing-audio
problem to solve.

### Duration histogram

| bucket  | clips |
| ------- | ----- |
| 1–2 s   | 111   |
| 2–3 s   | 116   |
| 3–5 s   | 148   |
| 5–10 s  | 179   |
| 10–20 s | 73    |
| 20–30 s | 2     |
| 30–60 s | 2     |
| <1 s    | 0     |

Median clip is ~4 s. This is short-burst dictation (commands, chat replies,
prompts to an agent), not read passages — which is exactly the distribution §4
says existing corpora miss.

---

## 2. Classification heuristic (reproducible, `eval/triage.py`)

Every hypothesis is tokenised with `[A-Za-zऀ-ॿ઀-૿']+` and lowercased.

**Lexicon.** A hand-written list of romanised Hindi/Gujarati _function_ words
(`hai, nahi, kar, mein, kya, kaise, toh, matlab, chahiye, wala, …` plus Gujarati
markers `chhe, kem, cho, saru, etle, thayu, …`). Function words are used rather
than content words because they survive ASR mangling and are rare in English.

**Ambiguity split.** Tokens that are also ordinary English words
(`have, do, par, se, no, na, main, key, bas, kam, hum, lo, le, de, ki, ka, ke, ye`, …)
are demoted to `DESI_AMBIG`: they count as weak corroboration and can never
trigger the code-switch class alone. This split removed 11 false positives
(e.g. "…the features that clickease gives **have** already been implemented").

**Classes, first match wins:**

1. `unusable` — empty, ≤1 token, matches a known silence-hallucination pattern
   (`you`, `Thank you.`, `Thanks for watching!`, bracketed noise), duration < 0.8 s,
   **or** duration ≥ 3 s with ≤3 tokens (a long clip with a near-empty hypothesis).
2. `devanagari` — ≥3 Devanagari characters.
3. `gujarati_script` — ≥3 Gujarati-script characters.
4. `probable_code_switched` — ≥2 strong romanised hits, or exactly 1 strong hit
   in a short (≤12-token) utterance or alongside ≥1 ambiguous hit.
5. `near_monolingual_english` — everything else.

**Known limits of the heuristic.** It is lexical, so it cannot see a switch that
the ASR itself failed to render, it under-counts single-word English-in-Hindi
insertions, and it cannot separate Hindi from Gujarati when the two share a
romanised function word (`hu`, `kari`, `pan`). Treat `probable_code_switched` as
a _recall-oriented candidate flag_, not ground truth — confirming it is part of
the hand-transcription pass.

### Result

| class                                | clips        | audio    |
| ------------------------------------ | ------------ | -------- |
| `near_monolingual_english`           | 520 (82.4 %) | 48.7 min |
| `probable_code_switched` (romanised) | 74 (11.7 %)  | 6.3 min  |
| `devanagari`                         | 2 (0.3 %)    | 0.4 min  |
| `gujarati_script`                    | 0            | —        |
| `unusable`                           | 35 (5.5 %)   | 0.9 min  |

`unusable` breaks down as 31 empty/one-token misfires and 4 long-clip/≤3-token
cases (`U0441 "and etcetera etcetera"` 3.0 s, `U0497 "it instead"` 3.7 s,
`U0700 "in these situations"` 3.1 s, `U0713 "So that technically"` 3.1 s) —
these four look like truncated captures, not dropped Hindi. No clip is under 0.8 s.

---

## 3. The Devanagari question — what the evidence supports

**Question posed (T-017):** only 2 of 631 rows contain Devanagari. Does that mean
the user dictates mostly English, or is the ASR silently romanising / dropping Hindi?

**Answer: it is romanising, and that is now settled. It is not dropping.**
Whether the user's _speech_ is English-heavy is a separate question the text
alone cannot answer.

Evidence, in order of strength:

1. **The ASR demonstrably emits Hindi and Gujarati in Latin script.** 74 clips
   carry romanised Hindi/Gujarati function words in fluent, well-formed strings —
   e.g. `U0737 "Toh kya abhi proper upstream mein hai kya?"`,
   `U0673 "So abhi tak mere ko summarize karke kya kya push kiya…"`,
   `U0642 "Hai kaka shukro cho kem cho majama"`. So "2 Devanagari rows" measures
   the decoder's **output orthography**, not the input language. The `2/631`
   figure must not be read as "the user speaks English 99.7 % of the time."
2. **No evidence of dropped speech.** Median speech rate across the corpus is
   **126 wpm** (10th percentile 74.6 wpm) — normal conversational dictation.
   **Zero** clips longer than 5 s fall below 60 wpm. If Hindi segments were being
   silently discarded, long clips with implausibly short hypotheses would be the
   signature; there are only the 4 truncation cases above, all English.
3. **The 2 Devanagari clips are the anomaly, and they are internally inconsistent.**
   `U0447` (2026-08-18) renders _English_ words in Devanagari —
   `…व्हिच इज चेंजिंग इनटू डिफरेंट अवतार्स…` ("which is changing into different
   avatars"). `U0766` (2026-08-30) is the same pattern in miniature. So on those
   two occasions the decoder flipped to a Devanagari regime and transliterated the
   English _into_ it — the exact mirror of its usual behaviour.
4. **Settings context.** `settings_store.json` currently has
   `selected_model = "astro-codeswitch-http"`, `selected_language = "auto"`,
   `app_language = "en-IN"`, backend `http://127.0.0.1:8766` (wispr-local).
   `selected_language = "auto"` plus a per-utterance LID decision is a plausible
   mechanism for the two flips.

**What I cannot conclude.** `transcription_history` stores **no model, backend,
or language field**, and settings are a single current-state file with no history.
So I cannot attribute the two Devanagari clips to a specific model version or a
settings change, and I cannot tell how much of the 82 % English class is genuinely
English speech versus Hindi rendered so heavily into English words that the
lexicon misses it. `U0219 "aur the hugging face cash"` (probably _"aur the hugging
face cache"_) is a live example of that failure mode. **Only listening to the audio
settles it, and that is precisely the hand-transcription pass this triage feeds.**

**Consequence for §4.** §4 requires the script convention (Devanagari vs romanised
for Hindi tokens) to be fixed and documented before any WER is quoted. The ASR's
own output is _already_ inconsistent on this axis in both directions. Recommend
the reference convention be **romanised Hindi/Gujarati in Latin script**, matching
the decoder's dominant behaviour and 74 of the 76 code-switched clips — otherwise
the two Devanagari clips alone would score as ~100 % WER for an orthography
choice rather than a recognition error.

---

## 4. Ranked shortlist — 150 candidates, 18.3 min

`eval/candidates.csv` holds **all 631 clips**; the 150 shortlisted carry a `rank`
(1 = highest priority) and a `why`. Columns: `utt_id, file_name, day, duration_s,
hypothesis_text, class, tags, rank, why, n_tokens, desi_strong, desi_hits, wpm,
duplicate_of_earlier`. `utt_id` is `U` + the `transcription_history.id`, so the
join back to the DB and to the WAV is stable.

Selection is two-tier and deterministic:

- **Tier A (ranks 1–76)** — every non-duplicate code-switched or Devanagari clip,
  ordered by feature richness. This is the whole code-switch yield of the corpus;
  none was left out.
- **Tier B (ranks 77–150)** — 74 English clips chosen by greedy **set cover** over
  coverage tags × duration bucket × recording day, so each pick buys coverage the
  shortlist does not already have, rather than 74 more of the same.

Exact-duplicate hypotheses and all 35 `unusable` clips are excluded from the
shortlist (they remain in the CSV with their class).

### §4 coverage checklist

| §4 requirement                                                 | tag                | shortlist | corpus |
| -------------------------------------------------------------- | ------------------ | --------- | ------ |
| Intra-sentential switches                                      | `SWITCH`           | **76**    | 76     |
| Devanagari (script-convention probe)                           | `DEVANAGARI`       | 2         | 2      |
| Gujlish                                                        | `GUJARATI`         | 7         | 8      |
| English tech terms in a Hindi frame                            | `TECH_IN_HI_FRAME` | **23**    | 23     |
| Dictation artifacts (hesitation, false start, self-correction) | `ARTIFACT`         | **74**    | 117    |
| Proper nouns                                                   | `PROPNOUN`         | 24        | 65     |
| Numbers                                                        | `NUMBER`           | 16        | 53     |
| Near-monolingual English (regression check)                    | `ENGLISH`          | **74**    | 520    |
| Long multi-clause (≥10 s)                                      | `LONG`             | 42        | 77     |
| Short command/query register (<2 s)                            | `SHORT`            | 14        | 111    |

Tags are heuristic too: `ARTIFACT` fires on an immediately repeated token, a
filler (`um, uh, hmm`), or a self-correction cue (`I mean, sorry, no no, actually,
wait`); `PROPNOUN` on a capitalised non-sentence-initial token; `TECH` on a ~70-word
tech lexicon. They are for _stratifying_ the shortlist, not for reporting.

At 18.3 min / 150 utterances the shortlist is ~1.5× the size §4 asks for (80–120
utterances, 8–12 min), leaving room to discard clips that turn out to be
unintelligible during hand-transcription and still clear the §4 floor.

---

## 5. What this corpus can and cannot support

**Can:**

- Serve as a genuine **dictation-distribution** eval set: real hesitations, false
  starts, agent-prompt and chat register, short bursts. §4's central complaint
  about read-speech corpora does not apply here.
- Support a **code-switch vs English-regression** split (76 vs 520) — both halves
  of the §4 / T1 gate exist in the same recording conditions, same mic, same speaker.
- Support **per-tag error analysis** (tech terms in Hindi frames, proper nouns,
  numbers) once references exist.
- Anchor the **script-convention decision** with concrete counter-examples.

**Cannot:**

- **One speaker.** §10 rates "eval set too small / one speaker" as **high** risk,
  and this corpus does nothing to fix it — all 631 clips are the same voice, mic
  and room. No WER from this set may be quoted as evidence of generality, and
  §4's "≥2 other speakers, even 10 utterances each" is still outstanding and
  cannot be satisfied from existing data.
- **No per-app register labels.** `transcription_history` records only a date
  `title`; the destination app is not stored. §4's "Slack vs code comment vs email
  vs search query" axis has to be reconstructed by hand (or inferred from content)
  during transcription. Duration is a weak proxy at best.
- **No accuracy claim of any kind.** No references exist; nothing here is a WER,
  a CER, or an error rate. The class counts describe ASR _output_, and where the
  ASR was wrong the classes inherit that error.
- **Not a training set.** §4 is explicit: fine-tuning on ~80 utterances from one
  speaker overfits and triggers the §3 repeat-loop failure. 56 min from one voice
  does not change that.
- **No model/backend attribution.** The schema has no model column, so the corpus
  cannot be sliced by ASR version, and results measured on it cannot be attributed
  to a specific backend after the fact. **Recommendation: add `model`, `backend`
  and `language` columns to `transcription_history` now**, so the _next_ 600 clips
  are sliceable. That is a cheap change with a short window to make it.

## 6. Suggested next step (E1, the user's own job)

Hand-transcribe ranks 1–150 in `eval/candidates.csv`, twice, weeks apart, without
looking at `hypothesis_text` (it is included for triage traceability and will bias
a reference if read first — transcribe from audio). Fix the script convention
first, then measure self-disagreement, then freeze and content-hash the reference.
Only after that does any WER number from this corpus mean anything.
