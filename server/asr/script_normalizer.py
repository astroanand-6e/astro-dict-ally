"""Deterministic script-policy normalizer for code-switched dictation output.

Fixes `code-switch-research-plan.md` benchmark case #1 without training:

    08:41  Kम से कम हिंदी तो ढंग से transcribe कर ले.      <- Devanagari
    08:42  Shu tu Gujarati pun dung thi transcribe karisaksa. <- Roman

Three defects, all *policy* not capability: script flips between utterances,
`Kम` splits one word across scripts, and `ढंग से`/`dung thi` renders one lexeme
two ways. Prompt/context steering gets most of the way there but is
probabilistic; this layer makes the invariant a guarantee, which is what a demo
needs.

THE CENTRAL ASYMMETRY
---------------------
Measured, not assumed (see `romanize.py` and RESULTS.md's noisy-label finding):

    heart attack -> हेअर्त् अत्तच्क्     Latin->Indic: DESTRUCTIVE on English
    कम से कम     -> kama se kama        Indic->Latin: lossy (schwa insertion)
    નમસ્તે       -> नमस्ते               Indic->Indic: CLEAN

So the rules are deliberately not symmetric:

  * Indic -> Indic  : always safe. Used to collapse two Indic scripts into one.
  * Indic -> Latin  : allowed, but schwa-trimmed and flagged. `roman` mode is a
                      STRONG guarantee.
  * Latin -> Indic  : NEVER blind. Lexicon-table only. Otherwise `transcribe`
                      becomes `त्रन्स्च्रिबे`. `native` mode is therefore a
                      BEST-EFFORT guarantee, and we say so out loud.

That asymmetry is a finding, not a limitation to hide — report `roman` and
`native` consistency separately.
"""

from __future__ import annotations

import re
import unicodedata
from dataclasses import dataclass, field

from indic_transliteration import sanscript
from indic_transliteration.sanscript import transliterate

DEVA, GUJR, ITRANS = sanscript.DEVANAGARI, sanscript.GUJARATI, sanscript.ITRANS

_RANGES = {"deva": (0x0900, 0x097F), "gujr": (0x0A80, 0x0AFF)}
_LATIN = re.compile(r"[A-Za-z]")
_SCRIPT_CONST = {"deva": DEVA, "gujr": GUJR}

_PUNCT_MAP = {"|": ".", "॥": ".", "।": "."}


def char_script(ch: str) -> str | None:
    cp = ord(ch)
    for name, (lo, hi) in _RANGES.items():
        if lo <= cp <= hi:
            return name
    return "latn" if _LATIN.match(ch) else None


def scripts_in(text: str) -> set[str]:
    return {s for s in (char_script(c) for c in text) if s}


# ---------------------------------------------------------------------------

_SCHWA_KEEP = {"na", "ka", "ki", "ko", "kya", "hai", "tha", "ja", "aa", "ha", "pa"}


def _trim_schwa(itrans: str) -> str:
    """ITRANS is schwa-literal: `कम` -> `kama`, `अब` -> `aba`. Hinglish writes
    `kam`, `ab`.

    Trim one trailing bare 'a' on anything 3+ chars, with an explicit keep-list
    for short function words where the final vowel is real (`na`, `kya`, `ja`).
    Length alone was too blunt -- it let `aba se` through.
    """
    if itrans in _SCHWA_KEEP or len(itrans) < 3:
        return itrans
    if itrans.endswith("a") and not itrans.endswith(("aa", "ia", "ea", "ya", "va")):
        return itrans[:-1]
    return itrans


