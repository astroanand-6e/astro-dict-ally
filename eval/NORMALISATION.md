# Normalisation & Orthography Policy — v1

**Status: FIXED.** Every WER/CER number this project publishes is quoted under
this policy and no other. `NORMALISATION_POLICY_VERSION = "1"` in
[`score.py`](score.py) is folded into the content hash of every result file, so
a number computed under a different policy cannot be silently compared with one
computed under this one.

> `Hinglish Dictation MVP.md` §4:
> _"Script/orthography convention (Devanagari vs romanised for Hindi tokens)
> must be fixed and documented here — WER is meaningless across inconsistent
> references."_
>
> This file is that fix. It was the outstanding blocker on the §5 baseline
> table: five contenders cannot be ranked until they are scored in one space.

Each decision below is labelled either **PRINCIPLED** (there is a reason the
other choice is wrong, and changing it would make the number less meaningful)
or **ARBITRARY-BUT-FIXED** (a coin-flip that only has to be consistent; the
cost of changing it is that every prior number is invalidated). Be honest about
which is which — a reader who cannot tell the difference cannot judge the
number.

---

## D1. Script for Hindi/Gujarati tokens: **romanised (Latin)** — PRINCIPLED

References are written in Roman script. Devanagari and Gujarati do not appear
in a reference transcript. A hypothesis that arrives in Devanagari is folded to
Roman before scoring (see D2).

This is not a preference for Roman as an orthography. It is forced by a
measured asymmetry, already documented and implemented in
[`server/asr/script_normalizer.py`](../server/asr/script_normalizer.py):

| direction     | behaviour                                                 |
| ------------- | --------------------------------------------------------- |
| Indic → Indic | clean                                                     |
| Indic → Latin | **lossy** (schwa insertion, vowel length) but recoverable |
| Latin → Indic | **destructive** — `heart attack` → `हेअर्त् अत्तच्क्`     |

Scoring requires one common space. Choosing Devanagari as that space would
require transliterating every English token in every hypothesis into
Devanagari, which destroys them — and English tokens are roughly half of this
corpus and _all_ of the near-monolingual regression slice (§4). A harness whose
normalisation step mangles the English half cannot measure the "does it regress
on English" gate (T1, §8). Roman is the only space where both halves survive.

Two consequences we accept openly:

- Romanisation is many-to-one. `ढंग` and `dhang` both become `dhang`; the
  distinction between "the model emitted native script" and "the model emitted
  Roman" is **deliberately not** a WER-visible difference. It is a real product
  difference, so `score.py` reports it separately as `script_fold_rate` — the
  fraction of hypothesis tokens that had to be folded out of an Indic script.
  Script consistency is a _reported statistic_, never a hidden penalty.
- Because both the shipped normaliser and this harness fold with the same
  table, a lexeme cannot render two ways across the two systems. That was
  benchmark case #1 (`ढंग से` vs `dung thi`), and sharing the table is what
  keeps it fixed.

## D2. Folding Indic hypotheses: **shared normaliser, hard-fail if absent** — PRINCIPLED

The Indic → Roman fold is done by `ScriptNormalizer(mode="roman")` from the
server package, so the harness and the product agree by construction rather
than by coincidence.

That module needs `indic-transliteration`, which is not stdlib. The harness
core is stdlib-only, so the import is optional — but if a _hypothesis actually
contains_ Indic characters and the module is missing, `score.py`
**raises** rather than scoring the text as-is. Scoring unfolded Devanagari
against a Roman reference would report ~100% WER and look like a model failure
instead of a missing dependency. A harness that fails loudly is reproducible; a
harness that degrades quietly is not.

References are validated on load: Indic characters in a **reference** are an
error, not something to fold. The reference is the artifact we hand-froze
(§4/E1) and it is supposed to already comply with D1.

## D3. Casing: **folded to lowercase for WER/CER** — PRINCIPLED, and measured separately

Capitalisation in shipped output is produced by the LLM formatting pass (§6),
not by the acoustic model. Scoring it inside WER conflates two components that
this project deliberately separates and would make the baseline table (§5)
rank contenders on their formatting layer.

Not discarded: `score.py` computes `case_error_rate` over case-folded-equal
token pairs, so the formatting question stays answerable from the same run.

## D4. Punctuation: **stripped for WER/CER** — PRINCIPLED

Same argument as D3, same escape hatch: `punct_error_rate` is reported
separately.

Details, all ARBITRARY-BUT-FIXED:

- Danda `।` and double danda `॥` map to `.` before stripping, matching
  `_PUNCT_MAP` in the shipped normaliser.
- Word-internal apostrophes survive tokenisation: `don't` is one token, not
  two. (Consequence: `dont` vs `don't` is one substitution, which is what we
  want — it is one word either way.)
