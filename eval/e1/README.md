# E1 — the human reference transcripts

**This directory exists to get 27 hand-written transcripts out of your head and
into a file, in one sitting, without you having to make a single methodological
decision while you are doing it.**

Right now this project has five ASR models benchmarked against each other and
**zero reference transcripts**. Everything measured so far — script consistency,
lexeme stability, policy purity, pairwise divergence — is a coherence measure.
A model can be perfectly self-consistent and consistently wrong. Until a human
writes down what was actually said, **every accuracy claim about every model is
unfalsifiable**, and that is the single thing blocking the project. That human
is you, and this is the hour.

| file                | what it is                                                                                                                                    |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `worksheet.md`      | **the thing you open.** 27 clips, hardest first, one blank `REFERENCE:` line each, with the normalisation rules at the top. Generated.        |
| `hypotheses.md`     | what the five models said. **Read it after, not before** — see §3. Generated.                                                                 |
| `make_worksheet.py` | regenerates both from committed JSON. Run it if the shortlist changes; never hand-edit the scaffolding.                                       |
| `to_evalset.py`     | turns your filled worksheet into scoreable JSONL, and refuses it if it breaks the rules.                                                      |
| `test_e1.py`        | 25 stdlib tests, including the round trip. `python3 eval/e1/test_e1.py`                                                                       |
| `fixtures/`         | a filled worksheet built from `eval/fixtures/example_evalset.jsonl`, for the round-trip test. **Not real transcripts, not spoken by anyone.** |

---

## 1. Do this now (pass 1)

```bash
cp eval/e1/worksheet.md eval/e1/worksheet.pass1.md      # never type into the generated file
$EDITOR eval/e1/worksheet.pass1.md
```

Read the cheat-sheet at the top of the worksheet **before** the first clip. Then
for each of the 27: run its `afplay` line, type what you hear on the
`REFERENCE:` line, move on. Don't go back and polish. Don't look at
`hypotheses.md`.

When it's filled:

```bash
python3 eval/e1/to_evalset.py \
    --worksheet eval/e1/worksheet.pass1.md \
    --out eval/e1/e1_pass1.jsonl
```

That's the command. It writes `{utt_id, reference, tags}` JSONL — exactly what
`eval/score.py --eval-set` consumes — and it **refuses** rather than guessing:
Devanagari or Gujarati script in a reference (D1), an empty or missing
reference, an utt_id that isn't in the shortlist, a duplicate, a `TAGS:` line
whose length doesn't match the token count (D11), an unbalanced `<fs>` marker
(D7). Add `--allow-partial` to stop halfway and emit what you've done.

Then, for the first time in this project, a real number:

```bash
python3 eval/score.py --eval-set eval/e1/e1_pass1.jsonl \
    --hyp <a model's hypotheses> --model-id gemma-e4b-4bit --guess-tags
```

`--guess-tags` is needed only if you left the `TAGS:` lines blank. Overall
WER/CER works without tags; **per-language WER and switch-point accuracy do
not**, and `score.py --publish` refuses any run that used guessed tags (D11).
Filling `TAGS:` is a separate, optional pass — `to_evalset.py --require-tags`
tells you when you're done.

---

## 2. Do this in six weeks (pass 2), and why it is not optional

**Transcribe the same 27 clips again, from scratch, without looking at pass 1.**
Not next week — long enough that you have genuinely forgotten your own choices.
Put `e1_pass1.jsonl` somewhere you won't accidentally open. Regenerate a clean
worksheet (`make_worksheet.py`), fill it, and write `e1_pass2.jsonl`.

Then measure how much you agree with yourself, by running the _same normaliser_
over both sides — pass 1 as the reference, pass 2 as the "hypothesis":

```bash
python3 eval/e1/to_evalset.py --worksheet eval/e1/worksheet.pass2.md \
    --out eval/e1/e1_pass2.jsonl
# reshape pass 2 into a hypothesis file, then:
python3 eval/score.py --eval-set eval/e1/e1_pass1.jsonl \
    --hyp eval/e1/e1_pass2_hyp.jsonl --model-id human-pass2 --guess-tags
```

The WER that comes out is **your self-agreement rate**, and it is the error bar
on everything else. Normalising both sides identically is the whole trick: it
folds away the differences that are only typing habits (`nahi`/`nahin`,
`three`/`3`, capitalisation, punctuation) and leaves the differences that are
genuinely about what you heard.

**State this plainly, because it is the point:** if your self-agreement is poor,
**every WER quoted from this set is invalid** — not noisy, invalid. If the human
who wrote the reference disagrees with themselves at, say, 15 %, then a model
scoring 12 % and a model scoring 20 % cannot be distinguished, and any ranking
built on that set is measuring transcription drift, not recognition. There is no
statistical rescue for it. The fix is upstream: tighten the normalisation rules
that turned out to be ambiguous, note the change (it changes published numbers —
the policy version is hashed into every result file), and re-transcribe.