def _map_long_vowels(itrans: str) -> str:
    """ITRANS marks long vowels with CAPITALS (A=ā, I=ī, U=ū). Folding case blindly
    loses that (पनीर -> `panir`); doubling them all blindly overshoots
    (हिंदी -> `hindee`, का -> `kaa`).

    Hinglish vowel spelling is POSITIONAL, not phonemic -- which is itself the
    finding: rule-based romanization has a ceiling here, and the lexicon is what
    carries the rest.

        final    long vowel -> short   हिंदी->hindi, की->ki, डिब्बा->dibba, का->ka
        initial  ā          -> aa      आज->aaj
        medial   ī/ū        -> ee/oo   दीपक->deepak, पनीर->paneer, दूध->doodh
        medial   ā          -> a       शिवाजी->shivaji, बारह->barah
    """
    if not itrans:
        return itrans
    # Final long vowel (possibly followed by ITRANS's inherent-'a' schwa).
    itrans = re.sub(r"A(a?)$", r"a\1", itrans)
    itrans = re.sub(r"I(a?)$", r"i\1", itrans)
    itrans = re.sub(r"U(a?)$", r"u\1", itrans)
    # Word-initial ā keeps its length; medial ā does not.
    if itrans.startswith("A"):
        itrans = "aa" + itrans[1:]
    itrans = itrans.replace("A", "a")
    return itrans.replace("I", "ee").replace("U", "oo")


def _hinglish_spelling(s: str) -> str:
    """ITRANS is a Sanskrit romanization; Hinglish is a typing convention. Bridge
    the systematic gaps so output looks like a WhatsApp message, not a
    transliteration table.
    """
    # फ is `ph` in ITRANS but people type `f`: सिर्फ -> sirf, not sirph.
    s = s.replace("ph", "f")
    # ITRANS long vowels: aa/ii/uu are correct Hinglish, but `ai`/`au` digraphs
    # and doubled forms read oddly mid-word. Keep aa (aaj), collapse ii/uu.
    s = s.replace("ii", "i").replace("uu", "u")
    return s


def indic_to_roman(word: str, source: str) -> str:
    out = transliterate(word, _SCRIPT_CONST[source], ITRANS)
    # ITRANS spells anusvara `M` and candrabindu `.N`, but casual Hinglish uses a
    # homorganic nasal: हिंदी->hindi, अंदर->andar, बंद->band. `n` is right far
    # more often than `m`, and matching how people actually type is the point.
    # ORDER MATTERS. Trim the inherent schwa first, while ITRANS still distinguishes
    # it (lowercase `a`) from a real long ā (uppercase `A`). Folding case or mapping
    # vowels first makes them indistinguishable, and डिब्बा loses its ā -> `dibb`.
    out = _trim_schwa(out)
    out = _map_long_vowels(out)
    out = out.replace(".N", "n").replace("M", "n").lower()
    for src, dst in _PUNCT_MAP.items():
        out = out.replace(src, dst)
    return _hinglish_spelling(out)


def latin_to_indic(run: str, target: str) -> str:
    """ONLY for repairing intra-word script splits like `Kम` -- never whole words.

    ITRANS treats a bare consonant as consonant+virama: `k` -> `क्`. A stray
    Latin consonant emitted mid-word carries the inherent vowel, so supply it:
    `K` -> `ka` -> `क`, giving `Kम` -> `कम` rather than `क्म`.
    """
    s = run.lower()
    if s and not any(v in s for v in "aeiou"):
        s += "a"
    return transliterate(s, ITRANS, _SCRIPT_CONST[target])


def indic_to_indic(word: str, source: str, target: str) -> str:
    if source == target:
        return word
    return transliterate(word, _SCRIPT_CONST[source], _SCRIPT_CONST[target])


# ---------------------------------------------------------------------------

@dataclass
class NormalizationResult:
    text: str
    changed: bool = False
    actions: list[str] = field(default_factory=list)
    # Words we could not safely move into the requested script. Non-empty means
    # `native` mode was best-effort here -- surface it, don't bury it.
    unconverted: list[str] = field(default_factory=list)


