"""Parse the READ-ALOUD elicitation script into prompt rows.

This is the ONE parser for `elicitation-script.md`'s table format. `record.py`
and `to_evalset.py` both import it so the id/lang_set/script_target/native/
roman a human recorded against and the id/lang_set/script_target/native/roman
later scored against can never drift apart.

Why this exists instead of reusing `record_corpus.py --prompts`: that parser
extracts markdown *list* items (`^[-*]`) as free-text paraphrase cues — see its
own docstring, "DICTATE, don't read" — for the *dictation* elicitation file.
The read-aloud file is a markdown *table* (`| id | native | roman | probes |`),
which contains zero list-item lines, so `record_corpus.py --prompts
elicitation-script.md` would silently find 0 prompts and fall through to its
`--freeform` default (20 blank dictation turns), discarding every reference
sentence in the file without erroring. It also expects to fill `text_native` /
`text_romanized` from a post-hoc `--transcribe` pass; this file's whole point
is that those columns are already gold, written before the audio exists. So
this is a new, small parser for a new, incompatible input shape — not a
divergent copy of anything `record_corpus.py` does for scoring or audio I/O
(both of those are unchanged: same WAV capture shape, same content hash).

Section header shape:

    ## lang_set: hi-en  (Hindi + English, script_target=deva+latn / latn)

`script_target=` is present for the three code-switch sets (`hi-en`, `gu-en`,
`hi-gu-en`) and absent for the three single-language control sets (`hi`, `gu`,
`en`) — that asymmetry is in the source file, not a parsing gap; `read_prompts`
reports it as `None` rather than inventing a value (see RECORDING.md item 4).

Table shape is read from its own header row, not hard-coded by section name,
because the `en` section uses `id | text | probes` while every other section
uses `id | native | roman | probes`.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

_SECTION_RE = re.compile(
    r"^##\s*lang_set:\s*([a-z-]+)\s*\((?P<desc>[^)]*)\)\s*$"
)
_SCRIPT_TARGET_RE = re.compile(r"script_target=([^)]*)")


@dataclass(frozen=True)
class Prompt:
    id: str
    lang_set: str
    script_target: str | None
    native: str | None  # None for the `en` (English-only) set
    reference: str  # what gets read aloud AND what score.py scores against
    probes: str


def _split_row(line: str) -> list[str] | None:
    """Split a markdown table row into cells, or None if it isn't one."""
    s = line.strip()
    if not s.startswith("|"):
        return None
    cells = [c.strip() for c in s.strip("|").split("|")]
    if not cells or all(re.fullmatch(r":?-+:?", c) for c in cells):
        return None  # header separator row (---|---|---)
    return cells


def read_prompts(path: str) -> list[Prompt]:
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    prompts: list[Prompt] = []

    lang_set: str | None = None
    script_target: str | None = None
    header: list[str] | None = None  # lowercased column names for this table

    for line in text.splitlines():
        m = _SECTION_RE.match(line.strip())
        if m:
            lang_set = m.group(1)
            st = _SCRIPT_TARGET_RE.search(m.group("desc"))
            script_target = st.group(1).strip() if st else None
            header = None
            continue
        if line.strip().startswith("##"):
            # left the lang_set table (next section, e.g. "## After recording")
            lang_set = None
            header = None
            continue
        if lang_set is None:
            continue

        cells = _split_row(line)
        if cells is None:
            continue
        if header is None:
            header = [c.lower() for c in cells]
            continue

        row = dict(zip(header, cells))
        if "id" not in row or not row["id"]:
            continue  # malformed row; report_ambiguities() flags these

        if "native" in row and "roman" in row:
            native, reference = row["native"], row["roman"]
        elif "text" in row:
            native, reference = None, row["text"]
        else:
            continue  # unrecognised table shape; not silently guessed at

        prompts.append(
            Prompt(
                id=row["id"],
                lang_set=lang_set,
                script_target=script_target,
                native=native or None,
                reference=reference,
                probes=row.get("probes", ""),
            )
        )

    return prompts


def coverage(prompts: list[Prompt]) -> dict[str, int]:
    counts: dict[str, int] = {}
    for p in prompts:
        counts[p.lang_set] = counts.get(p.lang_set, 0) + 1
    return counts