Report the self-agreement rate **next to every WER from this set, always.** A
WER without it is a number with no error bar.

Two honest caveats about the design. The rules in the cheat-sheet are what makes
pass 2 comparable to pass 1 — which also means self-agreement measures your
consistency _under those rules_, and a rule that is simply ambiguous will show
up as disagreement even when you heard identically both times. And self-
agreement is a floor, not a ceiling: you can be perfectly consistent and
consistently mishear the same word. One transcriber, one pair of ears. A second
human would measure something this cannot.

---

## 3. The anchoring decision: **blind by default**

**The question.** Showing the five model hypotheses next to a blank reference
line risks anchoring you toward what the models said. Show them, fold them, or
add a `--blind` mode?

**The call: blind is not a mode, it is the default and the only generated
layout. The hypotheses are moved out of the worksheet entirely, into
`hypotheses.md`.** `--show-hypotheses` inlines them behind a `<details>` fold
for anyone who deliberately overrides it; nothing generates that by default.

**Why, and why this is stronger than a fold.** The bias here is not a general
worry about anchoring — it is specifically self-defeating for _this_ eval set:

1. **It contaminates the only thing E1 produces.** The output is a reference
   used to score those same five models. A reference anchored toward the models
   is a reference that agrees with them by construction, so their WER drops for
   reasons that have nothing to do with the audio. You would not be measuring
   the models; you would be measuring how persuasive their guesses looked in a
   markdown table. That is exactly the fake-accuracy failure this whole harness
   was built to prevent, arriving through the front door.

2. **These 27 clips are the worst possible place to allow it.** They were
   selected _because_ the models disagree most here. Several are 1.5-second
   Gujarati greetings where the outputs were Japanese, Chinese and English
   (`Kem chho chho` → `Game chosen` / `Kim Choson` / `game结束。`). A plausible-
   looking wrong string, on a short ambiguous clip, is the maximally anchoring
   stimulus. Where anchoring would be harmless the clip isn't on this list.

3. **A fold is not a control, it is a speed bump.** `<details>` in a text editor
   is plain text; in a rendered view it is one click. Anchoring works on
   exposure, and it is not undone by having intended not to look. The only
   reliable control is that the text is not in the file you are typing into. The
   cost of the stronger control is one extra file — trivially cheap.

4. **The contamination is invisible afterwards.** A wrong reference does not
   announce itself: it produces a clean, confident, _precise_ WER table that is
   simply wrong, and nothing downstream can detect it. Asymmetric risk gets the
   conservative default.

**Why keep the hypotheses at all**, rather than delete them: they are genuinely
useful _after_ you have committed a line. When your reference disagrees with all
five, that clip is worth a second listen. When it disagrees with exactly one,
that is the finding you came for. `hypotheses.md` therefore exists, is
cross-linked per clip, and says at the top that reading it early destroys the
exercise. **Every model line in both files is labelled a hypothesis, never a
suggestion.** No model, heuristic, or script ever writes into a `REFERENCE:`
line — `test_e1.py::test_no_reference_is_ever_prefilled` asserts it in both
layouts.

**Residual risk, stated:** if you _do_ peek, nothing detects it. The control is
procedural, not enforced. Pass 2 does not catch it either — if you were anchored
in pass 1 you will likely be anchored the same way in pass 2, and self-agreement
will look _better_, not worse. That asymmetry is the reason for the strongest
practical default rather than a fold.

---

## 4. Regenerating

```bash
python3 eval/e1/make_worksheet.py            # rewrite worksheet.md + hypotheses.md
python3 eval/e1/make_worksheet.py --check    # assert the set is still the documented 27
python3 eval/e1/test_e1.py                   # 25 tests, offline
```

The 27-clip set is **derived, not hard-coded**: `make_worksheet.py` re-applies
the published rule (top 20 by `mean_pairwise_divergence`, plus every clip where
a model produced no output, plus every Gujarati-tagged clip) to
`eval/results/codeswitch_bench_5model.json`, and reproduces the documented set
exactly — including the three swaps against Creed's 4-model shortlist (IN
`U0455`, `U0554`, `U0761`; OUT `U0654`, `U0673`, `U0749`,
`codeswitch_bench_incumbent.md` §4). `EXPECTED_27` is asserted against the
derivation, so a shortlist change is a code change with a failing test, not a
silent hand-edit.

If the shortlist does change after you've started, **do not hand-edit the
worksheet**: regenerate, and transcribe the new clips into a fresh copy.
`to_evalset.py` refuses unknown utt_ids precisely so a stale worksheet cannot
quietly produce a mismatched eval set.

**Nothing in this directory runs a model, downloads anything, or touches
`history.db`, `recordings/` (read-only, referenced by absolute path) or
`settings_store.json`. No audio leaves the machine.**