@dataclass
class ScriptNormalizer:
    """`mode` is 'native' | 'roman' | 'auto'.

    `lexicon` maps a normalized surface form to its pinned rendering *per mode*:

        {"dung":  {"native": "ढंग",  "roman": "dhang"},
         "ढंग":   {"native": "ढंग",  "roman": "dhang"}}

    This is the shared lexicon module -- the same object as the audiobook
    pipeline's `lexicon.yaml`. It is also the ONLY sanctioned route from Latin
    into an Indic script.
    """

    mode: str = "auto"
    # Defaults to DEFAULT_LEXICON, NOT to empty. An empty lexicon silently degrades
    # to pure phonetic transliteration, which looks like it works (`में` -> `men`)
    # while losing every loanword (`जनरेट` -> `janareta`, not `generate`). Pass
    # `lexicon={}` to opt out deliberately. Assigned in __post_init__ because the
    # tables below are defined after this class.
    lexicon: dict[str, dict[str, str]] | None = None
    # Latin tokens that must never be transliterated even if listed: brand
    # names, code identifiers, English loanwords.
    protect: set[str] | None = None

    def __post_init__(self) -> None:
        if self.lexicon is None:
            self.lexicon = {self._key(k): v for k, v in DEFAULT_LEXICON.items()}
        else:
            self.lexicon = {self._key(k): v for k, v in self.lexicon.items()}
        if self.protect is None:
            self.protect = {self._key(w) for w in DEFAULT_PROTECT}

    # -- helpers ----------------------------------------------------------
    @staticmethod
    def _key(token: str) -> str:
        t = unicodedata.normalize("NFC", token)
        return "".join(c for c in t if not unicodedata.category(c).startswith("P")).lower()

    @staticmethod
    def _split_affix(token: str) -> tuple[str, str, str]:
        """Peel leading/trailing punctuation so `ढंग,` round-trips.

        Deliberately NOT `\\W`: Devanagari/Gujarati matras and virama are
        category Mn (nonspacing mark) and are not `str.isalnum()`, so `\\W`
        happily amputates them -- `से` becomes core `स` + affix `े`, which then
        romanizes to `saे`. Peel only true punctuation/symbols.
        """
        def is_affix(ch: str) -> bool:
            return unicodedata.category(ch)[0] in "PSZ"

        i, j = 0, len(token)
        while i < j and is_affix(token[i]):
            i += 1
        while j > i and is_affix(token[j - 1]):
            j -= 1
        return token[:i], token[i:j], token[j:]

    @staticmethod
    def _runs(word: str) -> list[tuple[str | None, str]]:
        """Group a word into maximal same-script runs.

        Per-character transliteration is wrong -- ITRANS is a sequence encoding,
        so `sh` must be handled as one unit, not `s` then `h`.
        """
        out: list[list] = []
        for ch in word:
            s = char_script(ch)
            if out and out[-1][0] == s:
                out[-1][1] += ch
            else:
                out.append([s, ch])
        return [(s, t) for s, t in out]

    def _dominant_indic(self, text: str) -> str | None:
        counts = {k: 0 for k in _RANGES}
        for ch in text:
            s = char_script(ch)
            if s in counts:
                counts[s] += 1
        best = max(counts, key=lambda k: counts[k])
        return best if counts[best] else None

    # -- the fixes --------------------------------------------------------
    def _fix_mixed_word(self, word: str, target_indic: str, res: NormalizationResult) -> str:
        """`Kम` -> resolve to the word's own dominant script.

        Local and deterministic: pick whichever script owns more characters of
        THIS word, then move the minority characters. Latin minority chars can
        only move if the lexicon allows it.
        """
        s = scripts_in(word)
        if not (s & set(_RANGES) and "latn" in s) and len(s & set(_RANGES)) < 2:
            return word

        n_indic = sum(1 for c in word if char_script(c) in _RANGES)
        n_latin = sum(1 for c in word if char_script(c) == "latn")

        if n_indic >= n_latin:
            # Move stray Latin runs into the Indic script via ITRANS.
            rebuilt = "".join(
                latin_to_indic(t, target_indic) if s == "latn" else t
                for s, t in self._runs(word)
            )
            res.actions.append(f"mixed-word {word!r} -> {rebuilt!r} (indic-dominant)")
        else:
            rebuilt = "".join(
                indic_to_roman(t, s) if s in _RANGES else t for s, t in self._runs(word)
            )
            res.actions.append(f"mixed-word {word!r} -> {rebuilt!r} (latin-dominant)")
        res.changed = True
        return rebuilt

    # -- entry point ------------------------------------------------------
    def normalize(self, text: str, mode: str | None = None) -> NormalizationResult:
        mode = mode or self.mode
        res = NormalizationResult(text=text)
        if not text.strip():
            return res

        dominant = self._dominant_indic(text)
        target_indic = dominant or "deva"
        # If the hypothesis arrived fully romanized, `native` mode cannot be
        # honestly delivered -- Latin->Indic is destructive on everything outside
        # the lexicon, so pinning a few words just yields
        # `Shu tu Gujarati pun ढंग thi ...`: one Devanagari island in a Roman
        # sentence, which scores "consistent" while being worse than the input.
        # Refuse, and report it. The mode selector's job is then to re-decode
        # with a native-script prompt, not to patch the text after the fact.
        allow_latin_to_indic = dominant is not None
        if mode == "native" and not allow_latin_to_indic:
            res.actions.append("native requested but hypothesis is all-Latin: left romanized")

        out_words: list[str] = []

        for raw in text.split():
            pre, core, post = self._split_affix(raw)
            if not core:
                out_words.append(raw)
                continue

            # 1. lexicon pin wins over everything -- and is the only Latin->Indic path
            pinned = self.lexicon.get(self._key(core))
            crosses_into_indic = (
                pinned is not None
                and scripts_in(core) == {"latn"}
                and bool(scripts_in(pinned.get(mode, "")) & set(_RANGES))
            )
            # `protect` outranks the pin in the Latin->Indic direction only: an English
            # word the user typed/said as English stays English, even though the reverse
            # entry exists so that the model's nativized `ट्रांसक्राइब` can be recovered.
            if crosses_into_indic and self._key(core) in self.protect:
                out_words.append(raw)
                continue
            if crosses_into_indic and not allow_latin_to_indic:
                res.unconverted.append(core)
                out_words.append(raw)
                continue
            if pinned and mode in pinned:
                if pinned[mode] != core:
                    res.actions.append(f"lexicon {core!r} -> {pinned[mode]!r}")
                    res.changed = True
                out_words.append(pre + pinned[mode] + post)
                continue

            # 2. repair intra-word script mixing
            core = self._fix_mixed_word(core, target_indic, res)
            s = scripts_in(core)

            # 3. collapse a second Indic script into the dominant one (safe)
            present = s & set(_RANGES)
            if len(present) == 1:
                src = next(iter(present))
                if src != target_indic:
                    moved = indic_to_indic(core, src, target_indic)
                    res.actions.append(f"indic->indic {core!r} -> {moved!r}")
                    res.changed = True
                    core = moved
                    s = scripts_in(core)

            # 4. enforce the requested output mode
            if mode == "roman" and (s & set(_RANGES)):
                src = next(iter(s & set(_RANGES)))
                moved = indic_to_roman(core, src)
                res.actions.append(f"romanize {core!r} -> {moved!r}")
                res.changed = True
                core = moved
            elif mode == "native" and s == {"latn"}:
                # NO blind Latin->Indic. Unconverted, and reported.
                if self._key(core) not in self.protect:
                    res.unconverted.append(core)

            # Danda/double-danda are peeled as affixes, so they escape the punct
            # map inside indic_to_roman. Convert them here too, or `karo.` comes
            # back as `karo।` in roman mode.
            if mode == "roman":
                for src, dst in _PUNCT_MAP.items():
                    pre, post = pre.replace(src, dst), post.replace(src, dst)

            out_words.append(pre + core + post)

        res.text = re.sub(r"\s+", " ", " ".join(out_words)).strip()
        return res