- Hyphens become spaces, so `re-run` is two tokens. This is the wrong answer
  for genuine compounds and the right one for dictated repairs; the split
  direction is chosen because it never merges two words the speaker said
  separately.

## D5. Numerals: **folded to digits** — PRINCIPLED direction, ARBITRARY-BUT-FIXED table

`three`, `teen`, `३` and `3` all become `3`.

Direction is principled twice over. First, digit-vs-word is a rendering choice
that the formatting pass owns, exactly as in D3/D4. Second — and this is the
code-switching-specific reason — a bilingual speaker's "3" has no single
correct spelling: rendering it `teen` or `three` are both faithful. Scoring
against either one penalises a _correct_ recognition for picking the other
language, which would make the number an artefact of the transcriber's mood.
Folding to the language-neutral digit removes that.

The table (`NUMBER_WORDS` in `score.py`) covers 0–20, tens to 100, and
`hundred/thousand/lakh/crore/sau/hazaar` in English and romanised Hindi. It is
explicitly incomplete: multi-word numbers are _not_ composed
(`twenty three` → `20 3`, not `23`). Fixed rather than clever, because a
compositional parser has failure modes of its own and dictation numbers in this
corpus are short.

Romanised numerals that are homographs of common non-numeral words are
**deliberately excluded**: `do` (Hindi _give_), `char`, `chah` (_want_), `saath`
(_with_). Same call as `haan` in D6 — mis-folding a real word into a digit is
worse than leaving a numeral unfolded, because the damage is silent.

## D6. Filled pauses: **removed from both sides by default** — PRINCIPLED

`um(m), uh(h), uhm, hmm, mm(m), er(r), ah(h), eh` (the full list is `FILLERS`
in `score.py`) are deleted from reference _and_ hypothesis before scoring.

The reference file still contains them verbatim — §4 lists hesitations as a
deliberate coverage axis and the frozen reference must record what was said.
The deletion happens at scoring time only, and the count is reported:
`fillers.reference`, `fillers.hypothesis`, `fillers.deleted_by_model`,
`fillers.inserted_by_model`.

Rationale: a dictation product is _supposed_ to drop "umm". A model that
correctly drops it must not be charged a deletion, and a model that transcribes
it must not be charged an insertion — those are two defensible product
behaviours, not two accuracy levels. `--keep-fillers` scores them as ordinary
tokens for anyone who disagrees; the flag is recorded in the result file, so
the two modes can never be confused for each other.

The filler word list itself is ARBITRARY-BUT-FIXED, and it is a real limitation:
`haan` is a hesitation in some utterances and the word "yes" in others, and
`arre` is a hesitation or "hey"; no text-only rule can tell them apart. Both are
therefore **not** in the list — better to over-count a few hesitations as words
than to silently delete a real answer.

## D7. False starts and self-corrections: **verbatim by default** — PRINCIPLED

The reference marks an abandoned fragment inline:

```
main kal <fs>ja</fs> main aaj ja raha hoon
```

Default scoring strips the tags and keeps the tokens: the acoustic task is to
transcribe what was said, and `<fs>` content _was_ said. `--drop-false-starts`
removes the tagged tokens instead, giving the "clean intent" score that the
formatting pass is responsible for producing. Both are reported from the same
reference, and the flag is recorded in the result file.

Distinct from D6 deliberately: a filled pause carries no content and every
product deletes it; a false start carries content and deleting it is an
editorial act.

## D8. English and tech tokens: **English spelling, never nativised** — PRINCIPLED

`transcribe`, `github`, `API`, `Northeastern` stay in Latin with their English
spelling in the reference. A hypothesis that nativised them (`ट्रांसक्राइब`)
is recovered by the shared loanword table in the server normaliser, _not_ by
phonetic romanisation — phonetics gives `transakraib`, which scores as an error
for a model that in fact heard the word correctly. This is the `LOANWORDS`
table's whole purpose and it is the reason D2 insists on the shared module.

Acronyms are written closed and unpunctuated in references: `api`, not `A.P.I.`
or `A P I` (ARBITRARY-BUT-FIXED). Case-folding (D3) then makes `API` and `api`
equal.

## D9. Spelling variants: **folded to a canonical form** — PRINCIPLED, table ARBITRARY-BUT-FIXED

Romanised Hindi has no standard orthography. `nahi / nahin / nahim`,
`hai / he`, `kya / kyaa`, `mein / me / mai` are the same word typed by
different hands. Left unfolded, WER measures the _transcriber's_ typing habits
as if they were model errors, and the E1 self-agreement gate (§4) would fail for
a reason that has nothing to do with the audio.

