# RECORDING.md — the READ-ALOUD elicitation set (T-028)

**What this gets you:** a scoreable gold set with **zero hand-transcription**.
Every reference sentence in `elicitation-script.md` was written before any
audio exists, so recording it is the entire job — there is no E1
self-agreement gate to pass (that gate is for the *dictation* set,
`elicitation-dictation.md`, T-024, which is a different, harder, still-blocked
problem). This path does not wait on anything.

## The one command

```bash
python3 eval/readaloud/record.py --script "/Users/anand/Desktop/Organized Vault/elicitation-script.md"
```

That's it. It shows each line, waits for you, records, saves, and moves on —
71 utterances, in the order the script lists them (English-only regression set
last, `hi-gu-en` first while your voice is freshest, matching the file's own
stated ordering rationale). Run it again any time — it skips whatever is
already recorded, so the session can be split across sittings.

## What happens for each line

```
[cs_hi_en_010]  lang_set=hi-en  script_target=deva+latn / latn
  native > ढक्कन ठीक से बंद नहीं था, इसलिए leak हुआ।
  read   > dhakkan theek se band nahi tha, isliye leak hua.
  probes : ढ vs ड, ठ vs त — retroflex-aspirate
  press ENTER when ready to read the line ...
  🎙  recording — ENTER to stop, Ctrl-C to discard ...
  ✓ saved (2.14s, take 1)
```

1. Read the `native` line (the actual Devanagari/Gujarati text) and the `read`
   line (its Roman transliteration) — they're the same sentence, just so you
   can double check the wording before it counts.
2. Press ENTER when you're ready to speak. Recording starts *then*, not the
   instant the prompt appears — you get a beat to actually read the line
   first, so the take doesn't clip your first syllable.
3. Say it, press ENTER to stop. Ctrl-C at that second prompt discards the take
   without saving anything (use this the moment you know you fumbled it —
   don't let a bad take sit in the manifest waiting to be redone).

## How long this takes

71 utterances, ~562 words of reference text total (~8 words/utterance). Pure
speech is roughly 5 minutes; with reading each line once, the two ENTER
presses, and normal hesitation before speaking, budget **20–30 minutes** for
one clean pass. Add time if you retake several rows.

## A good take vs. a retake

This is a **read-aloud** set — its entire value over the dictation set is that
the reference is *exact*, held constant while script/phonetics is what's under
test. That inverts the dictation set's rules:

| | this set (read-aloud) | dictation set |
|---|---|---|
| pace | **normal dictation pace** — do not slow down for the Devanagari/Gujarati words; slow, careful speech is the failure mode that makes this unrepresentative of real use | naturally spoken |
| English words | pronounced the way you actually say them mid-sentence (Indian-English realisation) — `delivery` ≠ US accent | as spoken |
| fumbles, self-corrections | **not wanted here.** If you say the wrong word, mispronounce, or add a filler that isn't in the line — **retake that row**, don't leave it in | wanted — that's the entire point of the other set |
| wording | must match the printed line. Paraphrasing defeats this set's purpose (fixed wording is what makes it script-policy-only) | paraphrase freely — the cue is disposable |

If in doubt: would this take let you argue "the model got the wording wrong"
and mean it? If yes, it's a good take. If the ambiguity is actually *your*
delivery (mumbled word, restart, wrong stress), retake it.

## Redoing ONE utterance without redoing the session

This is the case that matters most in practice — you fluff row 40 of 71 and
do not want to re-record the other 70.

```bash
python3 eval/readaloud/record.py \
    --script "/Users/anand/Desktop/Organized Vault/elicitation-script.md" \
    --redo cs_hi_en_040
```

This re-records exactly that id, overwrites its WAV and manifest row, and
bumps its `take` counter. Every other row is untouched. (The plain command
above already has this property for anything *not yet recorded* — it only
ever records what's missing — `--redo` is for overwriting something that
already has a take you didn't like.)

Other useful flags:

```bash
# progress check, no microphone touched
python3 eval/readaloud/record.py --script "..." --status

# record only one lang_set this sitting (session doesn't have to be all 71 at once)
python3 eval/readaloud/record.py --script "..." --lang-set hi-gu-en
```

## After recording: build the scoreable eval-set

```bash
python3 eval/readaloud/to_evalset.py --out eval/readaloud/readaloud.jsonl
```

This reads `eval/readaloud/manifest.jsonl` (written by `record.py`) and
produces `{"utt_id", "reference", "tags"}` JSONL — exactly what
`eval/score.py --eval-set` consumes. Language tags are derived automatically
from the script the reference was originally authored in (Devanagari → `hi`,
Gujarati → `gu`, Latin → `en`) — see `eval/readaloud/tags.py` for why that is
data, not a guess, and how it differs from `score.py --guess-tags` (which
*is* a guess, and which `--publish` refuses).

Then score exactly like any other eval-set — **no second normaliser, no new
scoring path**:

```bash
python3 eval/score.py \
    --eval-set eval/readaloud/readaloud.jsonl \
    --hyp <a model's hypotheses.jsonl> \
    --model-id <model-id> \
    --results eval/results/
```

## Why `record_corpus.py` (wispr-local's existing harness) isn't used directly

`~/Github_project_portfolio/wispr-local/benchmark/corpus/record_corpus.py`
already has a working `--prompts <file>` flag, and `elicitation-dictation.md`
documents invoking it that way. It was checked first. It does not work for
this file, and not by a small margin:

- Its parser extracts markdown **list items** (`^[-*] ...`) as paraphrase
  cues. `elicitation-script.md` is a markdown **table**
  (`| id | native | roman | probes |`) — zero list-item lines. Pointed at this
  file, `record_corpus.py --prompts elicitation-script.md` finds **0 prompts**
  and silently falls back to `--freeform` (20 blank dictation turns),
  discarding every reference sentence without printing an error. (Confusingly,
  `elicitation-dictation.md`'s own header line tells you to feed
  `record_corpus.py --prompts corpus/elicitation-script.md` — the wrong
  filename for that file's own bullet-list content. Worth fixing in the vault;
  not fixed here per the read-only boundary on that directory.)
- Its whole design assumes the reference is *not yet known* — it records
  audio, then requires a separate `--transcribe` pass where a human types
  `text_native` / `text_romanized` by hand and (for the dictation set) a
  second pass ≥6h later for Gate E1. The read-aloud set's entire point is that
  `native`/`roman` already exist, authored before the audio; running them
  through `--transcribe` would throw away that guarantee and reintroduce
  exactly the hand-transcription step this card exists to avoid.
- It writes into `wispr-local/benchmark/corpus/`, not this repo's `eval/`.

What's reused rather than reinvented: the audio capture shape (16 kHz mono
WAV via `sounddevice`, content-hashed, manifest-append-per-row so a session
can be interrupted without losing prior takes) is the same proven shape
`record_corpus.py` uses — see `eval/readaloud/record.py`'s docstring. Only the
prompt-parsing and reference-handling — the two things that are actually
different about a read-aloud set — are new.

## Sanity check on the prompt set itself (report only — nothing below was fixed)

Ran the parser against the real 71-row file:

- **Count matches the file's own table**: `hi-en` 22, `gu-en` 15, `hi-gu-en`
  12, `hi` 6, `gu` 6, `en` 10 = **71 utterances**, no duplicate ids.
- **`native`/`roman` word-count alignment is clean for all 71 rows** — every
  row's Roman transliteration has the same token count as its native-script
  original, so automatic language tagging (`tags.py`) succeeds for the whole
  set with zero rows needing manual tag review.
- **`script_target=` is only present on the three code-switch sections**
  (`hi-en`, `gu-en`, `hi-gu-en`); the three single-language control sections
  (`hi`, `gu`, `en`) omit it entirely. Not a parsing bug — it's absent in the
  source file. Worth deciding whether that's intentional (arguably it is:
  `hi`/`gu` are "native script, roman transliteration" by construction, and
  `en` is Latin-only by construction, so a `script_target=` would be
  redundant) or worth adding for uniformity.
