# E1 — hand-transcription worksheet, 27-clip disagreement set

**GENERATED FILE — but you are meant to edit it.** Regenerate the scaffolding with `python3 eval/e1/make_worksheet.py`; that overwrites this file, so copy it to `worksheet.pass1.md` before you start typing (see `README.md`).

**27 clips · 106.5 s of audio (1.8 min) · one sitting.** Typing time is the cost, not listening time; budget roughly an hour.

Set derived from `eval/results/codeswitch_bench_5model.json` by the rule in `codeswitch_bench.md` §3 / `codeswitch_bench_incumbent.md` §4: top 20 by model disagreement, plus every clip where a model produced nothing, plus every Gujarati-tagged clip. **Model disagreement is not WER** — it is a triage signal for where your hour buys the most information.

Order is hardest-first: clips 1-20 are the divergence top-20, 21-27 are the ones divergence alone would miss.

---

## Before you type a single line — the normalisation rules

These are `eval/NORMALISATION.md` D1-D11 compressed to one screen. They are the
rules that make pass 1 and pass 2 comparable. **Apply them as you type; do not
"clean up" afterwards.** Anything you decide ad hoc here, you will decide
differently in six weeks, and that difference will look like disagreement with
yourself when it is really just drift.

| rule                             | what you write                                                                                                                                                                                                                                                                    |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **D1 — script**                  | **Roman letters only.** No Devanagari, no Gujarati script. `मैं` → `main`, `કેમ છો` → `kem cho`. A Devanagari character in a reference is a hard error and `to_evalset.py` will refuse the file.                                                                                  |
| **D5 — numerals**                | **Digits.** `three`, `teen`, `३` → `3`. Write the digit even where you said the word. Do _not_ compose multi-word numbers: "twenty three" → `20 3`. Leave `do`, `char`, `chah`, `saath` alone — they are words here, not numbers.                                                 |
| **D6 — filled pauses**           | **Write them verbatim, exactly as said:** `um`, `umm`, `uh`, `uhh`, `uhm`, `hmm`, `mm`, `er`, `ah`, `eh`. The scorer deletes them by default and _counts_ them; it cannot count what you did not write. `haan` and `arre` are **not** fillers — write them as the words they are. |
| **D7 — false starts**            | **Mark the abandoned fragment inline, verbatim:** `main kal <fs>ja</fs> main aaj ja raha hoon`. Keep the words you actually said inside the tags; do not tidy them away.                                                                                                          |
| **D8 — English / tech**          | **English spelling, never nativised.** `github`, `api`, `transcribe`, `Northeastern`. Acronyms closed and unpunctuated: `api`, not `A.P.I.`                                                                                                                                       |
| **D9 — spelling variants**       | Romanised Hindi has no standard spelling, so pick one and _keep picking it_. Canonical forms used by the scorer's fold table: `nahi`, `hai`, `kya`, `mein`. When in doubt, prefer the shortest common spelling and stay consistent across all 27 clips.                           |
| **D3 / D4 — case & punctuation** | Don't agonise. Case and punctuation are folded away for WER and reported separately. Type naturally; **never** let punctuation change the words.                                                                                                                                  |
| **D10 — whitespace**             | Single spaces, no leading/trailing space.                                                                                                                                                                                                                                         |

**Transcribe what was said, not what was meant.** If you mumbled, write the
mumble. If you said the wrong word, write the wrong word. The whole point of a
human reference is that it records the audio, not your intent.

### The optional `TAGS:` line (D11)

`TAGS:` is one language tag per whitespace token of your reference, from
`{en, hi, gu, neutral}`, space-separated. `<fs>` markers do not count as
tokens. `neutral` is for digits, proper nouns, and genuinely shared words.

Tags are **data, never inference** — `score.py` refuses `--publish` on
heuristically-tagged runs. You can leave `TAGS:` blank on the first pass and
fill it later; `to_evalset.py` will emit the record without tags and tell you
which clips still need them. Per-language WER and switch-point accuracy are
unavailable until they are filled; overall WER/CER is not.

## How to use this file

1. Play the clip: copy the `afplay` line into a terminal.
2. Type what you hear on the `REFERENCE:` line inside the fenced block, applying the rules above.
3. Optionally fill `TAGS:`. Leave it blank if you want to do a tagging pass later.
4. **Do not look at the machine hypotheses until your line is written.** They are there to explain a disagreement afterwards, not to help you hear.
5. When all 27 are filled: `python3 eval/e1/to_evalset.py --worksheet eval/e1/worksheet.pass1.md --out eval/e1/e1_pass1.jsonl`

