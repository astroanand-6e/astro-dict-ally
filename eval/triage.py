#!/usr/bin/env python3
"""Triage of real dictation recordings into an eval-set candidate pool.
READ-ONLY on user data: DB opened via file:...?mode=ro, WAVs read via header only.
"""
import sqlite3, os, re, wave, csv, json, unicodedata, datetime, sys, collections

DATA = os.path.expanduser("~/Library/Application Support/com.anand.astro")
REC  = os.path.join(DATA, "recordings")
DB   = os.path.join(DATA, "history.db")
OUT  = sys.argv[1] if len(sys.argv) > 1 else "."

# ---------- 1. load DB rows (read-only URI) ----------
con = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
rows = con.execute("select id,file_name,timestamp,title,transcription_text,post_processed_text,"
                   "post_process_requested,saved from transcription_history order by id").fetchall()
con.close()
by_file = {r[1]: r for r in rows}

# ---------- 2. wav durations from header (no writes, no decode) ----------
files = sorted(f for f in os.listdir(REC) if f.lower().endswith(".wav"))
dur = {}
for f in files:
    try:
        with wave.open(os.path.join(REC, f), "rb") as w:
            dur[f] = w.getnframes() / float(w.getframerate())
    except Exception as e:
        dur[f] = None

# ---------- 3. lexicons ----------
# Romanised Hindi/Gujarati function words + very-high-frequency content words.
# Chosen because function words survive ASR mangling better than content words and
# are rare as standalone English tokens. Ambiguous-with-English tokens are excluded
# (e.g. "hai" ok, but "to","so","me","main","he","are","be","key","car" excluded).
HI_FUNC = set("""
hai hain tha thi the:: ho hoga hogi hona hota hoti raha rahi rahe rha rhi
nahi nahin nai nhi mat na haan haa
kar karo karna karke karta karti karte kiya kiye kia kro krna
mein mai maine mujhe mera meri mere hum humein hamara hamari
tum tumhe tumhara aap aapko aapka aapki apna apni apne
uska uski uske usko unka unki unko iska iski isko inka
kya kyu kyun kyunki kaise kaisa kaisi kahan kab kaun kitna kitni kitne
yeh yah ye woh wo vo jo joh ki ka ki:: ke se ko par pe mein
lekin magar par:: aur ya phir fir bhi hi toh tho
matlab yaani basically:: bas sirf abhi ab kal aaj parso
thoda zyada bahut bohot bhot jyada kam accha achha thik theek sahi galat
chahiye chaahiye sakta sakti sakte paye paya
dekho dekh suno sun bol bolo bola kaha kehna kehte
liye wala wali wale waala jaise jaisa waise
gaya gayi gaye jaana jana jaa jao aaya aayi aana aa raha
diya dena de do dedo lena le lo liya milta milega
banana banaya banao banta hone hokar
""".split())
GU_FUNC = set("""
chhe che chhu chhu:: nathi kem kevi kevu kai kaik shu su
tame tamne tamaru hu mane maru amne amaru
karyu karvu karva kari kare thay thayu thase
ane pan pachi have etle atle ketlu ketla
saru saru:: kharab moto nano ghanu ghana
javu jai gayo gai avu aavu aavyo
""".split())
HI_FUNC = {w for w in HI_FUNC if "::" not in w}
GU_FUNC = {w for w in GU_FUNC if "::" not in w}
DESI = HI_FUNC | GU_FUNC
# Romanised tokens that are also ordinary English words. Counting these alone
# produces false positives ("have", "do", "par"), so they only count as WEAK
# corroboration and never trigger the code-switch class on their own.
DESI_AMBIG = set("""have do the to so he ho hi me main are be par pe se no na on in at
is it as an a key car bas kam sun sat band lo le de di ka ki ke ye we pan ane ate kai
hum aa ab that jo mat cake kare ha haa che chase gay gai""".split())
# Distinctly-Gujarati markers only. GU_FUNC overlaps Hindi ("hu", "kari", "pan"),
# so the GUJARATI tag uses this tighter list to avoid mislabelling Hinglish as Gujlish.
GU_STRONG = set("""chhe che chhu nathi kem kevi kevu kevay tame tamne tamaru karyu karvu
thayu thase pachi etle atle ketlu ketla saru javu aavyo majama shu su cho chho gyo
divas jammano samaj""".split())
DESI_STRONG = (DESI | GU_STRONG) - DESI_AMBIG

