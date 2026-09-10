# fixtures/

**These are format examples and unit-test inputs. They are NOT the eval set.**

The real eval set is ~80–120 hand-recorded, hand-transcribed utterances
(`Hinglish Dictation MVP.md` §4) that do not exist yet. The sentences here were
written by hand to exercise the scorer — every one has a known, hand-counted
error profile asserted in `../test_score.py`. Nothing here was spoken by
anyone, and no number computed from these files means anything about any model.

`example_evalset.jsonl` — one record per utterance:

```json
{
  "utt_id": "ex-001",
  "reference": "Mumbai mein aaj weather kaisa hai",
  "tags": ["neutral", "hi", "hi", "en", "hi", "hi"]
}
```

`tags` is one language tag per whitespace token of `reference`
(with `<fs>…</fs>` markers removed) — see NORMALISATION.md D11. They are data,
never inferred.

`example_hyp.jsonl` — what a system produced: `{"utt_id": …, "hypothesis": …}`.
