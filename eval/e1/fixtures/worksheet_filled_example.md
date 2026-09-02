# FIXTURE — a filled E1 worksheet (round-trip test input)

Built from `eval/fixtures/example_evalset.jsonl`, whose four sentences were
written by hand to exercise the scorer. **Nothing here was spoken by anyone**
and no number computed from it means anything about any model. Its only job is
to prove `to_evalset.py` reproduces that JSONL byte-for-byte from a worksheet.

### `ex-001`

```
UTT: ex-001
REFERENCE: Mumbai mein aaj weather kaisa hai
TAGS: neutral hi hi en hi hi
```

### `ex-002`

```
UTT: ex-002
REFERENCE: Meeting three baje hai
TAGS: en neutral hi hi
```

### `ex-003`

```
UTT: ex-003
REFERENCE: umm main kal <fs>ja</fs> main aaj deploy karo
TAGS: neutral hi hi hi hi hi en hi
```

### `ex-004`

```
UTT: ex-004
REFERENCE: The build is green so ship it
TAGS: en en en en en en en
```

### a clip left blank mid-session

This one exercises `--allow-partial`.

```
UTT: ex-005
REFERENCE: 
TAGS: 
```