TECH = set("""git github repo repos repository branch commit commits merge rebase pr prs diff
api apis sdk cli ui ux json yaml csv sql sqlite db database schema query endpoint server
python rust react typescript javascript node npm bun cargo tauri docker kubernetes
model models llm gpt claude whisper asr transcription embedding token tokens gpu cuda metal
function class async await lint eslint prettier build compile deploy backend frontend
webhook regex terminal shell bash localhost port latency cache prompt agent agents
""".split())

FILLER = set("um uh umm uhh er erm hmm mm ah aah like:: you know".split())
FILLER = {w for w in FILLER if "::" not in w}

# Whisper-family silence hallucinations / obvious misfires
MISFIRE_RE = re.compile(r"^(thanks? (you|for watching)[.!]?|you[.!]?|bye[.!]?|\[.*\]|"
                        r"subtitles? by.*|thank you\.?|okay\.?|so\.?|\.+|)$", re.I)

ENG_DICT = set()
try:
    with open("/usr/share/dict/words") as fh:
        ENG_DICT = {w.strip().lower() for w in fh if w.strip()}
except OSError:
    pass

DEV_RE = re.compile(r"[ऀ-ॿ]")
GUJ_RE = re.compile(r"[઀-૿]")
TOKEN_RE = re.compile(r"[A-Za-zऀ-ॿ઀-૿']+")
NUM_RE = re.compile(r"\d")
NUMWORD = set("""zero one two three four five six seven eight nine ten eleven twelve thirteen
fourteen fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy
eighty ninety hundred thousand million billion first second third percent""".split())

def classify(text, d):
    t = (text or "").strip()
    toks = [x.lower() for x in TOKEN_RE.findall(t)]
    n = len(toks)
    feat = {}
    feat["n_tokens"] = n
    dev = len(DEV_RE.findall(t)); guj = len(GUJ_RE.findall(t))
    feat["devanagari_chars"] = dev; feat["gujarati_chars"] = guj
    strong = [w for w in toks if w in DESI_STRONG]
    weak   = [w for w in toks if w in DESI_AMBIG and w in DESI]
    desi = strong + weak
    feat["desi_strong"] = len(strong); feat["desi_weak"] = len(weak)
    feat["desi_tokens"] = len(desi)
    feat["desi_hits"] = ",".join(sorted(set(strong))[:8])
    feat["desi_ratio"] = round(len(desi) / n, 3) if n else 0.0
    oov = [w for w in toks if ENG_DICT and w not in ENG_DICT and w not in DESI and not w.endswith("'s")]
    feat["oov_ratio"] = round(len(oov) / n, 3) if n else 0.0
    feat["tech"] = sum(1 for w in toks if w in TECH)
    feat["filler"] = sum(1 for w in toks if w in FILLER)
    rep = sum(1 for a, b in zip(toks, toks[1:]) if a == b)
    feat["immediate_repeat"] = rep
    feat["has_number"] = int(bool(NUM_RE.search(t)) or any(w in NUMWORD for w in toks))
    # proper nouns: capitalised token not sentence-initial
    words = t.split()
    feat["propnoun"] = sum(1 for i, w in enumerate(words)
                           if i > 0 and re.match(r"^[A-Z][a-z]{2,}", w))
    feat["wpm"] = round(n / (d / 60.0), 1) if d and d > 0.5 else None

    # ---- class decision (first match wins) ----
    if not t or MISFIRE_RE.match(t) or n <= 1:
        c = "unusable"
    elif d is not None and d < 0.8:
        c = "unusable"
    elif d is not None and d >= 3.0 and n <= 3:
        c = "unusable"          # long audio, near-empty hypothesis => dropped speech
    elif dev >= 3:
        c = "devanagari"
    elif guj >= 3:
        c = "gujarati_script"
    elif len(strong) >= 2 or (len(strong) == 1 and (n <= 12 or len(weak) >= 1)):
        c = "probable_code_switched"
    elif len(strong) == 1:
        c = "weak_code_switch_signal"
    else:
        c = "near_monolingual_english"
    return c, feat

# ---------- 4. join ----------
recset = set(files)
dbset  = set(by_file)
both   = sorted(recset & dbset)
orphan_audio = sorted(recset - dbset)      # wav with no history row
orphan_row   = sorted(dbset - recset)      # history row with no wav

recs = []
for f in both:
    r = by_file[f]
    d = dur.get(f)
    c, feat = classify(r[4], d)
    recs.append(dict(utt_id=f"U{r[0]:04d}", db_id=r[0], file_name=f, duration_s=round(d, 2) if d else None,
                     ts=r[2], day=datetime.datetime.fromtimestamp(r[2]).strftime("%Y-%m-%d"),
                     text=(r[4] or "").replace("\n", " ").strip(), cls=c, **feat))

