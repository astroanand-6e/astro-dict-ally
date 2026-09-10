"""Build a referenced eval set from FLEURS, so WER means something.

WHY THIS EXISTS
---------------
`eval/codeswitch_bench.py` cannot report WER: the 631-clip corpus has no
reference transcripts, so every number it prints is reference-free by
construction (see that file's header). That is honest, but it leaves the
project unable to answer "how accurate is astro?" at all, and unable to sit
next to any published WER table.

FLEURS closes that gap. It ships human references for 102 languages, it is the
eval set third-party ASR results are commonly reported on, and it is small
(~12h/language total, a few hundred test clips) so a run costs minutes.

The output is exactly the contract `eval/score.py` already consumes:

    evalset.jsonl   {utt_id, reference, tags:[...]}
    audio/<utt_id>.wav

so scoring is the existing, unmodified scorer:

    python eval/score.py --eval-set <evalset> --hyp <hyp> --model-id astro

TAGS AND --publish
------------------
FLEURS is monolingual per language, so every token gets that language's tag.
That is a manifest tag, not a heuristic guess, so `--publish` accepts it. It
also means FLEURS measures recognition accuracy ONLY — it contains no
code-switching, and a good FLEURS WER says nothing about script policy. The two
harnesses answer different questions and neither replaces the other.

Usage:
    python eval/fleurs_evalset.py --lang hi_in --split test --limit 200
    python eval/fleurs_evalset.py --lang de_de,fr_fr,it_it,es_419,pt_br --limit 200
"""

from __future__ import annotations

import argparse
import json
import os

# FLEURS config -> the language tag score.py should stamp on every token.
LANG_TAGS = {
    "hi_in": "hi",
    "en_us": "en",
    "de_de": "de",
    "fr_fr": "fr",
    "it_it": "it",
    "es_419": "es",
    "pt_br": "pt",
    "gu_in": "gu",
}


def build(lang: str, split: str, limit: int, out_root: str) -> str:
    from datasets import load_dataset
    import soundfile as sf

    tag = LANG_TAGS.get(lang)
    if tag is None:
        raise SystemExit(
            f"No tag mapping for {lang!r}. Add it to LANG_TAGS — do not let "
            "score.py guess, a guessed tag is not quotable (NORMALISATION.md D11)."
        )

    out_dir = os.path.join(out_root, f"fleurs_{lang}_{split}")
    audio_dir = os.path.join(out_dir, "audio")
    os.makedirs(audio_dir, exist_ok=True)

    ds = load_dataset("google/fleurs", lang, split=split, streaming=True)

    manifest = os.path.join(out_dir, "evalset.jsonl")
    n = 0
    with open(manifest, "w") as fh:
        for row in ds:
            if n >= limit:
                break
            # `transcription` is the normalised reference; `raw_transcription`
            # keeps case and punctuation. score.py normalises anyway, but the
            # normalised field is the one FLEURS results are quoted against.
            ref = (row.get("transcription") or "").strip()
            if not ref:
                continue

            utt_id = f"fleurs-{lang}-{row['id']}"
            audio = row["audio"]
            sf.write(
                os.path.join(audio_dir, f"{utt_id}.wav"),
                audio["array"],
                audio["sampling_rate"],
            )

            fh.write(json.dumps({
                "utt_id": utt_id,
                "reference": ref,
                "tags": [tag] * len(ref.split()),
                "audio": os.path.join("audio", f"{utt_id}.wav"),
            }, ensure_ascii=False) + "\n")
            n += 1

    print(f"{lang}: wrote {n} clips -> {manifest}")
    return manifest


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--lang", required=True,
                   help="FLEURS config(s), comma-separated, e.g. hi_in,de_de")
    p.add_argument("--split", default="test", choices=["train", "validation", "test"])
    p.add_argument("--limit", type=int, default=200,
                   help="clips per language; FLEURS test is ~350-900/lang")
    p.add_argument("--out", default="eval/data",
                   help="root for the generated eval sets")
    args = p.parse_args(argv)

    for lang in [x.strip() for x in args.lang.split(",") if x.strip()]:
        build(lang, args.split, args.limit, args.out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