# ---------------------------------------------------------------------------

# ⭐ The load-bearing table. Qwen3-ASR-1.7B nativizes English loanwords into
# Devanagari (जनरेट, डिलीवरी). Romanizing those phonetically yields `janaret`,
# `dilivari` -- a mangle, not the original word. Only a lookup recovers the
# English spelling, because the information that it WAS English is gone from the
# Devanagari. Measured on shujaAK/hindi-hinglish-business-asr, 2026-08-03.
#
# This is also the user-facing custom-dictionary feature: every entry a user adds
# lands here, which is why Handy's existing dictionary should back onto this table
# rather than being rebuilt.
LOANWORDS: dict[str, str] = {
    "जनरेट": "generate", "डिलीवरी": "delivery", "डेलीवरी": "delivery",
    "क्वालिटी": "quality", "पैकेट": "packet", "कंपेयर्ड": "compared",
    "कंप्लेंट": "complaint", "स्टॉक": "stock", "अवेलेबल": "available",
    "कन्फर्म": "confirm", "कनफरम": "confirm", "एड्रेस": "address",
    "चालान": "challan", "चलान": "challan", "बोतल": "bottle",
    "मीटिंग": "meeting", "ऑफिस": "office", "ईमेल": "email",
    # from live mic testing 2026-08-03 -- 1.7B nativizes these, and phonetic
    # romanization gives `ektiva` / `rikord`, so only a pin recovers them.
    "एक्टिव": "active", "रिकॉर्ड": "record", "ट्रांसक्राइब": "transcribe",
    "कोड": "code", "स्विचिंग": "switching", "इंग्लिश": "English",
    "फोन": "phone", "मोबाइल": "mobile", "लैपटॉप": "laptop",
    "पेमेंट": "payment", "ऑर्डर": "order", "कैंसल": "cancel",
    "अपडेट": "update", "रिपोर्ट": "report", "फाइल": "file",
}

