/* Code-switch benchmark viewer. Plain JS, no framework, no network.
 *
 * Rule enforced throughout: nothing here ranks models by accuracy, because no
 * reference transcripts exist. The tables sort on the axis the published report
 * sorts on (orthographic stability, then policy purity) and say so; the
 * explorer shows disagreement, which is a distance between models, not a
 * distance from truth.
 */
(function () {
  "use strict";

  var D = window.DATA;
  var $ = function (s, r) {
    return (r || document).querySelector(s);
  };
  var IS_FILE = location.protocol === "file:";
  if (IS_FILE) document.body.classList.add("is-file");

  function el(tag, attrs, kids) {
    var n = document.createElement(tag);
    if (attrs)
      Object.keys(attrs).forEach(function (k) {
        if (k === "class") n.className = attrs[k];
        else if (k === "text") n.textContent = attrs[k];
        else if (k === "html") n.innerHTML = attrs[k];
        else n.setAttribute(k, attrs[k]);
      });
    (kids || []).forEach(function (c) {
      if (c) n.appendChild(c);
    });
    return n;
  }
  function f(x, n) {
    return x === null || x === undefined ? "—" : Number(x).toFixed(n);
  }
  function pct(x) {
    return (x * 100).toFixed(1) + " %";
  }

  // ---------------------------------------------------------------- tabs

  var buttons = [].slice.call(document.querySelectorAll(".tabs button"));
  function show(name) {
    buttons.forEach(function (b) {
      b.classList.toggle("on", b.dataset.tab === name);
    });
    [].slice.call(document.querySelectorAll(".tab")).forEach(function (s) {
      s.classList.toggle("on", s.id === "tab-" + name);
    });
    if (location.hash !== "#" + name)
      history.replaceState(null, "", "#" + name);
  }
  buttons.forEach(function (b) {
    b.addEventListener("click", function () {
      show(b.dataset.tab);
    });
  });
  document.addEventListener("click", function (e) {
    var t = e.target.closest("[data-goto]");
    if (t) {
      e.preventDefault();
      show(t.dataset.goto);
      window.scrollTo(0, 0);
    }
  });

  // ------------------------------------------------------- model comparison

  var METRICS = [
    {
      key: "script_consistency_rate",
      name: "script_consistency_rate",
      does:
        "the share of utterances that use at most one Indic script, with no " +
        "single word mixing Latin and Indic letters (the कम defect).",
      not:
        "anything, on this corpus. It is 1.000 for all five models and zero " +
        "mixed-script words were found. The metric is saturated — a real " +
        "negative result, and a four-way-plus tie is the honest reading.",
    },
    {
      key: "n_cross_script_unstable",
      name: "cross-script unstable lexemes",
      does:
        "how many words the model spelled in two different scripts across the " +
        "corpus (to / तो). This is the only part of lexeme stability " +
        "the published report says is safe to read as evidence.",
      not:
        "which spelling is correct, or how many clips are affected. It counts " +
        "lexemes, not utterances — the incumbent's 13 all come from just " +
        "two Devanagari clips, because they landed on the commonest function words.",
    },
    {
      key: "policy_purity",
      name: "policy_purity",
      does:
        "how consistently the model sticks to one orthographic policy " +
        "(native script vs Roman) across the whole corpus. Same speaker, same " +
        "session, nothing changed between clips — so flipping is a defect.",
      not:
        "which policy is the right one. Roman Hindi and Devanagari Hindi are " +
        "both legitimate outputs; committing to neither is the problem.",
    },
    {
      key: "off_script_rate",
      name: "off_script_rate",
      does:
        "the share of clips emitted in a script that is neither Latin nor " +
        "Devanagari/Gujarati. This corpus is Hindi/Gujarati/English only, so " +
        "Japanese, Chinese, Russian or Urdu output is an unambiguous error.",
      not:
        "any other kind of error. It is the one failure identifiable with no " +
        "ground truth at all — which is exactly why it is here.",
    },
    {
      key: "no_output_rate",
      name: "no-output rate",
      does: "the share of clips where the model returned nothing.",
      not:
        "whether the silent clips were hard. Parakeet's 9.2 % is 7 clips it " +
        "declined; those 7 are in the E1 set precisely because divergence " +
        "cannot score them.",
    },
    {
      key: "latency",
      name: "latency p50 / p95, rtfx, peak RSS",
      does:
        "file-in / text-out wall time on a warmed model, and peak memory. " +
        "The dictation budget is < 400 ms at p50.",
      not:
        "the end-to-end dictation path. No VAD, no audio capture, no paste. " +
        "One machine, one run.",
    },
  ];

  function bar(m, value, max, fmt) {
    return el("div", { class: "bar" }, [
      el("span", { class: "lbl", text: m.short }),
      el("span", { class: "track" }, [
        el("i", {
          class:
            "fill" +
            (m.is_incumbent ? " inc" : "") +
            (m.artifact ? " art" : ""),
          style: "width:" + (max ? Math.max(1, (value / max) * 100) : 0) + "%",
        }),
      ]),
      el("span", { class: "val", text: fmt(value) }),
    ]);
  }

  function renderModels() {
    var s = $("#tab-models");
    var ms = D.models.slice().sort(function (a, b) {
      if (a.artifact !== b.artifact) return a.artifact ? 1 : -1;
      return (
        a.n_cross_script_unstable - b.n_cross_script_unstable ||
        b.policy_purity - a.policy_purity
      );
    });

    s.appendChild(el("h2", { text: "Five models, side by side" }));
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "Ordered the way <code>codeswitch_bench.md</code> orders them: by " +
          "cross-script lexeme instability, then policy purity — the two " +
          "numbers that discriminate at all on this corpus. <b>That order is not " +
          "an accuracy ranking.</b> It says which model is most consistent with " +
          "its own spelling conventions. A model that renders every word " +
          "identically every time and hears none of them correctly would sit at " +
          "the top of this table.",
      }),
    );

    var head = [
      "model",
      "script consist.",
      "cross-script unstable",
      "policy purity",
      "off-script",
      "no output",
      "load s",
      "p50 ms",
      "p95 ms",
      "rtfx",
      "peak RSS MB",
    ];
    var thead = el(
      "tr",
      {},
      head.map(function (h) {
        return el("th", { text: h });
      }),
    );
    var rows = ms.map(function (m) {
      var badge = m.is_incumbent
        ? el("span", { class: "badge inc", text: "INCUMBENT" })
        : m.artifact
          ? el("span", { class: "badge art", text: "ARTIFACT" })
          : null;
      var name = el("td", { class: "mname" }, [
        el("span", { text: m.short }),
        badge,
        el("span", { class: "tagline", text: m.note }),
      ]);
      function td(txt, cls) {
        return el("td", { class: "num " + (cls || ""), text: txt });
      }
      return el(
        "tr",
        {
          class:
            (m.is_incumbent ? "incumbent " : "") +
            (m.artifact ? "artifact" : ""),
        },
        [
          name,
          td(f(m.script_consistency_rate, 3) + (m.artifact ? " *" : ""), "tie"),
          td(
            m.n_cross_script_unstable +
              " / " +
              m.n_lexemes_scored +
              (m.artifact ? " *" : ""),
          ),
          td(
            f(m.policy_purity, 3) + (m.artifact ? " *" : ""),
            m.policy_purity < 0.7 ? "lo" : "",
          ),
          td(
            pct(m.off_script_rate),
            m.off_script_rate === 0
              ? "hi"
              : m.off_script_rate > 0.08
                ? "lo"
                : "",
          ),
          td(pct(m.no_output_rate), m.no_output_rate > 0 ? "lo" : "hi"),
          td(f(m.load_s, 1)),
          td(m.p50),
          td(m.p95),
          td(f(m.rtfx, 1)),
          td(m.peak_rss_mb),
        ],
      );
    });
    s.appendChild(
      el("div", { class: "tablewrap" }, [
        el("table", {}, [el("thead", {}, [thead]), el("tbody", {}, rows)]),
      ]),
    );
    s.appendChild(
      el("p", {
        class: "sub",
        style: "margin-top:10px;font-size:13px",
        html:
          "* parakeet's perfect orthography scores are an artifact: 69/76 clips " +
          "in Latin, zero Devanagari, and nothing at all on 7 clips. It is " +
          "ranked out, not first.",
      }),
    );

    s.appendChild(
      el("div", { class: "callout" }, [
        el("p", {
          html:
            "<b>The column that is not here.</b> There is no WER column, " +
            "no CER column and no accuracy column, because there is nothing to " +
            "compute one against. Scoring a model against another model's output " +
            "would produce a number that reads like accuracy and measures nothing.",
        }),
      ]),
    );

    // three visual comparisons
    s.appendChild(
      el("h3", {
        text: "Orthographic policy — does the model pick a script and keep it?",
      }),
    );
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "policy_purity. Higher is more " +
          "self-consistent. Whisper at 0.529 is close to a coin flip between " +
          "Devanagari and Roman for the same speaker in the same session.",
      }),
    );
    var b1 = el("div", { class: "bars" });
    ms.forEach(function (m) {
      b1.appendChild(
        bar(m, m.policy_purity, 1, function (v) {
          return f(v, 3);
        }),
      );
    });
    s.appendChild(b1);

    s.appendChild(
      el("h3", {
        text: "Off-script output — the one error visible with no ground truth",
      }),
    );
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "Share of clips emitted in a script " +
          "the corpus is not spoken in. Whisper produced Japanese, Russian and Urdu " +
          "on 8/76 clips. Lower is better; this is a floor, not a score.",
      }),
    );
    var maxOff =
      Math.max.apply(
        null,
        ms.map(function (m) {
          return m.off_script_rate;
        }),
      ) || 1;
    var b2 = el("div", { class: "bars" });
    ms.forEach(function (m) {
      b2.appendChild(bar(m, m.off_script_rate, maxOff, pct));
    });
    s.appendChild(b2);

    s.appendChild(el("h3", { text: "Latency and memory" }));
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "p50 latency, file-in/text-out on a " +
          "warmed model. The dictation budget is <b>400 ms</b>. These are not " +
          "end-to-end times.",
      }),
    );
    var maxP = Math.max.apply(
      null,
      ms.map(function (m) {
        return m.p95;
      }),
    );
    var b3 = el("div", { class: "bars" });
    ms.forEach(function (m) {
      b3.appendChild(
        bar(m, m.p50, maxP, function (v) {
          return v + " ms";
        }),
      );
    });
    s.appendChild(b3);
    var b4 = el("div", { class: "bars", style: "margin-top:18px" });
    var maxR = Math.max.apply(
      null,
      ms.map(function (m) {
        return m.peak_rss_mb;
      }),
    );
    ms.forEach(function (m) {
      b4.appendChild(
        bar(m, m.peak_rss_mb, maxR, function (v) {
          return v + " MB";
        }),
      );
    });
    s.appendChild(
      el("p", {
        class: "sub",
        style: "margin:18px 0 0",
        text: "Peak resident memory.",
      }),
    );
    s.appendChild(b4);

    s.appendChild(
      el("h3", { text: "What each metric does and does not measure" }),
    );
    var grid = el("div", { class: "metrics" });
    METRICS.forEach(function (m) {
      grid.appendChild(
        el("div", { class: "metric" }, [
          el("h4", { text: m.name }),
          el("p", { class: "does", text: m.does }),
          el("p", { class: "not", text: m.not }),
        ]),
      );
    });
    s.appendChild(grid);

    s.appendChild(
      el("h3", {
        text: "Does the shipping model reproduce its own stored corpus?",
      }),
    );
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "<b>Yes — " +
          pct(D.repro.norm_match_rate) +
          " after normalisation, " +
          pct(D.repro.raw_match_rate) +
          " byte-exact</b> over " +
          D.repro.n_clips +
          " clips, re-running the same weights on the same WAVs. " +
          "Zero clips diverged by more than 0.5. That makes <code>history.db</code> " +
          "safe to treat as a fixed baseline — <b>but it is still not a " +
          "reference.</b> The stored text is this same model's own earlier output; " +
          "scoring against it would manufacture exactly the fake accuracy number " +
          "this harness exists to prevent.",
      }),
    );
  }

  // -------------------------------------------------------------- explorer

  var filterState = { mode: "all", q: "" };

  function clipMatches(c) {
    if (filterState.mode === "e1" && !c.in_e1) return false;
    if (filterState.mode === "off" && !c.n_off_script) return false;
    if (filterState.mode === "empty" && !c.n_empty) return false;
    if (filterState.mode === "multi" && c.n_scripts < 3) return false;
    var q = filterState.q.trim().toLowerCase();
    if (!q) return true;
    if (c.utt_id.toLowerCase().indexOf(q) >= 0) return true;
    if (c.tags.join(" ").toLowerCase().indexOf(q) >= 0) return true;
    return c.hyps.some(function (h) {
      return (h.text || "").toLowerCase().indexOf(q) >= 0;
    });
  }

  function renderList() {
    var list = $("#cliplist");
    list.innerHTML = "";
    var shown = D.clips.filter(clipMatches);
    if (!shown.length) {
      list.appendChild(el("p", { class: "empty", text: "No clips match." }));
      return;
    }
    shown.forEach(function (c) {
      var chips = el("div", { class: "row2" });
      if (c.n_scripts >= 3)
        chips.appendChild(
          el("span", { class: "chip multi", text: c.n_scripts + " SCRIPTS" }),
        );
      if (c.n_off_script)
        chips.appendChild(
          el("span", {
            class: "chip off",
            text: c.n_off_script + " OFF-SCRIPT",
          }),
        );
      if (c.n_empty)
        chips.appendChild(
          el("span", { class: "chip empty", text: c.n_empty + " SILENT" }),
        );
      if (c.in_e1)
        chips.appendChild(el("span", { class: "chip e1", text: "E1" }));
      c.tags.slice(0, 2).forEach(function (t) {
        chips.appendChild(el("span", { class: "chip", text: t }));
      });

      var b = el(
        "button",
        { class: "clipbtn", "data-uid": c.utt_id, type: "button" },
        [
          el("div", { class: "row1" }, [
            el("span", { class: "uid", text: c.utt_id }),
            el("span", {
              class: "dv",
              text: f(c.mean_div, 3) + "  ·  " + f(c.duration_s, 1) + "s",
            }),
          ]),
          chips,
          el("div", { class: "dvbar" }, [
            el("i", { style: "width:" + c.mean_div * 100 + "%" }),
          ]),
        ],
      );
      b.addEventListener("click", function () {
        select(c.utt_id);
      });
      list.appendChild(b);
    });
    var cur = $(".clipbtn[data-uid='" + selected + "']");
    if (cur) cur.classList.add("on");
    $("#clipcount").textContent =
      shown.length + " of " + D.clips.length + " clips";
  }

  var selected = null;

  function select(uid) {
    selected = uid;
    [].slice.call(document.querySelectorAll(".clipbtn")).forEach(function (b) {
      b.classList.toggle("on", b.dataset.uid === uid);
    });
    renderDetail(
      D.clips.filter(function (c) {
        return c.utt_id === uid;
      })[0],
    );
  }

  function audioSrc(c) {
    if (!c.wav_name) return null;
    // Served over http: serve.py exposes the recordings dir read-only at /audio/.
    // Opened from file://: point straight at the absolute path. Browsers may
    // refuse that cross-directory read, which is what the afplay fallback is for.
    return IS_FILE
      ? "file://" + encodeURI(c.wav)
      : "audio/" + encodeURIComponent(c.wav_name);
  }

  function renderDetail(c) {
    var d = $("#detail");
    d.innerHTML = "";
    if (!c) {
      d.appendChild(el("p", { class: "empty", text: "Pick a clip." }));
      return;
    }

    d.appendChild(
      el("div", { class: "dhead" }, [
        el("h3", { text: c.utt_id }),
        el("span", {
          class: "dmeta",
          text:
            "divergence " +
            f(c.mean_div, 3) +
            "  ·  " +
            f(c.duration_s, 1) +
            " s" +
            "  ·  corpus rank " +
            c.rank +
            "/" +
            D.meta.n_clips +
            (c.day ? "  ·  " + c.day : ""),
        }),
      ]),
    );
    if (c.tags.length) {
      d.appendChild(
        el(
          "div",
          {
            class: "row2",
            style: "display:flex;gap:6px;margin-top:8px;flex-wrap:wrap",
          },
          c.tags.map(function (t) {
            return el("span", { class: "chip", text: t });
          }),
        ),
      );
    }

    // --- audio
    var player = el("div", { class: "player" });
    var src = audioSrc(c);
    if (src) {
      var a = el("audio", { controls: "", preload: "none", src: src });
      player.appendChild(a);
      var cmd = 'afplay "' + c.wav + '"';
      var pre = el("p", { class: "fallback" }, [el("code", { text: cmd })]);
      var btn = el("button", { class: "copy", type: "button", text: "copy" });
      btn.addEventListener("click", function () {
        if (navigator.clipboard)
          navigator.clipboard.writeText(cmd).then(function () {
            btn.textContent = "copied";
            setTimeout(function () {
              btn.textContent = "copy";
            }, 1200);
          });
      });
      pre.appendChild(btn);
      player.appendChild(pre);
      player.appendChild(
        el("p", {
          class: "filenote",
          html:
            "Opened from <code>file://</code> — your browser may block the " +
            "audio read because the WAV lives outside this folder. Run " +
            "<code>python3 eval/site/serve.py</code> for inline playback, or " +
            "paste the <code>afplay</code> line above.",
        }),
      );
    } else {
      player.appendChild(
        el("p", { class: "fallback", text: "No WAV mapped for this clip." }),
      );
    }
    d.appendChild(player);

    // --- headline for the money clip
    if (c.n_scripts >= 3) {
      var langs = {};
      c.hyps.forEach(function (h) {
        h.scripts.forEach(function (s) {
          langs[s] = 1;
        });
      });
      d.appendChild(
        el("div", { class: "callout" }, [
          el("p", {
            html:
              "<b>The models disagree about which language they heard.</b> " +
              "Five outputs, " +
              Object.keys(langs).length +
              " different scripts: " +
              Object.keys(langs).join(", ") +
              ". This is not a spelling difference " +
              "and not a word-choice difference — it is a disagreement about " +
              "what kind of speech this is.",
          }),
        ]),
      );
    }

    // --- stacked hypotheses
    d.appendChild(
      el("h3", {
        style: "margin:22px 0 2px;font-size:15px",
        text: "What each model wrote",
      }),
    );
    c.hyps.forEach(function (h) {
      var head = el("div", { class: "hhead" }, [
        el("span", { class: "hm", text: h.short }),
      ]);
      h.scripts.forEach(function (s) {
        head.appendChild(
          el("span", {
            class:
              "chip" +
              (["Latin", "Devanagari", "Gujarati"].indexOf(s) < 0
                ? " off"
                : ""),
            text: s,
          }),
        );
      });
      if (h.latency_ms)
        head.appendChild(
          el("span", { class: "chip", text: h.latency_ms + " ms" }),
        );
      if (h.off_script)
        head.appendChild(
          el("span", { class: "chip off", text: "NOT IN THIS CORPUS" }),
        );
      var txt = h.empty
        ? el("p", {
            class: "txt none",
            text: "(no output — the model returned nothing)",
          })
        : el("p", {
            class: "txt" + (h.off_script ? " off" : ""),
            text: h.text,
          });
      d.appendChild(
        el(
          "div",
          { class: "hyp" + (h.adapter === "gemma-e4b-4bit" ? " is-inc" : "") },
          [head, txt],
        ),
      );
    });

    d.appendChild(
      el("div", { class: "note" }, [
        el("p", {
          html:
            "<b>None of these is marked correct, because nobody knows which one is.</b> " +
            "Play the clip. You are the only reference that exists." +
            (c.in_e1
              ? ' This clip is in the <a href="#" data-goto="e1">27-clip E1 set</a>.'
              : ""),
        }),
      ]),
    );
  }

  function renderExplorer() {
    var s = $("#tab-disagree");
    var dv = D.divergence;

    s.appendChild(el("h2", { text: "Where the models fall apart" }));
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "<code>mean_pairwise_divergence</code> is how far the five models are " +
          "from <em>each other</em> on a clip, after normalisation folds " +
          "Devanagari to Roman so orthography is not miscounted as disagreement. " +
          "It ranks clips for human attention. <b>It does not rank models, and " +
          "there is no reference on either side of it.</b> 1.000 means no two " +
          "models produced a single token in common.",
      }),
    );

    s.appendChild(
      el("div", { class: "cols" }, [
        el("div", { class: "card" }, [
          el("h4", { text: "How much do they disagree?" }),
          (function () {
            var h = el("div", { class: "hist" });
            var max = Math.max.apply(null, dv.histogram);
            dv.histogram.forEach(function (n, i) {
              // px, not %: a percentage height on a flex-end item collapses
              h.appendChild(
                el("div", {
                  class: i >= 8 ? "hot" : "",
                  style:
                    "height:" + (max ? Math.round((n / max) * 92) : 0) + "px",
                  title:
                    (i / 10).toFixed(1) +
                    "–" +
                    ((i + 1) / 10).toFixed(1) +
                    ": " +
                    n +
                    " clips",
                }),
              );
            });
            return h;
          })(),
          el("div", { class: "histax" }, [
            el("span", { text: "0.0 identical" }),
            el("span", { text: "1.0 nothing in common" }),
          ]),
          el("p", {
            style: "margin-top:12px",
            html:
              "Mean <b>" +
              dv.mean_5 +
              "</b>, median <b>" +
              dv.median_5 +
              "</b>. <b>" +
              dv.n_ge_080_5 +
              " of " +
              D.meta.n_clips +
              "</b> clips sit at 0.80 or above with all five models scored.",
          }),
        ]),
        el("div", { class: "card" }, [
          el("h4", {
            text: "Adding the incumbent made the corpus look easier",
          }),
          el("p", {
            html:
              "With Creed's original four models, <b>" +
              dv.n_ge_080_4 +
              "</b> clips were at ≥0.80. With <code>gemma-e4b-4bit</code> added as a " +
              "fifth, that drops to <b>" +
              dv.n_ge_080_5 +
              "</b>.",
          }),
          el("p", {
            html:
              "The corpus did not get easier. A fifth model that actually " +
              "transcribes this speaker's Hindi reduced the share of model pairs that " +
              "were simply failing. Worth knowing before quoting either number: " +
              "<b>“26 of 76” is the 4-model figure, “" +
              dv.n_ge_080_5 +
              " of 76” is the 5-model one.</b>",
          }),
        ]),
        el("div", { class: "card" }, [
          el("h4", { text: "The clip that makes the point" }),
          el("p", {
            html:
              "On <code>U0677</code>, 1.8 seconds long, mean divergence " +
              "<b>1.000</b>, the five models returned Roman Hindi, Japanese, English, " +
              "and Chinese <em>twice</em> — different Chinese.",
          }),
          el("p", {
            html:
              "They do not disagree about spelling. They disagree about " +
              "which language they heard.",
          }),
          (function () {
            var b = el("button", {
              class: "copy",
              type: "button",
              style: "margin:6px 0 0",
              text: "Open U0677 →",
            });
            b.addEventListener("click", function () {
              filterState = { mode: "all", q: "" };
              $("#search").value = "";
              [].slice
                .call(document.querySelectorAll(".filters button"))
                .forEach(function (x) {
                  x.classList.toggle("on", x.dataset.mode === "all");
                });
              renderList();
              select("U0677");
              $("#detail").scrollIntoView({ block: "start" });
            });
            return b;
          })(),
        ]),
      ]),
    );

    var filters = el("div", { class: "filters" });
    [
      ["all", "All " + D.clips.length],
      ["multi", "3+ scripts"],
      ["off", "Off-script output"],
      ["empty", "A model went silent"],
      ["e1", "In the E1 27"],
    ].forEach(function (p) {
      var b = el("button", { type: "button", "data-mode": p[0], text: p[1] });
      if (p[0] === "all") b.classList.add("on");
      b.addEventListener("click", function () {
        filterState.mode = p[0];
        [].slice.call(filters.querySelectorAll("button")).forEach(function (x) {
          x.classList.toggle("on", x === b);
        });
        renderList();
      });
      filters.appendChild(b);
    });
    var search = el("input", {
      id: "search",
      type: "search",
      placeholder: "search text or clip id…",
    });
    search.addEventListener("input", function () {
      filterState.q = search.value;
      renderList();
    });
    filters.appendChild(search);
    filters.appendChild(
      el("span", {
        id: "clipcount",
        class: "chip",
        style: "align-self:center",
      }),
    );

    s.appendChild(el("div", { style: "margin-top:26px" }, [filters]));
    s.appendChild(
      el("div", { class: "explorer" }, [
        el("div", { id: "cliplist", class: "cliplist" }),
        el("div", { id: "detail", class: "detail" }),
      ]),
    );

    renderList();
    select("U0677");
  }

  // -------------------------------------------------------------------- E1

  function renderE1() {
    var s = $("#tab-e1");
    var e1 = D.e1;
    var top20 = {};
    e1.top20.forEach(function (i) {
      top20[i] = 1;
    });

    s.appendChild(
      el("h2", { text: "The 27 clips that would end the guessing" }),
    );
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "<b>" +
          e1.n +
          " clips. " +
          e1.total_s +
          " seconds of audio. About an " +
          "hour of your time.</b> That is the whole distance between this page " +
          "and a page that can say which model is more accurate.",
      }),
    );

    s.appendChild(
      el("div", { class: "cols" }, [
        el("div", { class: "card" }, [
          el("h4", { text: "Why these clips" }),
          el("p", {
            html:
              "<b>20</b> are the highest mean pairwise divergence in the " +
              "corpus — the clips where the models are furthest apart, so a human " +
              "answer resolves the most disagreement per minute spent.",
          }),
          el("p", {
            html:
              "<b>7</b> are clips divergence alone would miss: every clip " +
              "where a model produced <em>no output</em> (divergence cannot score " +
              "silence), plus the remaining Gujarati-tagged clips.",
          }),
        ]),
        el("div", { class: "card" }, [
          el("h4", { text: "The set is stable" }),
          el("p", {
            html:
              "Recomputed with 5 models and 10 pairs instead of 4 and 6, " +
              "membership is <b>24/27 the same</b>. Three clips swapped at the margin. " +
              "Kendall τ between the two clip rankings is <b>0.784</b> over all 76.",
          }),
          el("p", {
            text:
              "Which means: an hour spent on this list is not an hour " +
              "spent on the wrong 27 clips. That stability is itself the result.",
          }),
        ]),
        el("div", { class: "card" }, [
          el("h4", { text: "What filling it in unlocks" }),
          el("p", {
            text:
              "WER and CER become computable — for the first time on " +
              "this corpus, against something a human actually said.",
          }),
          el("p", {
            text:
              "“Can qwen beat the model I already run?” becomes " +
              "answerable. Today it is not: qwen is more orthographically stable, but " +
              "stability is not correctness, and adopting it would change the output " +
              "script rather than improve accuracy.",
          }),
          el("p", {
            text:
              "Every coherence number on this site gets a ground truth to " +
              "be checked against — including the possibility that the most " +
              "self-consistent model is the one mishearing the most.",
          }),
        ]),
      ]),
    );

    s.appendChild(el("h3", { text: "How to do it" }));
    s.appendChild(
      el("ol", { class: "steps" }, [
        el("li", {}, [
          el("span", {
            html: "Copy the worksheet so you never type into the generated file:",
          }),
          el("pre", {
            class: "cmd",
            text: "cp eval/e1/worksheet.md eval/e1/worksheet.pass1.md\n$EDITOR eval/e1/worksheet.pass1.md",
          }),
        ]),
        el("li", {
          html:
            "Read the normalisation cheat-sheet at the top of the worksheet " +
            "<b>before</b> the first clip. Apply the rules as you type; do not clean up " +
            "afterwards.",
        }),
        el("li", {
          html:
            "For each of the 27: play it, write what you hear on the " +
            "<code>REFERENCE:</code> line, move on. Don't go back and polish.",
        }),
        el("li", {
          html:
            "<b>Do not open <code>hypotheses.md</code> first.</b> The " +
            "worksheet is blind by design — seeing five machine guesses before you " +
            "write yours is how a reference stops being independent evidence.",
        }),
        el("li", {
          html:
            "Then <code>python3 eval/e1/to_evalset.py</code>, which refuses " +
            "the file if it breaks the rules.",
        }),
      ]),
    );
    s.appendChild(el("h3", { text: "The 27" }));
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "Amber = the top-20 by divergence. " +
          "Click any of them to hear it and see what the models wrote.",
      }),
    );
    var grid = el("div", { class: "idgrid" });
    e1.ids.forEach(function (uid) {
      var b = el("button", {
        type: "button",
        class: top20[uid] ? "top20" : "",
        text: uid,
      });
      b.addEventListener("click", function () {
        show("disagree");
        filterState = { mode: "all", q: "" };
        $("#search").value = "";
        [].slice
          .call(document.querySelectorAll(".filters button"))
          .forEach(function (x) {
            x.classList.toggle("on", x.dataset.mode === "all");
          });
        renderList();
        select(uid);
        window.scrollTo(0, 0);
      });
      grid.appendChild(b);
    });
    s.appendChild(grid);
  }

  // -------------------------------------------------------------- tracks

  function renderTracks() {
    var s = $("#tab-tracks");
    s.innerHTML = "";
    s.appendChild(el("h2", { text: "Every track we have measured" }));
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "One page for &ldquo;what models currently worked.&rdquo; ASR is " +
          "the only track with a full model-comparison view (previous tab) " +
          "&mdash; everything below is copied from the published doc for " +
          "that track, cited underneath. <b>A NO-GO reads as a NO-GO " +
          "here</b> &mdash; nothing is softened for the dashboard.",
      }),
    );
    var grid = el("div", { class: "trackgrid" });
    (D.tracks || []).forEach(function (t) {
      var body = [
        el("p", { class: "track-eyebrow", text: t.track }),
        el("h4", {}, [
          el("span", { text: t.title + "  " }),
          el("span", {
            class: "status-pill st-" + t.status,
            text: t.status_label,
          }),
        ]),
        el("p", { class: "track-verdict", text: t.verdict }),
      ];
      var ul = el("ul", { class: "track-metrics" });
      (t.metrics || []).forEach(function (m) {
        ul.appendChild(
          el("li", {}, [
            el("span", { text: m.label }),
            el("span", { text: m.value }),
          ]),
        );
      });
      body.push(ul);
      var src = "source: " + t.source_doc;
      if (t.source_raw) src += "  ·  raw: " + t.source_raw;
      body.push(el("p", { class: "track-src", text: src }));
      grid.appendChild(el("div", { class: "track-card st-" + t.status }, body));
    });
    s.appendChild(grid);
    s.appendChild(
      el("p", {
        class: "sub",
        style: "margin-top:18px;font-size:12.5px",
        html:
          "The ASR track's model table lives on its own tab because it has " +
          'per-clip evidence to browse (<a href="#" data-goto="disagree">the ' +
          "disagreement explorer</a>). The other tracks above are research " +
          "docs or single measurement passes, not full corpora with a per-item " +
          "explorer &mdash; that is a real difference in evidence depth, not a " +
          "layout choice.",
      }),
    );
  }

  // -------------------------------------------------------------- harness

  var harnessState = { runs: [], selected: null, timer: null };

  function fmtTs(iso) {
    if (!iso) return "—";
    try {
      return iso
        .replace("T", " ")
        .replace(/\.\d+Z?$/, "")
        .replace("Z", "");
    } catch (e) {
      return iso;
    }
  }

  function harnessAvailable() {
    return !IS_FILE;
  }

  function renderRunList() {
    var list = $("#runlist");
    if (!list) return;
    list.innerHTML = "";
    if (!harnessState.runs.length) {
      list.appendChild(
        el("p", {
          class: "harness-empty",
          text:
            "No harness runs yet. This panel reads eval/results/harness/ " +
            "live — a run will appear here the moment T-073's harness " +
            "starts writing one.",
        }),
      );
      return;
    }
    harnessState.runs.forEach(function (r) {
      var b = el(
        "button",
        { class: "runbtn", type: "button", "data-id": r.run_id },
        [
          el("span", { class: "rid", text: r.run_id }),
          el("span", { class: "rmeta" }, [
            el("span", { class: "run-status " + r.status, text: r.status }),
            document.createTextNode(
              "  " + (r.model || "") + "  ·  " + fmtTs(r.started_at),
            ),
          ]),
        ],
      );
      b.classList.toggle("on", r.run_id === harnessState.selected);
      b.addEventListener("click", function () {
        selectRun(r.run_id);
      });
      list.appendChild(b);
    });
  }

  function renderTranscript(detail) {
    var t = $("#transcript");
    if (!t) return;
    t.innerHTML = "";
    if (!detail) {
      t.appendChild(el("p", { class: "harness-empty", text: "Pick a run." }));
      return;
    }
    var m = detail.meta || {};
    t.appendChild(
      el("div", { class: "step" }, [
        el("div", { class: "shead" }, [
          el("span", {
            class: "run-status " + m.status,
            text: m.status || "?",
          }),
          el("span", { text: m.model || "" }),
          el("span", { text: m.task || "" }),
          el("span", {
            text:
              "steps " +
              (m.steps_used != null ? m.steps_used : "…") +
              (m.step_cap ? " / " + m.step_cap : ""),
          }),
          el("span", {
            text: m.tokens_total != null ? m.tokens_total + " tok" : "",
          }),
        ]),
        el("pre", {
          text:
            "started " +
            fmtTs(m.started_at) +
            (m.ended_at ? "  ·  ended " + fmtTs(m.ended_at) : "") +
            (m.stop_reason ? "  ·  stop: " + m.stop_reason : ""),
        }),
      ]),
    );
    (detail.steps || []).forEach(function (st) {
      var kindClass =
        "kind" +
        (["error", "retry"].indexOf(st.kind) >= 0 ? " " + st.kind : "");
      var head = el("div", { class: "shead" }, [
        el("span", { text: "#" + st.step }),
        el("span", { class: kindClass, text: st.kind }),
        el("span", { text: fmtTs(st.ts) }),
      ]);
      if (st.latency_ms != null)
        head.appendChild(el("span", { text: st.latency_ms + " ms" }));
      if (st.tokens_in != null || st.tokens_out != null) {
        head.appendChild(
          el("span", {
            text:
              "in " +
              (st.tokens_in == null ? "—" : st.tokens_in) +
              " / out " +
              (st.tokens_out == null ? "—" : st.tokens_out),
          }),
        );
      }
      var body = el("pre", { text: st.error || st.content || "" });
      t.appendChild(el("div", { class: "step" }, [head, body]));
    });
  }

  function selectRun(runId) {
    harnessState.selected = runId;
    renderRunList();
    fetchJSON("/api/harness/run/" + encodeURIComponent(runId))
      .then(function (detail) {
        if (harnessState.selected === runId) renderTranscript(detail);
      })
      .catch(function () {
        renderTranscript(null);
      });
  }

  function fetchJSON(path) {
    return fetch(path, { cache: "no-store" }).then(function (r) {
      if (!r.ok) throw new Error("http " + r.status);
      return r.json();
    });
  }

  function refreshHarness() {
    if (!harnessAvailable()) return;
    fetchJSON("/api/harness/runs")
      .then(function (runs) {
        harnessState.runs = runs;
        if (!harnessState.selected && runs.length)
          harnessState.selected = runs[0].run_id;
        renderRunList();
        if (harnessState.selected) {
          fetchJSON(
            "/api/harness/run/" + encodeURIComponent(harnessState.selected),
          )
            .then(renderTranscript)
            .catch(function () {
              renderTranscript(null);
            });
        } else {
          renderTranscript(null);
        }
      })
      .catch(function () {
        /* harness dir absent or serve.py too old — stay quiet */
      });
  }

  function renderHarness() {
    var s = $("#tab-harness");
    s.innerHTML = "";
    s.appendChild(
      el("h2", {}, [
        el("span", {
          class: "livedot " + (harnessAvailable() ? "on" : "off"),
          id: "livedot",
        }),
        document.createTextNode("Live harness runs"),
      ]),
    );
    if (!harnessAvailable()) {
      s.appendChild(
        el("p", {
          class: "sub",
          html:
            "Opened from <code>file://</code> &mdash; this panel needs " +
            "<code>python3 eval/site/serve.py</code> to read " +
            "<code>eval/results/harness/</code> and stream updates.",
        }),
      );
      return;
    }
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "Read-only view of <code>eval/results/harness/*.jsonl</code> and " +
          "<code>*.meta.json</code>, written by the LLM harness. This panel " +
          "never writes there. Updates as the harness appends &mdash; no " +
          "reload needed.",
      }),
    );
    s.appendChild(
      el("div", { class: "harness" }, [
        el("div", { id: "runlist", class: "runlist" }),
        el("div", { id: "transcript", class: "transcript" }),
      ]),
    );
    refreshHarness();
  }

  // ------------------------------------------------------------ live (SSE)

  function refreshAsrData() {
    fetchJSON("/api/data")
      .then(function (fresh) {
        window.DATA = fresh;
        D = fresh;
        $("#tab-models").innerHTML = "";
        renderModels();
        $("#tab-disagree").innerHTML = "";
        renderExplorer();
        $("#tab-tracks").innerHTML = "";
        renderTracks();
        $("#tab-e1").innerHTML = "";
        renderE1();
        $("#tab-method").innerHTML = "";
        renderMethod();
      })
      .catch(function () {
        /* degrade silently to the static snapshot */
      });
  }

  function connectLive() {
    if (IS_FILE || typeof EventSource === "undefined") return;
    var lastResults = null,
      lastHarness = null,
      es;
    try {
      es = new EventSource("/events");
    } catch (e) {
      return;
    }
    es.addEventListener("update", function (ev) {
      var v;
      try {
        v = JSON.parse(ev.data);
      } catch (e) {
        return;
      }
      if (lastResults === null) lastResults = v.results;
      if (lastHarness === null) lastHarness = v.harness;
      if (v.results !== lastResults) {
        lastResults = v.results;
        refreshAsrData();
      }
      if (v.harness !== lastHarness) {
        lastHarness = v.harness;
        refreshHarness();
      }
    });
    es.onerror = function () {
      var dot = $("#livedot");
      if (dot) {
        dot.classList.remove("on");
        dot.classList.add("off");
      }
    };
  }

  // ---------------------------------------------------------------- method

  function renderMethod() {
    var s = $("#tab-method");
    s.appendChild(el("h2", { text: "What this is, and what it is not" }));
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "<b>n = " +
          D.meta.n_clips +
          " clips, " +
          f(D.meta.total_audio_s, 1) +
          " s of audio, one speaker, one microphone, one room, 21 days.</b> " +
          D.meta.tier +
          ". Every number carries that n and that speaker. Nothing " +
          "here generalises to another voice, mic or room.",
      }),
    );

    s.appendChild(
      el("div", { class: "cols" }, [
        el("div", { class: "card" }, [
          el("h4", { text: "No accuracy claim is made anywhere" }),
          el("p", {
            text:
              "There are zero reference transcripts for this corpus. " +
              "No WER or CER appears in this site, in the benchmark driver, or in " +
              "the raw JSONL. There is nothing to compute one against.",
          }),
          el("p", {
            text:
              "Everything shown is a coherence measure: consistency with " +
              "itself, or distance from the other models. A model can be perfectly " +
              "self-consistent and consistently wrong.",
          }),
        ]),
        el("div", { class: "card" }, [
          el("h4", {
            text: "The incumbent's row is not externally reproducible",
          }),
          el("p", {
            html:
              "<code>gemma-e4b-4bit</code> is an unpublished local " +
              "quantization living only on this machine. No external reader can " +
              "reproduce it. The other four are public checkpoints and theirs are " +
              "reproducible.",
          }),
          el("p", {
            text:
              "It is worth having anyway: it measures the user's own " +
              "installed system, which is the only system whose behaviour actually " +
              "matters here.",
          }),
        ]),
        el("div", { class: "card" }, [
          el("h4", { text: "Nothing leaves this machine" }),
          el("p", {
            text:
              "This page makes no network requests. No CDN, no web fonts, " +
              "no analytics, no telemetry. It works with the wifi off.",
          }),
          el("p", {
            html:
              "Audio is streamed from <code>" +
              D.meta.recordings_dir +
              "</code> and is never copied into the repo. The corpus is the user's " +
              "own voice; it stays where it is.",
          }),
        ]),
      ]),
    );

    s.appendChild(el("h3", { text: "Where every number came from" }));
    s.appendChild(
      el("div", { class: "tablewrap" }, [
        el("table", {}, [
          el("thead", {}, [
            el("tr", {}, [
              el("th", { text: "on this page" }),
              el("th", { text: "source file" }),
            ]),
          ]),
          el(
            "tbody",
            {},
            [
              [
                "Model comparison table, metric values",
                "eval/results/codeswitch_bench_5model.json",
              ],
              [
                "Per-clip hypotheses and divergence",
                "eval/results/codeswitch_bench_5model.json &rarr; disagreement[]",
              ],
              ["Per-clip latency", "eval/results/raw/{adapter}.jsonl"],
              [
                "4-model divergence comparison",
                "eval/results/codeswitch_bench.json",
              ],
              ["Reproducibility figures", "eval/results/incumbent_repro.json"],
              [
                "The 27-clip set",
                "eval/e1/make_worksheet.py &rarr; load_shortlist(), imported not re-derived",
              ],
              ["Clip → WAV mapping, tags, day", "eval/candidates.csv"],
              [
                "Metric definitions and caveats",
                "eval/results/codeswitch_bench.md &sect;0, &sect;1, eval/NORMALISATION.md",
              ],
            ].map(function (r) {
              return el("tr", {}, [
                el("td", { text: r[0] }),
                el("td", {
                  html: "<code>" + r[1] + "</code>",
                  style: "text-align:left",
                }),
              ]);
            }),
          ),
        ]),
      ]),
    );

    s.appendChild(el("h3", { text: "Rebuild it" }));
    s.appendChild(
      el("pre", {
        class: "cmd",
        text:
          "python3 eval/site/build.py           # regenerate index.html + data.js\n" +
          "python3 eval/site/build.py --check   # verify the 27-clip set still matches E1\n" +
          "python3 eval/site/serve.py           # serve locally, with audio",
      }),
    );
    s.appendChild(
      el("p", {
        class: "sub",
        html:
          "The generator is stdlib Python and the page is plain HTML/CSS/JS. There is " +
          "no build toolchain, no package manager and no dependency to install. " +
          "Numbers in <code>eval/results/</code> are read-only to this generator — " +
          "if one of them looks wrong, it gets reported, not corrected here.",
      }),
    );
  }

  // ----------------------------------------------------------------- boot

  renderModels();
  renderExplorer();
  renderTracks();
  renderHarness();
  renderE1();
  renderMethod();
  connectLive();

  var hash = location.hash.replace("#", "");
  if (
    ["models", "disagree", "tracks", "harness", "e1", "method"].indexOf(hash) >=
    0
  )
    show(hash);
})();