`VARIANTS` in `score.py` maps each equivalence class to one canonical member,
applied to reference and hypothesis alike. Which member is canonical is a
coin-flip; that the classes exist is not. The table is small and will grow as
the eval set is transcribed — **growing it changes published numbers**, which is
why the policy version and the table are both hashed into every result file.

## D10. Unicode and whitespace — ARBITRARY-BUT-FIXED

NFC normalisation, zero-width joiner/non-joiner stripped, all whitespace runs
collapsed to a single space, leading/trailing space trimmed. Tokens are split on
whitespace after the above.

## D11. Language tagging: **from the manifest, never guessed** — PRINCIPLED

The code-switch metrics (per-language error rate, switch-point accuracy) need to
know which reference tokens are English and which are Hindi/Gujarati. There is
no reliable way to infer that from romanised text — `to` is an English word and
a Hindi particle, spelled identically.

So tags are **data, not inference**: each eval-set record carries a `tags` list,
one tag per reference token, from `{en, hi, gu, neutral}`. `neutral` covers
digits, proper nouns, and anything genuinely shared, and is excluded from
switch-point detection so that a name between two Hindi words is not counted as
two switches.

`score.py` ships a heuristic tagger (`guess_tags`) for smoke-testing only. It
sets `tags_source: "heuristic"` in the result file and `score.py` refuses
`--publish` on any run that used it. Guessed tags in a published
code-switching number would be the same class of error as an inconsistent
reference: invisible, and fatal to the claim.

---

## What is measured, and why each metric exists

| metric                                    | question it answers                                                                                                                                                             |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `wer`, `cer`                              | overall accuracy — the §5 table's headline                                                                                                                                      |
| `per_language.<tag>.error_rate`           | is it the Hindi half or the English half that is failing? (T1's regression gate reads `en`)                                                                                     |
| `switch_point_accuracy`                   | does it break **at** the switch, specifically?                                                                                                                                  |
| `switch_adjacent_wer` vs `non_switch_wer` | separates "fails at the switch" from "fails generally" — a model can have a bad WER and _fine_ switch handling, or the reverse, and those imply completely different next steps |
| `script_fold_rate`                        | D1's accepted blind spot, surfaced                                                                                                                                              |
| `case_error_rate`, `punct_error_rate`     | D3/D4's discarded signal, surfaced                                                                                                                                              |
| `fillers.*`                               | D6's product-behaviour difference, surfaced                                                                                                                                     |

**Switch-point accuracy** is Matrix-Language-Frame-flavoured rather than a
literal MLF implementation: a switch point is a boundary between two adjacent
non-`neutral` reference tokens with different language tags. It counts as
correctly handled only if both flanking tokens are substitution-free in the
alignment _and_ nothing was inserted between them. Both halves matter — a model
that gets both words right but hallucinates a token at the seam has still
failed at the switch, and that is a failure mode Qwen's tracker specifically
reports (§3, repeat loops).

Insertions are attributed to the language of the nearest preceding non-`neutral`
reference token (utterance-initial insertions go to the first one). Arbitrary,
fixed, and stated because per-language rates are otherwise not reconstructable
from the numbers.

---

## Reproducing a published number

```bash
python3 eval/score.py \
  --eval-set eval/fixtures/example_evalset.jsonl \
  --hyp      path/to/hypotheses.jsonl \
  --model-id qwen3-asr-1.7b-base \
  --results  results/
```

Add `--publish` to assert the run is quotable; it refuses heuristic language
tags (D11). A policy violation exits with a one-line reason, not a traceback —
failing loudly is only useful if the message says what to fix.

The eval set is content-hashed (D-policy version + canonical records) and the
result lands at `results/<evalset-hash>/<model-id>/<hyp-hash>.json`. Results are
never overwritten: an identical re-run rewrites byte-identical content, and any
different run lands under a different hypothesis hash. That is the §2
`results/` discipline — _"WER per (ckpt, eval-set) pair — never overwrite"_ —
made mechanical rather than aspirational.

`python3 -m unittest discover -s eval -v` runs the fixture tests, which assert
exact error counts by hand.

## Still open

- **The compound-word question.** `kar do` vs `kardo`, `nahi hai` vs `nahihai`.
  Currently scored as errors. Needs a separable-compound table alongside
  `VARIANTS`; deferred because the right list can only be read off the frozen
  eval set, which does not exist yet.
- **E1 has not been run.** This policy makes self-agreement _measurable_ — the
  same normaliser applied to both passes of a hand-transcription gives the
  disagreement rate §4 demands. It has not been measured, and until it is, no
  WER number from this harness should be published.
- Gujarati romanisation is inherited from the shared normaliser's Devanagari
  path via Indic→Indic folding. It has had far less testing than Hindi.