Only the fenced `UTT:` / `REFERENCE:` / `TAGS:` blocks are parsed. Everything else in this file is prose you can scribble on freely.

---

## Progress tally

| #   | utt_id  | dur s | cumulative s | % of audio |
| --- | ------- | ----- | ------------ | ---------- |
| 1   | `U0677` | 1.8   | 1.8          | 2 %        |
| 2   | `U0239` | 1.2   | 3.0          | 3 %        |
| 3   | `U0241` | 1.6   | 4.6          | 4 %        |
| 4   | `U0260` | 1.7   | 6.3          | 6 %        |
| 5   | `U0680` | 4.4   | 10.7         | 10 %       |
| 6   | `U0261` | 3.8   | 14.5         | 14 %       |
| 7   | `U0682` | 2.3   | 16.8         | 16 %       |
| 8   | `U0258` | 2.4   | 19.2         | 18 %       |
| 9   | `U0642` | 3.4   | 22.6         | 21 %       |
| 10  | `U0450` | 2.4   | 25.0         | 24 %       |
| 11  | `U0753` | 1.9   | 27.0         | 25 %       |
| 12  | `U0554` | 3.1   | 30.0         | 28 %       |
| 13  | `U0242` | 4.5   | 34.5         | 32 %       |
| 14  | `U0238` | 1.9   | 36.4         | 34 %       |
| 15  | `U0394` | 9.4   | 45.8         | 43 %       |
| 16  | `U0761` | 5.5   | 51.3         | 48 %       |
| 17  | `U0240` | 3.8   | 55.0         | 52 %       |
| 18  | `U0690` | 3.8   | 58.9         | 55 %       |
| 19  | `U0455` | 4.7   | 63.6         | 60 %       |
| 20  | `U0445` | 13.3  | 76.8         | 72 %       |
| 21  | `U0443` | 8.3   | 85.1         | 80 %       |
| 22  | `U0641` | 1.8   | 87.0         | 82 %       |
| 23  | `U0737` | 2.9   | 89.8         | 84 %       |
| 24  | `U0745` | 4.4   | 94.2         | 89 %       |
| 25  | `U0778` | 6.0   | 100.2        | 94 %       |
| 26  | `U0799` | 2.7   | 103.0        | 97 %       |
| 27  | `U0817` | 3.5   | 106.5        | 100 %      |

---

## The clips

### 1/27 — `U0677` (1.8 s)

- corpus tags: `SHORT|SWITCH` · model disagreement: 1.000
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787963325.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787963325.wav"`
- progress after this clip: 1.8 / 106.5 s (2 %), 26 clips left

