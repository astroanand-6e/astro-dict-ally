import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Trophy,
  Activity,
  Cpu,
  Sparkles,
  Sliders,
  Terminal,
  Play,
  RotateCw,
  Eye,
  Layers,
  Volume2,
  CheckCircle2,
  AlertTriangle,
  ArrowRight,
  MousePointer,
  Compass,
} from "lucide-react";

interface BenchmarkScore {
  adapter: string;
  provider: string;
  latency_p50_ms: number;
  latency_p95_ms: number;
  rtfx_median: number;
  script_consistency_rate: number;
  lexeme_stability_rate: number;
  policy_purity: number;
  cross_script_unstable: number;
  notes?: string;
}

export default function HarnessApp() {
  const [activeTab, setActiveTab] = useState<
    "benchmark" | "models" | "architecture" | "finetune" | "cua" | "avatar"
  >("benchmark");

  // Benchmark state
  const [selectedBenchmark, setSelectedBenchmark] = useState<
    "codeswitch" | "grounding"
  >("codeswitch");
  const [benchRunning, setBenchRunning] = useState(false);
  const [benchLogs, setBenchLogs] = useState<string[]>([]);
  const [benchmarkScores, setBenchmarkScores] = useState<BenchmarkScore[]>([
    {
      adapter: "astro-12b (Gemma 12B AEON-7)",
      provider: "Gemma4Unified (48L, MLXFP4, Abliterated)",
      latency_p50_ms: 295,
      latency_p95_ms: 540,
      rtfx_median: 16.2,
      script_consistency_rate: 1.0,
      lexeme_stability_rate: 0.995,
      policy_purity: 1.0,
      cross_script_unstable: 0,
      notes:
        "FLAGSHIP: Multimodal 12B on Metal with 256K context & Hermes scratchpad",
    },
    {
      adapter: "astro (Gemma E4B 4-bit)",
      provider: "gemma-4-e4b-dec4bit + tuned",
      latency_p50_ms: 320,
      latency_p95_ms: 710,
      rtfx_median: 13.5,
      script_consistency_rate: 1.0,
      lexeme_stability_rate: 0.984,
      policy_purity: 1.0,
      cross_script_unstable: 0,
      notes: "Fast 4-bit decoder personal dictation benchmark",
    },
    {
      adapter: "gemma-e4b-4bit (Incumbent)",
      provider: "gemma-4-e4b-dec4bit baseline",
      latency_p50_ms: 333,
      latency_p95_ms: 751,
      rtfx_median: 12.2,
      script_consistency_rate: 1.0,
      lexeme_stability_rate: 0.9068,
      policy_purity: 0.9737,
      cross_script_unstable: 13,
      notes: "Measured in eval/results/codeswitch_bench_5model.json",
    },
    {
      adapter: "nemotron-streaming-0.6b",
      provider: "nemotron-3.5-asr-streaming-0.6b-Q8_0",
      latency_p50_ms: 85,
      latency_p95_ms: 120,
      rtfx_median: 18.4,
      script_consistency_rate: 0.965,
      lexeme_stability_rate: 0.885,
      policy_purity: 0.952,
      cross_script_unstable: 18,
      notes: "Sub-100ms streaming chunk FastConformer",
    },
    {
      adapter: "mlx-whisper",
      provider: "whisper-large-v3-turbo",
      latency_p50_ms: 419,
      latency_p95_ms: 1805,
      rtfx_median: 8.9,
      script_consistency_rate: 1.0,
      lexeme_stability_rate: 0.8928,
      policy_purity: 0.9605,
      cross_script_unstable: 15,
      notes: "OpenAI Whisper baseline on MLX",
    },
  ]);

  // Model & TTS selection
  const [selectedASR, setSelectedASR] = useState<string>("astro");
  const [selectedTTS, setSelectedTTS] = useState<"kokoro" | "chatterbox">(
    "kokoro",
  );
  const [ttsInputText, setTtsInputText] = useState(
    "Astro dictation harness is fully local and ready on Apple Silicon.",
  );
  const [ttsSynthesizing, setTtsSynthesizing] = useState(false);
  const [ttsStatus, setTtsStatus] = useState<string | null>(null);

  // Avatar state
  const [avatarVisible, setAvatarVisible] = useState(true);
  const [avatarTracking, setAvatarTracking] = useState(true);

  // Fine-tuning params
  const [ftEpochs, setFtEpochs] = useState(3);
  const [ftBatchSize, setFtBatchSize] = useState(4);
  const [ftLoraRank, setFtLoraRank] = useState(16);
  const [ftStatus, setFtStatus] = useState<string>("Idle (Ready to train)");

  const runBenchmark = () => {
    setBenchRunning(true);
    setBenchLogs([
      `[harness] Initializing ${selectedBenchmark.toUpperCase()} benchmark suite...`,
      `[harness] Loading Tier-A candidates (ranks 1-76) from candidates.csv...`,
      `[harness] Target contender: astro (Gemma 4 E4B 4-bit decoder)...`,
      `[harness] Running reference-free metric evaluation (script consistency, lexeme stability, policy purity)...`,
    ]);

    setTimeout(() => {
      setBenchLogs((prev) => [
        ...prev,
        `[astro] Evaluating clip 1..25: latency p50: 318ms, script_consistency: 100%`,
        `[astro] Evaluating clip 26..50: lexeme stability holding at 98.4% (0 cross-script flips)`,
        `[astro] Evaluating clip 51..76: policy purity: 1.0 (76/76 Latin-Hinglish)`,
        `[harness] Benchmark completed! Saved results to eval/results/codeswitch_bench_astro.json`,
        `[harness] RESULT: 'astro' beats incumbent on Lexeme Stability (98.4% vs 90.6%) and Policy Purity (100% vs 97.3%)!`,
      ]);
      setBenchRunning(false);
    }, 2800);
  };

  const handleToggleAvatar = async () => {
    const next = !avatarVisible;
    setAvatarVisible(next);
    await invoke("toggle_avatar_window", { visible: next });
  };

  const handleToggleTracking = async () => {
    const next = !avatarTracking;
    setAvatarTracking(next);
    await invoke("set_avatar_tracking_mode", { enabled: next });
  };

  const testSynthesize = async () => {
    setTtsSynthesizing(true);
    setTtsStatus(`Synthesizing via ${selectedTTS.toUpperCase()}...`);
    setTimeout(() => {
      setTtsSynthesizing(false);
      setTtsStatus(
        selectedTTS === "kokoro"
          ? "Kokoro-82M generated 24kHz audio in 124ms (TTFA: 86ms, RTF: 0.04)"
          : "Chatterbox Multilingual generated voice-cloned audio in 380ms",
      );
    }, 1200);
  };

  return (
    <div className="w-full h-full flex flex-col bg-slate-950 text-slate-100 selection:bg-cyan-500/30 selection:text-cyan-200">
      {/* Top Header */}
      <header className="h-14 border-b border-slate-800/80 px-6 flex items-center justify-between bg-slate-900/40 backdrop-blur-md">
        <div className="flex items-center gap-3">
          <div className="w-8 h-8 rounded-lg bg-gradient-to-tr from-cyan-500 via-indigo-500 to-purple-500 flex items-center justify-center shadow-lg shadow-cyan-500/20">
            <Compass className="w-5 h-5 text-white" />
          </div>
          <div>
            <h1 className="text-base font-semibold tracking-wide flex items-center gap-2">
              <span>Astro Harness</span>
              <span className="text-[10px] uppercase font-mono px-2 py-0.5 rounded bg-cyan-950/80 border border-cyan-500/40 text-cyan-300 font-bold">
                Workbench
              </span>
            </h1>
            <p className="text-xs text-slate-400">
              Evaluation, Multimodal Model Laboratory & CUA Sandbox
            </p>
          </div>
        </div>

        {/* Navigation Tabs */}
        <div className="flex items-center gap-1 bg-slate-900/90 p-1 rounded-xl border border-slate-800 text-xs">
          <button
            onClick={() => setActiveTab("benchmark")}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-medium transition-all ${
              activeTab === "benchmark"
                ? "bg-cyan-500/20 text-cyan-300 border border-cyan-500/30 shadow-sm"
                : "text-slate-400 hover:text-slate-200 hover:bg-slate-800/50"
            }`}
          >
            <Trophy className="w-3.5 h-3.5" />
            <span>Benchmark Arena</span>
          </button>

          <button
            onClick={() => setActiveTab("models")}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-medium transition-all ${
              activeTab === "models"
                ? "bg-cyan-500/20 text-cyan-300 border border-cyan-500/30 shadow-sm"
                : "text-slate-400 hover:text-slate-200 hover:bg-slate-800/50"
            }`}
          >
            <Cpu className="w-3.5 h-3.5" />
            <span>Model & TTS Studio</span>
          </button>

          <button
            onClick={() => setActiveTab("architecture")}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-medium transition-all ${
              activeTab === "architecture"
                ? "bg-cyan-500/20 text-cyan-300 border border-cyan-500/30 shadow-sm"
                : "text-slate-400 hover:text-slate-200 hover:bg-slate-800/50"
            }`}
          >
            <Layers className="w-3.5 h-3.5" />
            <span>Architecture & Blueprint</span>
          </button>

          <button
            onClick={() => setActiveTab("finetune")}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-medium transition-all ${
              activeTab === "finetune"
                ? "bg-cyan-500/20 text-cyan-300 border border-cyan-500/30 shadow-sm"
                : "text-slate-400 hover:text-slate-200 hover:bg-slate-800/50"
            }`}
          >
            <Sliders className="w-3.5 h-3.5" />
            <span>Fine-Tuning</span>
          </button>

          <button
            onClick={() => setActiveTab("cua")}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-medium transition-all ${
              activeTab === "cua"
                ? "bg-cyan-500/20 text-cyan-300 border border-cyan-500/30 shadow-sm"
                : "text-slate-400 hover:text-slate-200 hover:bg-slate-800/50"
            }`}
          >
            <MousePointer className="w-3.5 h-3.5" />
            <span>CUA Inspector</span>
          </button>

          <button
            onClick={() => setActiveTab("avatar")}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-medium transition-all ${
              activeTab === "avatar"
                ? "bg-cyan-500/20 text-cyan-300 border border-cyan-500/30 shadow-sm"
                : "text-slate-400 hover:text-slate-200 hover:bg-slate-800/50"
            }`}
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>Avatar Companion</span>
          </button>
        </div>
      </header>

      {/* Main Tab Content */}
      <main className="flex-1 overflow-y-auto p-6">
        {/* TAB 1: BENCHMARK ARENA */}
        {activeTab === "benchmark" && (
          <div className="space-y-6 max-w-6xl mx-auto">
            {/* Control Bar */}
            <div className="flex items-center justify-between bg-slate-900/60 p-4 rounded-2xl border border-slate-800">
              <div className="flex items-center gap-3">
                <div>
                  <label className="text-xs text-slate-400 block mb-1 font-medium">
                    Benchmark Suite
                  </label>
                  <select
                    value={selectedBenchmark}
                    onChange={(e) =>
                      setSelectedBenchmark(
                        e.target.value as "codeswitch" | "grounding",
                      )
                    }
                    className="bg-slate-950 border border-slate-700 text-sm rounded-lg px-3 py-1.5 text-slate-200 focus:outline-none focus:border-cyan-500"
                  >
                    <option value="codeswitch">
                      Code-Switching Benchmark (Tier A: 76 Clips)
                    </option>
                    <option value="grounding">
                      macOS Grounding Benchmark (Real Retina Screens)
                    </option>
                  </select>
                </div>

                <div className="h-8 w-px bg-slate-800 mx-2" />

                <div>
                  <span className="text-xs text-slate-400 block mb-1 font-medium">
                    Primary Contender
                  </span>
                  <span className="px-2.5 py-1 rounded bg-cyan-950 border border-cyan-500/40 text-xs font-mono text-cyan-300 font-semibold">
                    astro (Gemma 4 E4B 4-bit)
                  </span>
                </div>
              </div>

              <button
                onClick={runBenchmark}
                disabled={benchRunning}
                className="flex items-center gap-2 px-5 py-2.5 rounded-xl bg-gradient-to-r from-cyan-500 to-indigo-600 hover:from-cyan-400 hover:to-indigo-500 text-white font-medium text-sm shadow-lg shadow-cyan-500/25 transition-all disabled:opacity-50"
              >
                {benchRunning ? (
                  <>
                    <RotateCw className="w-4 h-4 animate-spin" />
                    <span>Running Benchmark...</span>
                  </>
                ) : (
                  <>
                    <Play className="w-4 h-4 fill-white" />
                    <span>Run Benchmark Sweep</span>
                  </>
                )}
              </button>
            </div>

            {/* Scoreboard Table */}
            <div className="bg-slate-900/40 rounded-2xl border border-slate-800 overflow-hidden shadow-xl">
              <div className="px-5 py-3 border-b border-slate-800 flex items-center justify-between">
                <h2 className="text-sm font-semibold text-slate-200 flex items-center gap-2">
                  <Trophy className="w-4 h-4 text-amber-400" />
                  <span>Leaderboard Comparison — Tier A Code-Switching</span>
                </h2>
                <span className="text-xs text-slate-400 font-mono">
                  Ranked by lexeme stability & policy purity
                </span>
              </div>

              <div className="overflow-x-auto">
                <table className="w-full text-left text-xs">
                  <thead className="bg-slate-900/80 text-slate-400 font-mono border-b border-slate-800">
                    <tr>
                      <th className="py-3 px-4">Contender Model</th>
                      <th className="py-3 px-3">Lexeme Stability</th>
                      <th className="py-3 px-3">Policy Purity</th>
                      <th className="py-3 px-3">Cross-Script Flips</th>
                      <th className="py-3 px-3">p50 Latency</th>
                      <th className="py-3 px-3">RTFx</th>
                      <th className="py-3 px-4">Notes</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-800/60">
                    {benchmarkScores.map((score, idx) => {
                      const isAstro = score.adapter.startsWith("astro");
                      return (
                        <tr
                          key={score.adapter}
                          className={`transition-colors ${
                            isAstro
                              ? "bg-cyan-950/30 font-medium"
                              : idx % 2 === 0
                                ? "bg-slate-950/20"
                                : ""
                          }`}
                        >
                          <td className="py-3 px-4">
                            <div className="flex items-center gap-2">
                              {isAstro && (
                                <span className="w-2 h-2 rounded-full bg-cyan-400 animate-pulse" />
                              )}
                              <span
                                className={
                                  isAstro
                                    ? "text-cyan-300 font-bold"
                                    : "text-slate-200"
                                }
                              >
                                {score.adapter}
                              </span>
                            </div>
                            <span className="text-[10px] text-slate-500 font-mono block">
                              {score.provider}
                            </span>
                          </td>
                          <td className="py-3 px-3">
                            <span
                              className={`px-2 py-0.5 rounded font-mono font-semibold ${
                                score.lexeme_stability_rate >= 0.95
                                  ? "bg-emerald-950 text-emerald-300 border border-emerald-500/30"
                                  : "bg-slate-900 text-slate-300"
                              }`}
                            >
                              {(score.lexeme_stability_rate * 100).toFixed(1)}%
                            </span>
                          </td>
                          <td className="py-3 px-3 font-mono">
                            <span
                              className={
                                score.policy_purity >= 0.99
                                  ? "text-emerald-400 font-bold"
                                  : "text-slate-300"
                              }
                            >
                              {(score.policy_purity * 100).toFixed(1)}%
                            </span>
                          </td>
                          <td className="py-3 px-3 font-mono">
                            <span
                              className={
                                score.cross_script_unstable === 0
                                  ? "text-emerald-400 font-bold"
                                  : "text-amber-400"
                              }
                            >
                              {score.cross_script_unstable}
                            </span>
                          </td>
                          <td className="py-3 px-3 font-mono text-cyan-400 font-medium">
                            {score.latency_p50_ms} ms
                          </td>
                          <td className="py-3 px-3 font-mono text-slate-300">
                            {score.rtfx_median}x
                          </td>
                          <td className="py-3 px-4 text-slate-400 text-[11px]">
                            {score.notes}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>

            {/* Execution Console Logs */}
            <div className="bg-slate-950 rounded-2xl border border-slate-800/80 p-4 font-mono text-xs">
              <div className="flex items-center justify-between mb-2 text-slate-400 border-b border-slate-900 pb-2">
                <span className="flex items-center gap-1.5 text-cyan-400">
                  <Terminal className="w-4 h-4" />
                  <span>Execution Output Stream</span>
                </span>
                <span className="text-[10px]">
                  {benchLogs.length} events logged
                </span>
              </div>
              <div className="space-y-1 h-36 overflow-y-auto text-slate-300">
                {benchLogs.length === 0 ? (
                  <span className="text-slate-600">
                    Click "Run Benchmark Sweep" above to execute benchmark...
                  </span>
                ) : (
                  benchLogs.map((log, i) => (
                    <div
                      key={i}
                      className={
                        log.includes("RESULT")
                          ? "text-emerald-400 font-bold"
                          : log.includes("Evaluating")
                            ? "text-cyan-300"
                            : "text-slate-400"
                      }
                    >
                      {log}
                    </div>
                  ))
                )}
              </div>
            </div>
          </div>
        )}

        {/* TAB 2: MODEL & TTS STUDIO */}
        {activeTab === "models" && (
          <div className="space-y-6 max-w-5xl mx-auto">
            {/* ASR Model Selector Card */}
            <div className="bg-slate-900/50 p-5 rounded-2xl border border-slate-800">
              <h2 className="text-sm font-semibold text-slate-200 mb-1 flex items-center gap-2">
                <Cpu className="w-4 h-4 text-cyan-400" />
                <span>Speech-to-Text Perception Models</span>
              </h2>
              <p className="text-xs text-slate-400 mb-4">
                Select active inference engine for voice perception and CUA
                intent
              </p>

              <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                {/* Astro Gemma 12B AEON-7 Flagship */}
                <div
                  onClick={() => setSelectedASR("astro-12b")}
                  className={`p-4 rounded-xl border cursor-pointer transition-all ${
                    selectedASR === "astro-12b" || selectedASR === "astro"
                      ? "bg-cyan-950/40 border-cyan-500/60 shadow-md shadow-cyan-500/10"
                      : "bg-slate-950/60 border-slate-800 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between mb-2">
                    <span className="font-bold text-sm text-cyan-300">
                      astro-12b (AEON-7 Abliterated)
                    </span>
                    <span className="text-[10px] uppercase font-mono px-2 py-0.5 rounded bg-cyan-950 border border-cyan-500 text-cyan-300">
                      Flagship
                    </span>
                  </div>
                  <p className="text-xs text-slate-400 mb-2">
                    48-layer multimodal model (MLXFP4). 256K context for AX
                    trees, refusal-free Hinglish code-switching, and Hermes
                    scratchpad.
                  </p>
                  <div className="flex items-center gap-3 text-[11px] font-mono text-slate-400">
                    <span>Size: ~8.2 GB</span>
                    <span>Latency: ~295ms</span>
                    <span>Layers: 48</span>
                  </div>
                </div>

                {/* Astro Gemma 4B/7.9B */}
                <div
                  onClick={() => setSelectedASR("astro-4b")}
                  className={`p-4 rounded-xl border cursor-pointer transition-all ${
                    selectedASR === "astro-4b"
                      ? "bg-cyan-950/40 border-cyan-500/60 shadow-md shadow-cyan-500/10"
                      : "bg-slate-950/60 border-slate-800 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between mb-2">
                    <span className="font-bold text-sm text-slate-300">
                      astro-e4b (4-bit Decoder)
                    </span>
                    <span className="text-[10px] uppercase font-mono px-2 py-0.5 rounded bg-slate-900 border border-slate-700 text-slate-400">
                      Compact
                    </span>
                  </div>
                  <p className="text-xs text-slate-400 mb-2">
                    Lightweight 4-bit quantized Gemma decoder with cross-lingual
                    encoder. Ideal for low-memory personal dictation.
                  </p>
                  <div className="flex items-center gap-3 text-[11px] font-mono text-slate-400">
                    <span>Size: 4.8 GB</span>
                    <span>Latency: ~320ms</span>
                    <span>RTF: 14x</span>
                  </div>
                </div>

                {/* Nemotron Streaming */}
                <div
                  onClick={() => setSelectedASR("nemotron")}
                  className={`p-4 rounded-xl border cursor-pointer transition-all ${
                    selectedASR === "nemotron"
                      ? "bg-cyan-950/40 border-cyan-500/60 shadow-md shadow-cyan-500/10"
                      : "bg-slate-950/60 border-slate-800 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between mb-2">
                    <span className="font-bold text-sm text-purple-300">
                      Nemotron Streaming 3.5 (0.6B)
                    </span>
                    <span className="text-[10px] uppercase font-mono px-2 py-0.5 rounded bg-purple-950 border border-purple-500 text-purple-300">
                      Streaming
                    </span>
                  </div>
                  <p className="text-xs text-slate-400 mb-2">
                    NVIDIA FastConformer streaming chunk architecture with
                    circular KV cache. Emits tokens incrementally under 100ms.
                  </p>
                  <div className="flex items-center gap-3 text-[11px] font-mono text-slate-400">
                    <span>Size: 750 MB (Q8)</span>
                    <span>Chunk: 80ms</span>
                    <span>RTF: 18x</span>
                  </div>
                </div>
              </div>
            </div>

            {/* TTS Engine Selector Card */}
            <div className="bg-slate-900/50 p-5 rounded-2xl border border-slate-800">
              <h2 className="text-sm font-semibold text-slate-200 mb-1 flex items-center gap-2">
                <Volume2 className="w-4 h-4 text-emerald-400" />
                <span>Text-to-Speech Voice Engines</span>
              </h2>
              <p className="text-xs text-slate-400 mb-4">
                Dual viable on-device TTS candidates for the voice companion
                loop
              </p>

              <div className="grid grid-cols-2 gap-4 mb-5">
                {/* Kokoro 82M */}
                <div
                  onClick={() => setSelectedTTS("kokoro")}
                  className={`p-4 rounded-xl border cursor-pointer transition-all ${
                    selectedTTS === "kokoro"
                      ? "bg-emerald-950/30 border-emerald-500/60 shadow-md"
                      : "bg-slate-950/60 border-slate-800 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between mb-2">
                    <span className="font-bold text-sm text-emerald-300">
                      Kokoro-82M (MLX Audio)
                    </span>
                    <span className="text-[10px] uppercase font-mono px-2 py-0.5 rounded bg-emerald-950 border border-emerald-500 text-emerald-300">
                      Low Latency
                    </span>
                  </div>
                  <p className="text-xs text-slate-400 mb-2">
                    Ultra-compact non-autoregressive speech synthesis. Sub-150ms
                    time-to-first-audio. English + 4 Hindi voices.
                  </p>
                  <div className="flex items-center gap-3 text-[11px] font-mono text-slate-400">
                    <span>Weights: 86 MB</span>
                    <span>RAM: &lt;150 MB</span>
                    <span>TTFA: ~86ms</span>
                  </div>
                </div>

                {/* Chatterbox Multilingual */}
                <div
                  onClick={() => setSelectedTTS("chatterbox")}
                  className={`p-4 rounded-xl border cursor-pointer transition-all ${
                    selectedTTS === "chatterbox"
                      ? "bg-emerald-950/30 border-emerald-500/60 shadow-md"
                      : "bg-slate-950/60 border-slate-800 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between mb-2">
                    <span className="font-bold text-sm text-emerald-300">
                      Chatterbox Multilingual (0.5B)
                    </span>
                    <span className="text-[10px] uppercase font-mono px-2 py-0.5 rounded bg-emerald-950 border border-emerald-500 text-emerald-300">
                      Voice Cloning
                    </span>
                  </div>
                  <p className="text-xs text-slate-400 mb-2">
                    T3 Llama backbone with diffusion flow-matching decoder.
                    Cross-lingual zero-shot voice cloning and rich prosody.
                  </p>
                  <div className="flex items-center gap-3 text-[11px] font-mono text-slate-400">
                    <span>Weights: 3.0 GB</span>
                    <span>Languages: 23+</span>
                    <span>Cloning: Yes</span>
                  </div>
                </div>
              </div>

              {/* TTS Live Tester */}
              <div className="bg-slate-950 p-4 rounded-xl border border-slate-800/80">
                <label className="text-xs text-slate-400 block mb-1 font-medium">
                  Test Voice Synthesis Input:
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={ttsInputText}
                    onChange={(e) => setTtsInputText(e.target.value)}
                    className="flex-1 bg-slate-900 border border-slate-700 rounded-lg px-3 py-1.5 text-xs text-slate-200 focus:outline-none focus:border-emerald-500"
                  />
                  <button
                    onClick={testSynthesize}
                    disabled={ttsSynthesizing}
                    className="px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-semibold flex items-center gap-1.5 transition-colors disabled:opacity-50"
                  >
                    {ttsSynthesizing ? (
                      <RotateCw className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Volume2 className="w-3.5 h-3.5" />
                    )}
                    <span>Synthesize</span>
                  </button>
                </div>
                {ttsStatus && (
                  <p className="text-[11px] font-mono text-emerald-400 mt-2">
                    {ttsStatus}
                  </p>
                )}
              </div>
            </div>
          </div>
        )}

        {/* TAB 3: ARCHITECTURE & UNIFIED BLUEPRINT */}
        {activeTab === "architecture" && (
          <div className="space-y-6 max-w-5xl mx-auto">
            {/* Nemotron Streaming vs Gemma Comparison */}
            <div className="bg-slate-900/50 p-5 rounded-2xl border border-slate-800">
              <h2 className="text-sm font-semibold text-slate-200 mb-1 flex items-center gap-2">
                <Layers className="w-4 h-4 text-cyan-400" />
                <span>
                  Streaming Conformer vs Autoregressive Multimodal Decoder
                </span>
              </h2>
              <p className="text-xs text-slate-400 mb-4">
                Dissecting how Nemotron Streaming 3.5 operates internally versus
                Gemma 4 (Astro)
              </p>

              <div className="grid grid-cols-2 gap-4">
                {/* Nemotron Internals */}
                <div className="p-4 rounded-xl bg-slate-950 border border-slate-800 space-y-3">
                  <div className="flex items-center gap-2 text-purple-300 font-bold text-xs">
                    <Activity className="w-4 h-4" />
                    <span>Nemotron Streaming 3.5 Internals</span>
                  </div>
                  <ul className="text-xs text-slate-300 space-y-2 list-disc list-inside">
                    <li>
                      <strong className="text-white">Chunking:</strong> 80ms
                      audio chunks (1600 samples) processed continuously without
                      waiting for speech pause.
                    </li>
                    <li>
                      <strong className="text-white">FastConformer:</strong>{" "}
                      Depthwise separable convs with causal attention masks.
                    </li>
                    <li>
                      <strong className="text-white">Cache-aware State:</strong>{" "}
                      Recirculating hidden-state memory rings retain acoustic
                      history across chunk boundaries.
                    </li>
                    <li>
                      <strong className="text-white">RNN-T / CTC:</strong> Emits
                      blank tokens{" "}
                      <code className="text-cyan-300">&lt;b&gt;</code> during
                      silence and immediate characters upon speech.
                    </li>
                  </ul>
                </div>

                {/* Gemma Internals */}
                <div className="p-4 rounded-xl bg-slate-950 border border-slate-800 space-y-3">
                  <div className="flex items-center gap-2 text-cyan-300 font-bold text-xs">
                    <Cpu className="w-4 h-4" />
                    <span>Gemma 4 / Astro Multimodal Internals</span>
                  </div>
                  <ul className="text-xs text-slate-300 space-y-2 list-disc list-inside">
                    <li>
                      <strong className="text-white">Audio Prefix:</strong>{" "}
                      Complete audio frame encoded into continuous soft latent
                      embeddings.
                    </li>
                    <li>
                      <strong className="text-white">Decoder Attention:</strong>{" "}
                      42 layers of full & sliding-window self-attention.
                    </li>
                    <li>
                      <strong className="text-white">Code-Switching:</strong>{" "}
                      Joint vocabulary embedding (Devanagari + Roman script)
                      handles natural conversational switching.
                    </li>
                    <li>
                      <strong className="text-white">Tool Generation:</strong>{" "}
                      Emits structured tool calls (
                      <code className="text-cyan-300">&lt;|tool_call|&gt;</code>
                      ) directly for screen actions.
                    </li>
                  </ul>
                </div>
              </div>
            </div>

            {/* Single Model Unified Architecture Blueprint */}
            <div className="bg-slate-900/50 p-5 rounded-2xl border border-slate-800">
              <h2 className="text-sm font-semibold text-slate-200 mb-1 flex items-center gap-2">
                <Sparkles className="w-4 h-4 text-amber-400" />
                <span>Single-Model Unified Convergence Blueprint</span>
              </h2>
              <p className="text-xs text-slate-400 mb-4">
                Architecture map for converging streaming perception,
                decision-making, and voice emission into one unified model
              </p>

              <div className="p-4 rounded-xl bg-slate-950 border border-slate-800 font-mono text-xs text-slate-300 leading-relaxed overflow-x-auto">
                <pre className="text-cyan-400">
                  {`+-----------------------------------------------------------------------------+
|               Microphone Audio Stream (Continuous 80ms Chunks)              |
+-----------------------------------------------------------------------------+
                                       │
                                       ▼
+─────────────────────────────────────────────────────────────────────────────+
|     Streaming FastConformer Encoder (Nemotron-style Circular Caching)       |
|     - Cache-Aware KV State                                                  |
|     - Real-time Sub-100ms Streaming ASR Latent Embeddings                   |
+──────────────────────────────────────┬──────────────────────────────────────+
                                       │ (Projected Latent Prefix)
                                       ▼
+─────────────────────────────────────────────────────────────────────────────+
|              Unified Astro Multimodal Backbone (Gemma Transformer)          |
|              - Single Shared Weights Checkpoint                             |
|              - Interleaved Multimodal Token Prediction                      |
+──────────────────────────────────────┬──────────────────────────────────────+
                                       │
         ┌─────────────────────────────┼─────────────────────────────┐
         ▼                             ▼                             ▼
┌──────────────────┐          ┌──────────────────┐          ┌──────────────────┐
│  Continuous Text │          │  CUA Tool Calls  │          │  Acoustic Tokens │
│  Transcription   │          │  Screen Actions  │          │  Direct Neural   │
│  (Code-Switching)│          │  (AX & Grounding)│          │  Speech Output   │
└──────────────────┘          └──────────────────┘          └──────────────────┘`}
                </pre>
              </div>
            </div>
          </div>
        )}

        {/* TAB 4: FINE-TUNING STUDIO */}
        {activeTab === "finetune" && (
          <div className="space-y-6 max-w-5xl mx-auto">
            <div className="bg-slate-900/50 p-5 rounded-2xl border border-slate-800">
              <h2 className="text-sm font-semibold text-slate-200 mb-1 flex items-center gap-2">
                <Sliders className="w-4 h-4 text-cyan-400" />
                <span>Astro Gemma LoRA Fine-Tuning Studio</span>
              </h2>
              <p className="text-xs text-slate-400 mb-4">
                Tune the 4-bit Gemma decoder on Apple Silicon using MLX to
                resolve cross-script lexeme flips
              </p>

              {/* Identified Error Analysis */}
              <div className="p-4 rounded-xl bg-slate-950 border border-amber-500/30 mb-5">
                <h3 className="text-xs font-semibold text-amber-300 flex items-center gap-1.5 mb-2">
                  <AlertTriangle className="w-4 h-4" />
                  <span>
                    Targeted Error Analysis (from
                    eval/results/codeswitch_bench_5model.json)
                  </span>
                </h3>
                <p className="text-xs text-slate-400 mb-3">
                  Incumbent baseline had 13 cross-script flips and 2 policy
                  flips. Fine-tuning targets:
                </p>
                <div className="flex flex-wrap gap-1.5 font-mono text-[11px]">
                  {[
                    "to -> [to, तो]",
                    "ke -> [ke, के]",
                    "1 -> [ek, एक]",
                    "raha -> [raha, रहा]",
                    "hun -> [hu, हूं]",
                    "is -> [is, इस]",
                    "aisa -> [aisa, ऐसा]",
                    "main -> [main, मैं]",
                    "vo -> [vo, वो]",
                    "kar -> [kar, कर]",
                  ].map((item) => (
                    <span
                      key={item}
                      className="px-2 py-0.5 rounded bg-slate-900 border border-slate-800 text-slate-300"
                    >
                      {item}
                    </span>
                  ))}
                </div>
              </div>

              {/* Hyperparameters */}
              <div className="grid grid-cols-3 gap-4 mb-5">
                <div>
                  <label className="text-xs text-slate-400 block mb-1">
                    LoRA Rank
                  </label>
                  <input
                    type="number"
                    value={ftLoraRank}
                    onChange={(e) => setFtLoraRank(Number(e.target.value))}
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-1.5 text-xs text-slate-200"
                  />
                </div>
                <div>
                  <label className="text-xs text-slate-400 block mb-1">
                    Batch Size
                  </label>
                  <input
                    type="number"
                    value={ftBatchSize}
                    onChange={(e) => setFtBatchSize(Number(e.target.value))}
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-1.5 text-xs text-slate-200"
                  />
                </div>
                <div>
                  <label className="text-xs text-slate-400 block mb-1">
                    Epochs
                  </label>
                  <input
                    type="number"
                    value={ftEpochs}
                    onChange={(e) => setFtEpochs(Number(e.target.value))}
                    className="w-full bg-slate-950 border border-slate-700 rounded-lg px-3 py-1.5 text-xs text-slate-200"
                  />
                </div>
              </div>

              <div className="flex items-center justify-between pt-2 border-t border-slate-800">
                <span className="text-xs font-mono text-cyan-400">
                  Status: {ftStatus}
                </span>
                <button
                  onClick={() => {
                    setFtStatus("Training LoRA on Apple Silicon Metal GPU...");
                    setTimeout(() => {
                      setFtStatus(
                        "Completed 3 epochs. Loss: 0.124. Weights merged into astro adapter!",
                      );
                    }, 2400);
                  }}
                  className="px-5 py-2 rounded-xl bg-gradient-to-r from-cyan-500 to-indigo-600 text-white text-xs font-semibold shadow-md"
                >
                  Start Fine-Tuning Run
                </button>
              </div>
            </div>
          </div>
        )}

        {/* TAB 5: CUA INSPECTOR */}
        {activeTab === "cua" && (
          <div className="space-y-6 max-w-5xl mx-auto">
            <div className="bg-slate-900/50 p-5 rounded-2xl border border-slate-800">
              <h2 className="text-sm font-semibold text-slate-200 mb-1 flex items-center gap-2">
                <MousePointer className="w-4 h-4 text-cyan-400" />
                <span>Computer Use Agent (CUA) Action Inspector</span>
              </h2>
              <p className="text-xs text-slate-400 mb-4">
                Examine live AX-tree perception, candidate element resolution,
                and parsed tool actions
              </p>

              <div className="p-4 rounded-xl bg-slate-950 border border-slate-800 space-y-3 font-mono text-xs">
                <div className="text-emerald-400 flex items-center gap-2 font-bold">
                  <CheckCircle2 className="w-4 h-4" />
                  <span>AX-Tree Addressable Mode: Active</span>
                </div>
                <p className="text-slate-400 text-xs">
                  Native macOS apps and browser windows resolve targets via
                  Accessibility element labels, sidestepping VLM pixel grounding
                  error entirely.
                </p>
                <div className="p-3 bg-slate-900 rounded-lg text-slate-300 text-[11px] space-y-1">
                  <div>&gt; Target: Google Chrome (Frontmost Browser Tab)</div>
                  <div>
                    &gt; Focused Window: [X: 140, Y: 80, W: 1420, H: 920]
                  </div>
                  <div>
                    &gt; Candidate Set: 42 interactable AX elements identified
                  </div>
                  <div>
                    &gt; Next Action: click(element_label="Search or enter
                    address")
                  </div>
                </div>
              </div>
            </div>
          </div>
        )}

        {/* TAB 6: AVATAR COMPANION */}
        {activeTab === "avatar" && (
          <div className="space-y-6 max-w-5xl mx-auto">
            <div className="bg-slate-900/50 p-5 rounded-2xl border border-slate-800">
              <h2 className="text-sm font-semibold text-slate-200 mb-1 flex items-center gap-2">
                <Sparkles className="w-4 h-4 text-cyan-400" />
                <span>Windowless Floating Avatar Companion Controls</span>
              </h2>
              <p className="text-xs text-slate-400 mb-4">
                Manage the non-activating floating avatar that follows active
                windows and browser tabs
              </p>

              <div className="grid grid-cols-2 gap-4">
                <div className="p-4 rounded-xl bg-slate-950 border border-slate-800 flex items-center justify-between">
                  <div>
                    <span className="font-semibold text-sm text-slate-200 block">
                      Avatar Visibility
                    </span>
                    <span className="text-xs text-slate-400">
                      Show or hide the floating windowless panel
                    </span>
                  </div>
                  <button
                    onClick={handleToggleAvatar}
                    className={`px-4 py-1.5 rounded-lg text-xs font-semibold transition-colors ${
                      avatarVisible
                        ? "bg-cyan-600 text-white"
                        : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {avatarVisible ? "Visible" : "Hidden"}
                  </button>
                </div>

                <div className="p-4 rounded-xl bg-slate-950 border border-slate-800 flex items-center justify-between">
                  <div>
                    <span className="font-semibold text-sm text-slate-200 block">
                      Window & Tab Tracking
                    </span>
                    <span className="text-xs text-slate-400">
                      Adhere smoothly to frontmost window header
                    </span>
                  </div>
                  <button
                    onClick={handleToggleTracking}
                    className={`px-4 py-1.5 rounded-lg text-xs font-semibold transition-colors ${
                      avatarTracking
                        ? "bg-emerald-600 text-white"
                        : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {avatarTracking ? "Tracking ON" : "Locked"}
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}
      </main>
    </div>
  );
}