- **`elicitation-dictation.md`'s header line names the wrong file** (see
  above) — cosmetic, but would send someone in a circle if they tried to
  follow it literally.
- **Nothing ambiguous to read aloud, and nothing that fails to elicit a
  switch**, on inspection of all 71 rows: every code-switch row keeps its
  probed phenomenon (retroflex-aspirate pairs, nuqta, gemination, ergative
  `-e`, etc.) in a single sentence, and the `hi`/`gu`/`en` control rows are
  deliberately monolingual (that's their job — they're the script-policy and
  regression controls, not code-switch rows). One soft note: `cs_hi_en_017`'s
  `WhatsApp` and `cs_hi_en_018`'s `GST` are brand names / initialisms rather
  than ordinary English loanwords; `tags.py` tags them `en` by script (Latin
  in a Devanagari sentence), which is defensible but worth knowing if a future
  reader expects "English content word" rather than "Latin-script token" —
  they're the same thing here, but won't always be.

## Files

| file | what it is |
|---|---|
| `readaloud/elicitation_script.py` | the one parser for `elicitation-script.md`'s table format |
| `readaloud/record.py` | the recording harness — run this |
| `readaloud/tags.py` | derives D11 language tags from the native-script column |
| `readaloud/to_evalset.py` | `manifest.jsonl` → scoreable `{utt_id, reference, tags}` JSONL |
| `readaloud/test_readaloud.py` | stdlib tests: parsing, tag derivation, and a real `score.py` round trip |
| `readaloud/fixtures/example_script.md` | tiny synthetic fixture (not the real corpus) for the tests above |
| `readaloud/manifest.jsonl` | generated by `record.py` — one row per recorded utterance. Metadata only (no audio), committed |
| `readaloud/audio/*.wav` | generated by `record.py` — gitignored, does not sync via git (same policy as `record_corpus.py`'s corpus audio) |