DEFAULT_LEXICON: dict[str, dict[str, str]] = {
    # Loanwords are ONE-WAY: Devanagari -> English spelling in roman mode, and left as
    # the model wrote them in native mode. There is deliberately no Latin -> Devanagari
    # direction. Qwen3-ASR-1.7B preserves the code-switch (`Paneer stock में available
    # है`), and that is better than the nativized form the training references use
    # (`स्टॉक`/`अवेलेबल`) -- so nativizing English here would destroy the one behaviour
    # the product is built on. Latin loanwords therefore map to themselves in both modes.
    **{deva: {"native": deva, "roman": eng} for deva, eng in LOANWORDS.items()},
    **{eng: {"native": eng, "roman": eng} for eng in LOANWORDS.values()},
    # High-frequency function words where ITRANS and typing convention diverge.
    "में": {"native": "में", "roman": "mein"},
    "नहीं": {"native": "नहीं", "roman": "nahi"},
    "है": {"native": "है", "roman": "hai"},
    "हैं": {"native": "हैं", "roman": "hain"},
    "आज": {"native": "आज", "roman": "aaj"},
    "अभी": {"native": "अभी", "roman": "abhi"},
    # benchmark case #1 -- the lexeme that rendered two ways
    "ढंग": {"native": "ढंग", "roman": "dhang"},
    "dung": {"native": "ढंग", "roman": "dhang"},
    "dhang": {"native": "ढंग", "roman": "dhang"},
    "कम": {"native": "कम", "roman": "kam"},
    "kam": {"native": "कम", "roman": "kam"},
}

# English/tech tokens that must survive `native` mode untouched.
DEFAULT_PROTECT = {"transcribe", "gujarati", "hindi", "handy", "wispr", "claude"}


if __name__ == "__main__":
    n = ScriptNormalizer(lexicon=DEFAULT_LEXICON, protect=DEFAULT_PROTECT)
    cases = [
        ("Kम से कम हिंदी तो ढंग से transcribe कर ले.", "native"),
        ("Kम से कम हिंदी तो ढंग से transcribe कर ले.", "roman"),
        ("Shu tu Gujarati pun dung thi transcribe karisaksa.", "roman"),
        ("નમસ્તે और कम से कम", "native"),  # two Indic scripts in one utterance
    ]
    for text, mode in cases:
        r = n.normalize(text, mode)
        print(f"\nmode={mode}\n  in : {text}\n  out: {r.text}")
        for a in r.actions:
            print(f"       · {a}")
        if r.unconverted:
            print(f"       ! unconverted (best-effort): {r.unconverted}")
