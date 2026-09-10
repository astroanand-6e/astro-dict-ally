# Example Elicitation Script — fixture only

Structurally identical to `elicitation-script.md` (headers, table shape,
`script_target=` on the code-switch sections only), with invented, obviously
synthetic sentences. Nothing here was spoken by anyone; it exists to exercise
`elicitation_script.py`, `tags.py` and `to_evalset.py`.

## lang_set: hi-en (Hindi + English, script_target=deva+latn / latn)

| id           | native                     | roman                                | probes                                        |
| ------------ | -------------------------- | ------------------------------------ | --------------------------------------------- |
| ex_hi_en_001 | कल meeting है।             | kal meeting hai.                     | baseline                                      |
| ex_hi_en_002 | ये गलत है, इसे delete करो। | ye galat hai, ise delete karo.       | multi-word check                              |
| ex_hi_en_003 | यह एक पंक्ति है।           | ye ek broken example line hai extra. | mismatch-fixture: word-count deliberately off |

## lang_set: hi (Hindi only — script-policy control, no code-switch)

| id        | native        | roman         | probes |
| --------- | ------------- | ------------- | ------ |
| ex_hi_001 | नमस्ते दोस्त। | namaste dost. |        |

## lang_set: en (English only — regression guard)

| id        | text                           | probes |
| --------- | ------------------------------ | ------ |
| ex_en_001 | The build is green so ship it. |        |
