#!/usr/bin/env python3
"""Record the READ-ALOUD elicitation set (T-028) — one WAV per fixed-wording
row of `elicitation-script.md`, paired with its already-written reference.

Unlike `record_corpus.py` (the dictation harness), there is no `--transcribe`
pass here: the reference text exists before the audio does, so this script's
only job is capture + bookkeeping. Audio capture (sounddevice, 16 kHz mono,
content-hashed) mirrors `record_corpus.py` deliberately — it is a proven,
working shape and there is no reason to invent a second one.

Usage
-----
    # first run: records every prompt not already in the manifest, in file order
    python3 eval/readaloud/record.py --script "/path/to/elicitation-script.md"

    # resume later — already-recorded ids are skipped automatically
    python3 eval/readaloud/record.py --script "/path/to/elicitation-script.md"

    # just one lang_set (a session doesn't have to be all 71 in one sitting)
    python3 eval/readaloud/record.py --script "..." --speaker anand --lang-set hi-en

    # redo ONE fumbled row, without touching the other 70
    python3 eval/readaloud/record.py --script "..." --speaker anand --redo cs_hi_en_010

    # progress only, no microphone touched
    python3 eval/readaloud/record.py --script "..." --status

Then build the scoreable eval-set:
    python3 eval/readaloud/to_evalset.py --out eval/readaloud/readaloud.jsonl

T-037 two-speaker split
------------------------
`--speaker {anand,rishi}` selects who is recording this session, and is
required for anything that touches the microphone (plain run, `--redo`).
Which ids a speaker may record comes from the committed
`speaker_split.json` (see `speaker_split.py`'s module docstring for the
overlapping-core design and why): most ids belong to exactly one speaker's
disjoint tail, but a shared core subset belongs to BOTH speakers on
purpose, so a later WER gap on the same sentence can be attributed to the
speaker rather than the sentence. Because a core id is legitimately
recorded twice, the manifest key is `(id, speaker)`, not `id` alone, and
each speaker's takes live under `audio/<speaker>/`. `--status` with no
`--speaker` shows both speakers' coverage side by side.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import wave
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from elicitation_script import Prompt, coverage, read_prompts  # noqa: E402
from speaker_split import SPEAKERS, DEFAULT_SPLIT_PATH, load_split  # noqa: E402

HERE = Path(__file__).resolve().parent
AUDIO_DIR = HERE / "audio"
MANIFEST = HERE / "manifest.jsonl"
SAMPLE_RATE = 16000


def _manifest_key(id_: str, speaker: str) -> str:
    """A core id is deliberately recorded once per speaker, so `id` alone
    cannot be the manifest key — `(id, speaker)` can."""
    return f"{id_}::{speaker}"


def _load_manifest() -> dict[str, dict]:
    if not MANIFEST.exists():
        return {}
    rows = [json.loads(l) for l in MANIFEST.read_text().splitlines() if l.strip()]
    return {_manifest_key(r["id"], r["speaker"]): r for r in rows}


def _assigned_ids(prompts: list[Prompt], split: dict[str, list[str]], speaker: str) -> list[Prompt]:
    """Prompts `speaker` is allowed to record: their disjoint tail, plus
    every shared core id — in file order."""
    return [p for p in prompts if speaker in split.get(p.id, [])]


def _todo(
    prompts: list[Prompt], manifest: dict[str, dict], split: dict[str, list[str]], speaker: str
) -> list[Prompt]:
    assigned = _assigned_ids(prompts, split, speaker)
    return [p for p in assigned if _manifest_key(p.id, speaker) not in manifest]


def _save_manifest(rows: dict[str, dict]) -> None:
    MANIFEST.parent.mkdir(parents=True, exist_ok=True)
    ordered = sorted(rows.values(), key=lambda r: (r["id"], r["speaker"]))
    MANIFEST.write_text(
        "\n".join(json.dumps(r, ensure_ascii=False) for r in ordered) + "\n"
    )


def _hash_audio(audio) -> str:
    return hashlib.sha256(audio.tobytes()).hexdigest()[:16]


def _write_wav(path: Path, audio) -> None:
    import numpy as np

    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "w") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(SAMPLE_RATE)
        wf.writeframes((np.clip(audio, -1, 1) * 32767).astype(np.int16).tobytes())


def _record_one():
    """Two-stage capture: ENTER to start (after reading the line on screen),
    ENTER to stop. `record_corpus.py` starts capturing the instant the
    function is called, which is fine for "dictate whatever comes to mind"
    but would clip the first syllable here, where the reader needs a beat to
    read the fixed line first. Returns None if nothing was captured or the
    take was skipped (Ctrl-C)."""
    import numpy as np
    import sounddevice as sd

    try:
        input("  press ENTER when ready to read the line ... ")
    except KeyboardInterrupt:
        print("  (skipped)")
        return None

    frames: list = []

    def cb(indata, _f, _t, _s):
        frames.append(indata[:, 0].copy())

    with sd.InputStream(samplerate=SAMPLE_RATE, channels=1, callback=cb):
        try:
            input("  🎙  recording — ENTER to stop, Ctrl-C to discard ... ")
        except KeyboardInterrupt:
            print("  (discarded)")
            return None
    if not frames:
        return None
    return np.concatenate(frames).astype(np.float32)


def _record_prompt(p: Prompt, take: int, speaker: str, *, is_core: bool) -> dict | None:
    core_tag = "  (core — also read by the other speaker)" if is_core else ""
    print(f"\n[{p.id}]  lang_set={p.lang_set}  script_target={p.script_target}{core_tag}")
    if p.native:
        print(f"  native > {p.native}")
    print(f"  read   > {p.reference}")
    if p.probes:
        print(f"  probes : {p.probes}")

    audio = _record_one()
    if audio is None or len(audio) < SAMPLE_RATE * 0.3:
        print("  too short / discarded — not saved\n")
        return None

    h = _hash_audio(audio)
    rel = f"audio/{speaker}/{p.id}.wav"
    _write_wav(HERE / rel, audio)
    row = {
        "id": p.id,
        "lang_set": p.lang_set,
        "script_target": p.script_target,
        "native": p.native,
        "reference": p.reference,
        "probes": p.probes,
        "wav_path": f"eval/readaloud/{rel}",
        "audio_sha256_16": h,
        "duration_s": round(len(audio) / SAMPLE_RATE, 2),
        "speaker": speaker,
        "take": take,
        "recorded_at": datetime.now(timezone.utc).isoformat(),
    }
    print(f"  ✓ saved ({row['duration_s']}s, take {take})\n")
    return row


def _print_status_for(
    prompts: list[Prompt], manifest: dict[str, dict], split: dict[str, list[str]], speaker: str
) -> None:
    assigned = _assigned_ids(prompts, split, speaker)
    counts = coverage(assigned)
    done = {ls: 0 for ls in counts}
    for p in assigned:
        if _manifest_key(p.id, speaker) in manifest:
            done[p.lang_set] += 1
    print(f"--- {speaker} ---")
    total_have, total_want = 0, 0
    for ls, want in counts.items():
        have = done.get(ls, 0)
        total_have += have
        total_want += want
        flag = "" if have == want else "   ← incomplete"
        print(f"  {ls:<10} {have:>3}/{want:<3}{flag}")
    print(f"  {'TOTAL':<10} {total_have:>3}/{total_want:<3}")
    missing = [p.id for p in assigned if _manifest_key(p.id, speaker) not in manifest]
    if missing:
        print(f"  missing ({len(missing)}): {', '.join(missing[:12])}"
              + (" ..." if len(missing) > 12 else ""))


def _print_status(
    prompts: list[Prompt], manifest: dict[str, dict], split: dict[str, list[str]], speaker: str | None
) -> None:
    for s in ((speaker,) if speaker else SPEAKERS):
        _print_status_for(prompts, manifest, split, s)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--script", required=True, help="path to elicitation-script.md")
    ap.add_argument("--split", default=str(DEFAULT_SPLIT_PATH), help="path to speaker_split.json")
    ap.add_argument("--speaker", choices=SPEAKERS, help="who is recording this session")
    ap.add_argument("--lang-set", help="only record this lang_set this session")
    ap.add_argument("--redo", metavar="ID", help="re-record exactly one utterance id")
    ap.add_argument("--status", action="store_true", help="print coverage, touch no audio")
    args = ap.parse_args()

    prompts = read_prompts(args.script)
    if not prompts:
        sys.exit(f"parsed 0 prompts from {args.script} — is this the read-aloud script?")

    split = load_split(Path(args.split), prompts)
    manifest = _load_manifest()

    if args.status:
        _print_status(prompts, manifest, split, args.speaker)
        return

    if not args.speaker:
        sys.exit("--speaker is required to record (anand or rishi) — see --status for coverage")

    if args.redo:
        by_id = {p.id: p for p in prompts}
        if args.redo not in by_id:
            sys.exit(f"{args.redo!r} is not in {args.script}")
        if args.speaker not in split.get(args.redo, []):
            sys.exit(f"{args.redo!r} is not assigned to speaker {args.speaker!r}")
        take = manifest.get(_manifest_key(args.redo, args.speaker), {}).get("take", 0) + 1
        is_core = len(split[args.redo]) > 1
        row = _record_prompt(by_id[args.redo], take, args.speaker, is_core=is_core)
        if row:
            manifest[_manifest_key(args.redo, args.speaker)] = row
            _save_manifest(manifest)
        return

    todo = _todo(prompts, manifest, split, args.speaker)
    if args.lang_set:
        todo = [p for p in todo if p.lang_set == args.lang_set]
    if not todo:
        print("Nothing to record — already at full coverage for this selection.")
        _print_status(prompts, manifest, split, args.speaker)
        return

    print(f"{len(todo)} utterance(s) to record. Ctrl-C on the 'ready' prompt to stop the session cleanly.\n")
    for p in todo:
        is_core = len(split[p.id]) > 1
        row = _record_prompt(p, take=1, speaker=args.speaker, is_core=is_core)
        if row:
            manifest[_manifest_key(p.id, args.speaker)] = row
            _save_manifest(manifest)  # after every row: a Ctrl-C never loses prior takes

    _print_status(prompts, manifest, split, args.speaker)


if __name__ == "__main__":
    main()