# ---------- 5. report numbers ----------
rep = {}
rep["wav_files"] = len(files)
rep["db_rows"] = len(rows)
rep["joined"] = len(both)
rep["orphan_audio"] = orphan_audio
rep["orphan_rows"] = [(by_file[f][0], f) for f in orphan_row]
rep["unreadable_wav"] = [f for f, v in dur.items() if v is None]
rep["classes"] = collections.Counter(r["cls"] for r in recs)
tot = sum(r["duration_s"] or 0 for r in recs)
rep["total_audio_s"] = round(tot, 1)
BINS = [(0,1),(1,2),(2,3),(3,5),(5,10),(10,20),(20,30),(30,60),(60,1e9)]
hist = collections.Counter()
for r in recs:
    d = r["duration_s"] or 0
    for lo, hi in BINS:
        if lo <= d < hi: hist[f"{lo}-{hi if hi<1e9 else '+'}s"] += 1; break
rep["duration_hist"] = hist
rep["dur_by_class"] = {c: round(sum(r["duration_s"] or 0 for r in recs if r["cls"]==c)/60,1)
                       for c in rep["classes"]}
rep["days"] = collections.Counter(r["day"] for r in recs)

# Devanagari evidence: speech-rate of hypotheses. A silently-romanising/dropping ASR
# shows up as abnormally LOW words-per-minute on long clips.
wpms = sorted(r["wpm"] for r in recs if r["wpm"])
rep["wpm_median"] = wpms[len(wpms)//2] if wpms else None
rep["wpm_p10"] = wpms[int(len(wpms)*0.10)] if wpms else None
rep["low_wpm_long"] = [(r["utt_id"], r["duration_s"], r["wpm"], r["text"][:70])
                       for r in recs if r["wpm"] and r["wpm"] < 60 and (r["duration_s"] or 0) > 5][:25]
rep["oov_high"] = [(r["utt_id"], r["oov_ratio"], r["duration_s"], r["text"][:80])
                   for r in sorted(recs, key=lambda x: -x["oov_ratio"])[:20]]
rep["desi_dist"] = collections.Counter(min(r["desi_strong"], 6) for r in recs)
dev_rows = [r for r in recs if r["cls"] in ("devanagari","gujarati_script")]
rep["dev_rows"] = [(r["utt_id"], r["day"], r["duration_s"], r["wpm"], r["text"][:100]) for r in dev_rows]
rep["dev_days"] = sorted({r["day"] for r in dev_rows})
# per-day desi density -> did behaviour change over time?
dd = collections.defaultdict(lambda: [0,0])
for r in recs:
    dd[r["day"]][0] += 1
    if r["cls"] in ("probable_code_switched","devanagari","gujarati_script"): dd[r["day"]][1] += 1
rep["per_day_cs"] = {k: v for k, v in sorted(dd.items())}
os.makedirs(os.path.join(OUT, "eval"), exist_ok=True)
json.dump(rep, open(os.path.join(OUT, "eval", "triage_report.json"), "w"), indent=1, default=str)
print(json.dumps({k: v for k, v in rep.items() if k not in
                  ("per_day_cs","low_wpm_long","oov_high","days")}, indent=1, default=str)[:4000])

# ---------- 6. coverage tags + ranked shortlist ----------
def tags(r):
    t = set()
    txt, low = r["text"], r["text"].lower()
    toks = [x.lower() for x in TOKEN_RE.findall(txt)]
    if r["cls"] in ("probable_code_switched", "devanagari", "gujarati_script"): t.add("SWITCH")
    if r["cls"] == "devanagari": t.add("DEVANAGARI")
    if any(w in GU_STRONG for w in toks): t.add("GUJARATI")
    if r["immediate_repeat"] or r["filler"] or re.search(r"\b(\w+)\b[ ,]+\1\b", low) \
       or re.search(r"\b(i mean|sorry|no no|actually|wait)\b", low): t.add("ARTIFACT")
    if r["tech"]: t.add("TECH")
    if r["propnoun"]: t.add("PROPNOUN")
    if r["has_number"]: t.add("NUMBER")
    d = r["duration_s"] or 0
    if d >= 10: t.add("LONG")
    if d < 2: t.add("SHORT")
    if r["cls"] == "near_monolingual_english": t.add("ENGLISH")
    if r["tech"] and "SWITCH" in t: t.add("TECH_IN_HI_FRAME")
    return t

for r in recs:
    r["tags"] = tags(r)

usable = [r for r in recs if r["cls"] != "unusable"]
norm = lambda s: re.sub(r"[^a-z\u0900-\u0d7f ]", "", s.lower()).strip()
seen, dedup = set(), []
for r in sorted(usable, key=lambda x: x["db_id"]):
    k = norm(r["text"])[:60]
    if k in seen: r["dup"] = 1; continue
    seen.add(k); r["dup"] = 0; dedup.append(r)

W = {"SWITCH":3.0,"DEVANAGARI":2.5,"GUJARATI":2.0,"TECH_IN_HI_FRAME":1.5,"ARTIFACT":1.2,
     "TECH":0.6,"PROPNOUN":0.5,"NUMBER":0.5,"LONG":0.4,"SHORT":0.1,"ENGLISH":0.0}
def base(r):
    s = sum(W[t] for t in r["tags"])
    d = r["duration_s"] or 0
    if 2.0 <= d <= 20.0: s += 0.5          # usable dictation length
    if r["n_tokens"] >= 6: s += 0.3
    return s

tierA = sorted([r for r in dedup if "SWITCH" in r["tags"]], key=lambda r: -base(r))
poolB = [r for r in dedup if "SWITCH" not in r["tags"]]
# greedy set-cover over (tag, duration-bin, day) so English picks buy new coverage
TARGET = 150
need = TARGET - len(tierA)
cov = collections.Counter()
for r in tierA:
    for t in r["tags"]: cov[t] += 1
    cov["day:" + r["day"]] += 1
def dbin(r):
    d = r["duration_s"] or 0
    for lo, hi in BINS:
        if lo <= d < hi: return f"dur:{lo}"
    return "dur:?"
tierB = []
while len(tierB) < need and poolB:
    best, bs = None, -1e9
    for r in poolB:
        keys = list(r["tags"]) + [dbin(r), "day:" + r["day"]]
        gain = sum(1.0 / (1 + cov[k]) for k in keys)
        s = base(r) * 0.3 + gain
        if s > bs: bs, best = s, r
    poolB.remove(best); tierB.append(best)
    for k in list(best["tags"]) + [dbin(best), "day:" + best["day"]]: cov[k] += 1

short = tierA + tierB
for i, r in enumerate(short, 1):
    r["rank"] = i
    why = []
    if "DEVANAGARI" in r["tags"]: why.append("Devanagari output (script-convention probe)")
    if "GUJARATI" in r["tags"]: why.append("Gujlish")
    elif "SWITCH" in r["tags"]: why.append("intra-sentential code-switch")
    if "TECH_IN_HI_FRAME" in r["tags"]: why.append("English tech term in Hindi frame")
    elif "TECH" in r["tags"]: why.append("tech/code terms")
    if "ARTIFACT" in r["tags"]: why.append("dictation artifact (repeat/filler/self-correction)")
    if "PROPNOUN" in r["tags"]: why.append("proper nouns")
    if "NUMBER" in r["tags"]: why.append("numbers")
    if "LONG" in r["tags"]: why.append("long multi-clause")
    if "SHORT" in r["tags"]: why.append("short command/query register")
    if not why: why.append("English regression check")
    r["why"] = "; ".join(why)

os.makedirs(os.path.join(OUT, "eval"), exist_ok=True)
with open(os.path.join(OUT, "eval", "candidates.csv"), "w", newline="") as fh:
    w = csv.writer(fh)
    w.writerow(["utt_id","file_name","day","duration_s","hypothesis_text","class","tags",
                "rank","why","n_tokens","desi_strong","desi_hits","wpm","duplicate_of_earlier"])
    for r in sorted(recs, key=lambda x: (x.get("rank", 10**6), x["db_id"])):
        w.writerow([r["utt_id"], r["file_name"], r["day"], r["duration_s"], r["text"], r["cls"],
                    "|".join(sorted(r.get("tags", ()))), r.get("rank", ""), r.get("why", ""),
                    r["n_tokens"], r["desi_strong"], r["desi_hits"], r["wpm"], r.get("dup", "")])

rep["shortlist_n"] = len(short)
rep["tierA_n"] = len(tierA); rep["tierB_n"] = len(tierB)
rep["dupes"] = sum(1 for r in usable if r.get("dup"))
rep["tag_counts_all"] = collections.Counter(t for r in recs for t in r.get("tags", ()))
rep["tag_counts_short"] = collections.Counter(t for r in short for t in r["tags"])
rep["short_minutes"] = round(sum(r["duration_s"] or 0 for r in short) / 60, 1)
json.dump(rep, open(os.path.join(OUT, "eval", "triage_report.json"), "w"), indent=1, default=str)
print("\nSHORTLIST", len(short), "tierA", len(tierA), "tierB", len(tierB),
      "minutes", rep["short_minutes"], "dupes", rep["dupes"])
print("tags(all):", dict(rep["tag_counts_all"]))
print("tags(shortlist):", dict(rep["tag_counts_short"]))