```
UTT: U0677
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0677`](hypotheses.md#u0677)). **Do not open it until the line above is filled in.**_

### 2/27 — `U0239` (1.2 s)

- corpus tags: `ARTIFACT|GUJARATI|SHORT|SWITCH` · model disagreement: 0.967
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657508.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657508.wav"`
- progress after this clip: 3.0 / 106.5 s (3 %), 25 clips left

```
UTT: U0239
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0239`](hypotheses.md#u0239)). **Do not open it until the line above is filled in.**_

### 3/27 — `U0241` (1.6 s)

- corpus tags: `SHORT|SWITCH` · model disagreement: 0.967
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657520.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657520.wav"`
- progress after this clip: 4.6 / 106.5 s (4 %), 24 clips left

```
UTT: U0241
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0241`](hypotheses.md#u0241)). **Do not open it until the line above is filled in.**_

### 4/27 — `U0260` (1.7 s)

- corpus tags: `SHORT|SWITCH` · model disagreement: 0.967
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786812576.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786812576.wav"`
- progress after this clip: 6.3 / 106.5 s (6 %), 23 clips left

```
UTT: U0260
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0260`](hypotheses.md#u0260)). **Do not open it until the line above is filled in.**_

### 5/27 — `U0680` (4.4 s)

- corpus tags: `SWITCH` · model disagreement: 0.957
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787963349.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787963349.wav"`
- progress after this clip: 10.7 / 106.5 s (10 %), 22 clips left

```
UTT: U0680
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0680`](hypotheses.md#u0680)). **Do not open it until the line above is filled in.**_

### 6/27 — `U0261` (3.8 s)

- corpus tags: `GUJARATI|SWITCH` · model disagreement: 0.944
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786812584.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786812584.wav"`
- progress after this clip: 14.5 / 106.5 s (14 %), 21 clips left

```
UTT: U0261
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0261`](hypotheses.md#u0261)). **Do not open it until the line above is filled in.**_

### 7/27 — `U0682` (2.3 s)

- corpus tags: `SWITCH` · model disagreement: 0.929
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787963517.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787963517.wav"`
- progress after this clip: 16.8 / 106.5 s (16 %), 20 clips left

```
UTT: U0682
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0682`](hypotheses.md#u0682)). **Do not open it until the line above is filled in.**_

### 8/27 — `U0258` (2.4 s)

- corpus tags: `SWITCH` · model disagreement: 0.905
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786771060.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786771060.wav"`
- progress after this clip: 19.2 / 106.5 s (18 %), 19 clips left

```
UTT: U0258
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0258`](hypotheses.md#u0258)). **Do not open it until the line above is filled in.**_

### 9/27 — `U0642` (3.4 s)

- corpus tags: `GUJARATI|SWITCH` · model disagreement: 0.896
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787864867.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787864867.wav"`
- progress after this clip: 22.6 / 106.5 s (21 %), 18 clips left

```
UTT: U0642
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0642`](hypotheses.md#u0642)). **Do not open it until the line above is filled in.**_

### 10/27 — `U0450` (2.4 s)

- corpus tags: `SWITCH` · model disagreement: 0.860
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787107987.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787107987.wav"`
- progress after this clip: 25.0 / 106.5 s (24 %), 17 clips left

```
UTT: U0450
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0450`](hypotheses.md#u0450)). **Do not open it until the line above is filled in.**_

### 11/27 — `U0753` (1.9 s)

- corpus tags: `SHORT|SWITCH` · model disagreement: 0.833
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788117237.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788117237.wav"`
- progress after this clip: 27.0 / 106.5 s (25 %), 16 clips left

```
UTT: U0753
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0753`](hypotheses.md#u0753)). **Do not open it until the line above is filled in.**_

### 12/27 — `U0554` (3.1 s)

- corpus tags: `SWITCH` · model disagreement: 0.825
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787285053.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787285053.wav"`
- progress after this clip: 30.0 / 106.5 s (28 %), 15 clips left

```
UTT: U0554
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0554`](hypotheses.md#u0554)). **Do not open it until the line above is filled in.**_

### 13/27 — `U0242` (4.5 s)

- corpus tags: `GUJARATI|PROPNOUN|SWITCH` · model disagreement: 0.812
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657539.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657539.wav"`
- progress after this clip: 34.5 / 106.5 s (32 %), 14 clips left

```
UTT: U0242
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0242`](hypotheses.md#u0242)). **Do not open it until the line above is filled in.**_

### 14/27 — `U0238` (1.9 s)

- corpus tags: `GUJARATI|SHORT|SWITCH` · model disagreement: 0.800
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657501.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657501.wav"`
- progress after this clip: 36.4 / 106.5 s (34 %), 13 clips left

```
UTT: U0238
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0238`](hypotheses.md#u0238)). **Do not open it until the line above is filled in.**_

### 15/27 — `U0394` (9.4 s)

- corpus tags: `SWITCH` · model disagreement: 0.795
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786995907.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786995907.wav"`
- progress after this clip: 45.8 / 106.5 s (43 %), 12 clips left

```
UTT: U0394
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0394`](hypotheses.md#u0394)). **Do not open it until the line above is filled in.**_

### 16/27 — `U0761` (5.5 s)

- corpus tags: `SWITCH` · model disagreement: 0.793
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788117498.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788117498.wav"`
- progress after this clip: 51.3 / 106.5 s (48 %), 11 clips left

```
UTT: U0761
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0761`](hypotheses.md#u0761)). **Do not open it until the line above is filled in.**_

### 17/27 — `U0240` (3.8 s)

- corpus tags: `GUJARATI|SWITCH` · model disagreement: 0.789 · **1 model(s) produced no output**
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657515.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1786657515.wav"`
- progress after this clip: 55.0 / 106.5 s (52 %), 10 clips left

```
UTT: U0240
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0240`](hypotheses.md#u0240)). **Do not open it until the line above is filled in.**_

### 18/27 — `U0690` (3.8 s)

- corpus tags: `SWITCH|TECH|TECH_IN_HI_FRAME` · model disagreement: 0.776
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787972891.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787972891.wav"`
- progress after this clip: 58.9 / 106.5 s (55 %), 9 clips left

```
UTT: U0690
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0690`](hypotheses.md#u0690)). **Do not open it until the line above is filled in.**_

### 19/27 — `U0455` (4.7 s)

- corpus tags: `PROPNOUN|SWITCH` · model disagreement: 0.774
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787133489.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787133489.wav"`
- progress after this clip: 63.6 / 106.5 s (60 %), 8 clips left

```
UTT: U0455
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0455`](hypotheses.md#u0455)). **Do not open it until the line above is filled in.**_

### 20/27 — `U0445` (13.3 s)

- corpus tags: `LONG|NUMBER|SWITCH|TECH|TECH_IN_HI_FRAME` · model disagreement: 0.767
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787107902.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787107902.wav"`
- progress after this clip: 76.8 / 106.5 s (72 %), 7 clips left

```
UTT: U0445
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0445`](hypotheses.md#u0445)). **Do not open it until the line above is filled in.**_

---

### Clips 21-27 — low disagreement, still need a reference

Most of these are clips where one model returned **nothing** while the others agreed. Agreement between models that may share an error is not evidence; only a human reference tells real agreement from shared error. The rest are the remaining Gujarati-tagged clips.

### 21/27 — `U0443` (8.3 s)

- corpus tags: `ARTIFACT|GUJARATI|SWITCH|TECH|TECH_IN_HI_FRAME` · model disagreement: 0.701
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787107862.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787107862.wav"`
- progress after this clip: 85.1 / 106.5 s (80 %), 6 clips left

```
UTT: U0443
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0443`](hypotheses.md#u0443)). **Do not open it until the line above is filled in.**_

### 22/27 — `U0641` (1.8 s)

- corpus tags: `SHORT|SWITCH` · model disagreement: 0.743 · **1 model(s) produced no output**
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787864839.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1787864839.wav"`
- progress after this clip: 87.0 / 106.5 s (82 %), 5 clips left

```
UTT: U0641
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0641`](hypotheses.md#u0641)). **Do not open it until the line above is filled in.**_

### 23/27 — `U0737` (2.9 s)

- corpus tags: `SWITCH` · model disagreement: 0.750 · **1 model(s) produced no output**
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788110083.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788110083.wav"`
- progress after this clip: 89.8 / 106.5 s (84 %), 4 clips left

```
UTT: U0737
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0737`](hypotheses.md#u0737)). **Do not open it until the line above is filled in.**_

### 24/27 — `U0745` (4.4 s)

- corpus tags: `SWITCH` · model disagreement: 0.658 · **1 model(s) produced no output**
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788110516.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788110516.wav"`
- progress after this clip: 94.2 / 106.5 s (89 %), 3 clips left

```
UTT: U0745
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0745`](hypotheses.md#u0745)). **Do not open it until the line above is filled in.**_

### 25/27 — `U0778` (6.0 s)

- corpus tags: `ARTIFACT|SWITCH|TECH|TECH_IN_HI_FRAME` · model disagreement: 0.524 · **1 model(s) produced no output**
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788117982.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788117982.wav"`
- progress after this clip: 100.2 / 106.5 s (94 %), 2 clips left

```
UTT: U0778
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0778`](hypotheses.md#u0778)). **Do not open it until the line above is filled in.**_

### 26/27 — `U0799` (2.7 s)

- corpus tags: `SWITCH` · model disagreement: 0.761 · **1 model(s) produced no output**
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788121482.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788121482.wav"`
- progress after this clip: 103.0 / 106.5 s (97 %), 1 clips left

```
UTT: U0799
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0799`](hypotheses.md#u0799)). **Do not open it until the line above is filled in.**_

### 27/27 — `U0817` (3.5 s)

- corpus tags: `SWITCH` · model disagreement: 0.610 · **1 model(s) produced no output**
- audio: `/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788217375.wav`
- play: `afplay "/Users/anand/Library/Application Support/com.anand.astro/recordings/handy-1788217375.wav"`
- progress after this clip: 106.5 / 106.5 s (100 %), 0 clips left

```
UTT: U0817
REFERENCE:
TAGS:
```

_Machine hypotheses for this clip are in `hypotheses.md` ([`U0817`](hypotheses.md#u0817)). **Do not open it until the line above is filled in.**_
