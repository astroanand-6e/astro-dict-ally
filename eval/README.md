# eval/ — the scoring harness

Offline. It scores transcripts and never loads a model, downloads a weight, or
touches the microphone.

| file                                   | what it is                                                                                                         |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| [`NORMALISATION.md`](NORMALISATION.md) | **the orthography and normalisation policy.** Read this first — it is the decision, the code is the implementation |
| [`score.py`](score.py)                 | WER + CER, per-language error rates, switch-point accuracy, content-hash-keyed results                             |
| [`test_score.py`](test_score.py)       | fixture tests with hand-counted error totals                                                                       |
| [`requirements.txt`](requirements.txt) | one optional pin; the core is stdlib-only                                                                          |
| [`fixtures/`](fixtures/)               | format examples and test inputs — **not** the eval set                                                             |
| [`RECORDING.md`](RECORDING.md)         | how to record the READ-ALOUD eval set (T-028) — the one command, and how to redo a single utterance                |
| [`readaloud/`](readaloud/)             | the read-aloud recording harness + parser + tag derivation + `manifest.jsonl` → eval-set converter                 |

```bash
python3 -m unittest discover -s eval          # 30 tests, no dependencies

python3 eval/score.py \
  --eval-set eval/fixtures/example_evalset.jsonl \
  --hyp      eval/fixtures/example_hyp.jsonl \
  --model-id qwen3-asr-1.7b-base \
  --results  results/
```

Flags: `--keep-fillers` (D6), `--drop-false-starts` (D7), `--guess-tags`
(D11, smoke tests only), `--publish` (asserts the run is quotable — refuses
guessed tags).

## What it will not let you do

The harness is opinionated on purpose, because the failure modes it guards
against all produce a plausible-looking number rather than an error:

- **Score a partial run.** An eval utterance with no hypothesis is a hard
  failure, not a skipped row.
- **Score Devanagari against a Roman reference.** That reports ~100% WER and
  reads as a model failure rather than a missing dependency, so it raises.
- **Publish guessed language tags.** `--publish` refuses.
- **Overwrite a result.** Files are keyed by `(eval-set hash, model id,
hypothesis hash)`; a different run lands in a different file.

## Not done yet

There is still **no recorded eval set** — the harness that makes one
measurable exists on two paths now:

- **Read-aloud** (`RECORDING.md`, `readaloud/`) — reference text already
  exists, exempt from Gate E1, just needs a human to sit down and record 71
  utterances. Not yet recorded.
- **Dictation** (`e1/`) — needs the paraphrased corpus recorded _and_ the E1
  self-agreement gate (twice-hand-transcribed, ≥6h apart) passed. Blocked on
  the human.

This harness makes both _measurable_; it does not make either of them done.
No WER number should be published from here until at least one is.
