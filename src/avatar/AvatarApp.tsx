import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Sparkles,
  Pin,
  PinOff,
  Activity,
  Layers,
  X,
  Volume2,
  Cpu,
} from "lucide-react";

interface TargetWindow {
  x: number;
  y: number;
  width: number;
  height: number;
  title: string;
  app_name: string;
}

type AvatarState = "idle" | "listening" | "thinking" | "speaking" | "acting";
type PersonaId = "astro" | "yoda" | "mars" | "tag";

interface PersonaConfig {
  id: PersonaId;
  name: string;
  tagline: string;
  color: string;
  glowColor: string;
}

const PERSONAS: Record<PersonaId, PersonaConfig> = {
  astro: {
    id: "astro",
    name: "Astro",
    tagline: "Apollo Astronaut Radio Comms",
    color: "#38bdf8",
    glowColor: "rgba(56, 189, 248, 0.4)",
  },
  yoda: {
    id: "yoda",
    name: "Master Yoda",
    tagline: "Jedi Grand Master (OSV Inverted Syntax)",
    color: "#4ade80",
    glowColor: "rgba(74, 222, 128, 0.45)",
  },
  mars: {
    id: "mars",
    name: "Mars Rover",
    tagline: "Red Planet Planetary Explorer",
    color: "#fb923c",
    glowColor: "rgba(251, 146, 60, 0.4)",
  },
  tag: {
    id: "tag",
    name: "Tag",
    tagline: "Hyper-Speed Cyber Companion",
    color: "#f43f5e",
    glowColor: "rgba(244, 63, 94, 0.4)",
  },
};

export default function AvatarApp() {
  const [targetWindow, setTargetWindow] = useState<TargetWindow | null>(null);
  const [trackingEnabled, setTrackingEnabled] = useState(true);
  const [state, setState] = useState<AvatarState>("idle");
  const [persona, setPersona] = useState<PersonaId>("astro");
  const [micLevel, setMicLevel] = useState(0);
  const [showControls, setShowControls] = useState(false);
  const [activeTarget, setActiveTarget] = useState<string | null>(null);

  useEffect(() => {
    // Listen for window tracking updates
    const unlistenTarget = listen<TargetWindow>(
      "avatar://target_window",
      (event) => {
        setTargetWindow(event.payload);
      },
    );

    // Listen for mic levels when active
    const unlistenMic = listen<number[]>("mic-level", (event) => {
      if (event.payload && event.payload.length > 0) {
        const avg =
          event.payload.reduce((a, b) => a + b, 0) / event.payload.length;
        setMicLevel(Math.min(1, avg * 3.5));
        if (avg > 0.05 && state !== "speaking" && state !== "acting") {
          setState("listening");
        }
      }
    });

    // Listen for CUA or transcription status changes
    const unlistenStatus = listen<{ state: string }>(
      "recording-state",
      (event) => {
        const s = event.payload.state;
        if (s === "recording") setState("listening");
        else if (s === "transcribing" || s === "processing")
          setState("thinking");
        else if (s === "speaking") setState("speaking");
        else if (s === "acting") setState("acting");
        else setState("idle");
      },
    );

    // Listen for visual guidance targets (Clicky [POINT:] or Hermes point_element)
    const unlistenVisual = listen<{
      type: string;
      x?: number;
      y?: number;
      label?: string;
    }>("cua-visual-target", (event) => {
      const payload = event.payload;
      if (payload && payload.label) {
        setActiveTarget(payload.label);
        setState("acting");
        setTimeout(() => {
          setActiveTarget(null);
          setState("idle");
        }, 4500);
      }
    });

    return () => {
      unlistenTarget.then((f) => f());
      unlistenMic.then((f) => f());
      unlistenStatus.then((f) => f());
      unlistenVisual.then((f) => f());
    };
  }, [state]);

  const toggleTracking = async () => {
    const next = !trackingEnabled;
    setTrackingEnabled(next);
    await invoke("set_avatar_tracking_mode", { enabled: next });
  };

  const openHarness = async () => {
    await invoke("open_harness_window");
  };

  const closeAvatar = async () => {
    await invoke("toggle_avatar_window", { visible: false });
  };

  return (
    <div
      className="w-full h-full flex flex-col items-center justify-center relative p-2"
      onMouseEnter={() => setShowControls(true)}
      onMouseLeave={() => setShowControls(false)}
    >
      {/* Floating Badge showing tracked app / browser tab */}
      {targetWindow && (
        <div className="absolute top-1 max-w-[200px] px-2 py-0.5 rounded-full bg-black/65 backdrop-blur-md border border-cyan-500/30 text-[10px] text-cyan-300 font-mono truncate shadow-lg pointer-events-none flex items-center gap-1 animate-fade-in">
          <Layers className="w-2.5 h-2.5 text-cyan-400 shrink-0" />
          <span className="font-semibold text-white/90">
            {targetWindow.app_name}:
          </span>
          <span className="truncate">{targetWindow.title || "Active"}</span>
        </div>
      )}

      {/* Visual Pointing Indicator Chip */}
      {activeTarget && (
        <div className="absolute top-7 px-2.5 py-0.5 rounded-full bg-amber-950/80 backdrop-blur-md border border-amber-400/50 text-[10px] text-amber-200 font-mono shadow-lg pointer-events-none flex items-center gap-1 animate-bounce z-30">
          <Sparkles className="w-3 h-3 text-amber-400 shrink-0 animate-spin" />
          <span className="font-semibold text-white">Target:</span>
          <span className="truncate max-w-[130px]">{activeTarget}</span>
        </div>
      )}

      {/* Holographic Sentient Avatar Orb */}
      <div
        className="relative cursor-pointer select-none group flex items-center justify-center"
        onClick={openHarness}
        title="Click to open Astro Harness Workbench"
      >
        {/* Outer Glow Ring */}
        <div
          className={`absolute rounded-full filter blur-xl transition-all duration-700 ${
            state === "listening"
              ? "w-32 h-32 animate-pulse"
              : state === "thinking"
                ? "w-36 h-36 animate-spin"
                : state === "speaking"
                  ? "w-36 h-36 animate-pulse"
                  : state === "acting"
                    ? "w-32 h-32 animate-ping"
                    : "w-28 h-28 animate-pulse"
          }`}
          style={{
            backgroundColor: PERSONAS[persona].glowColor,
            transform: `scale(${1 + micLevel * 0.4})`,
          }}
        />

        {/* SVG Character Avatar Rendering */}
        <svg
          className="w-28 h-28 relative z-10 transition-transform duration-300 hover:scale-105"
          viewBox="0 0 120 120"
        >
          <defs>
            <linearGradient id="astroGrad" x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#38bdf8" />
              <stop offset="50%" stopColor="#818cf8" />
              <stop offset="100%" stopColor="#c084fc" />
            </linearGradient>
            <linearGradient id="yodaGrad" x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#86efac" />
              <stop offset="50%" stopColor="#4ade80" />
              <stop offset="100%" stopColor="#15803d" />
            </linearGradient>
            <linearGradient id="marsGrad" x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#fdba74" />
              <stop offset="50%" stopColor="#fb923c" />
              <stop offset="100%" stopColor="#c2410c" />
            </linearGradient>
            <linearGradient id="tagGrad" x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#fda4af" />
              <stop offset="50%" stopColor="#f43f5e" />
              <stop offset="100%" stopColor="#9f1239" />
            </linearGradient>
          </defs>

          {/* 1. ASTRO: Orbital Astronaut Helmet & Gyroscope */}
          {persona === "astro" && (
            <>
              <circle
                cx="60"
                cy="60"
                r="46"
                fill="none"
                stroke="url(#astroGrad)"
                strokeWidth="1.5"
                strokeDasharray="16 8 4 8"
                className="origin-center animate-[spin_8s_linear_infinite]"
                opacity="0.8"
              />
              <circle
                cx="60"
                cy="60"
                r="38"
                fill="none"
                stroke="#67e8f9"
                strokeWidth="1.2"
                strokeDasharray="28 12"
                className="origin-center animate-[spin_12s_linear_infinite_reverse]"
                opacity="0.7"
              />
              <circle
                cx="60"
                cy="60"
                r={24 + (state === "listening" ? micLevel * 10 : 0)}
                fill="url(#astroGrad)"
                className="transition-all duration-150 shadow-inner"
                opacity="0.9"
              />
              <circle cx="60" cy="60" r="11" fill="#0f172a" className="origin-center" />
              <circle
                cx={60 + (state === "listening" ? (micLevel - 0.5) * 6 : 0)}
                cy={60}
                r="5"
                fill={
                  state === "thinking"
                    ? "#c084fc"
                    : state === "speaking"
                      ? "#34d399"
                      : state === "acting"
                        ? "#fbbf24"
                        : "#38bdf8"
                }
                className="animate-pulse"
              />
            </>
          )}

          {/* 2. YODA: Open-Pets Style Jedi Master */}
          {persona === "yoda" && (
            <g className="origin-center">
              {/* Left Pointy Ear (twitching with micLevel) */}
              <polygon
                points={`28,52 6,${48 - micLevel * 14} 28,66`}
                fill="url(#yodaGrad)"
                stroke="#166534"
                strokeWidth="1"
              />
              {/* Right Pointy Ear (twitching with micLevel) */}
              <polygon
                points={`92,52 114,${48 - micLevel * 14} 92,66`}
                fill="url(#yodaGrad)"
                stroke="#166534"
                strokeWidth="1"
              />
              {/* Head */}
              <ellipse
                cx="60"
                cy="58"
                rx={28 + (state === "listening" ? micLevel * 4 : 0)}
                ry="24"
                fill="url(#yodaGrad)"
                stroke="#166534"
                strokeWidth="1.5"
              />
              {/* Brown Jedi Robe Collar */}
              <path d="M 40 76 Q 60 92 80 76 L 75 96 L 45 96 Z" fill="#78350f" opacity="0.9" />
              {/* Wrinkle Lines */}
              <path d="M 52 44 Q 60 41 68 44" stroke="#14532d" strokeWidth="1.2" fill="none" />
              <path d="M 50 48 Q 60 46 70 48" stroke="#14532d" strokeWidth="1.2" fill="none" />
              {/* Large Expressive Eyes */}
              <ellipse cx="49" cy="56" rx="4.5" ry="3.5" fill="#1e293b" />
              <circle cx="50" cy="55" r="1.5" fill="#f8fafc" />
              <ellipse cx="71" cy="56" rx="4.5" ry="3.5" fill="#1e293b" />
              <circle cx="72" cy="55" r="1.5" fill="#f8fafc" />
              {/* Gentle Mouth */}
              <path
                d={state === "speaking" ? "M 54 66 Q 60 72 66 66" : "M 55 67 Q 60 69 65 67"}
                stroke="#14532d"
                strokeWidth="1.5"
                fill="none"
              />
            </g>
          )}

          {/* 3. MARS: Red Planet Explorer Rover */}
          {persona === "mars" && (
            <g className="origin-center">
              {/* Solar Array Wings */}
              <rect x="20" y="55" width="16" height="10" rx="2" fill="#1e293b" stroke="#fb923c" strokeWidth="1" />
              <rect x="84" y="55" width="16" height="10" rx="2" fill="#1e293b" stroke="#fb923c" strokeWidth="1" />
              {/* Chassis Head */}
              <rect x="36" y="40" width="48" height="40" rx="8" fill="url(#marsGrad)" stroke="#7c2d12" strokeWidth="1.5" />
              {/* Mast Camera Sensor Lens */}
              <circle cx="60" cy="32" r="7" fill="#0f172a" stroke="#fb923c" strokeWidth="1.5" />
              <circle cx="60" cy="32" r="3" fill="#38bdf8" className={state === "thinking" ? "animate-ping" : ""} />
              {/* Dual Stereo Nav Cams */}
              <circle cx="48" cy="56" r="6" fill="#0f172a" stroke="#fed7aa" strokeWidth="1.2" />
              <circle cx="48" cy="56" r="3" fill={state === "acting" ? "#ef4444" : "#22c55e"} />
              <circle cx="72" cy="56" r="6" fill="#0f172a" stroke="#fed7aa" strokeWidth="1.2" />
              <circle cx="72" cy="56" r="3" fill={state === "acting" ? "#ef4444" : "#22c55e"} />
              {/* Antenna Telemetry Mast */}
              <line x1="60" y1="32" x2="60" y2="18" stroke="#fdba74" strokeWidth="2" />
              <circle cx="60" cy="16" r="2.5" fill="#f97316" className="animate-pulse" />
            </g>
          )}

          {/* 4. TAG: Cyber Action Companion */}
          {persona === "tag" && (
            <g className="origin-center">
              {/* Speed Chevron Fins */}
              <polygon points="30,35 60,15 90,35 60,25" fill="url(#tagGrad)" opacity="0.85" />
              <polygon points="26,60 60,40 94,60 60,78" fill="url(#tagGrad)" stroke="#881337" strokeWidth="1.5" />
              {/* Core Pulse Prism */}
              <circle cx="60" cy="58" r={16 + micLevel * 8} fill="#0f172a" stroke="#fb7185" strokeWidth="2" />
              <polygon
                points="60,49 67,61 53,61"
                fill="#f43f5e"
                className={state === "acting" ? "animate-spin" : "animate-pulse"}
              />
            </g>
          )}

          {/* Audio Waveform Ripples */}
          {state === "listening" && (
            <>
              <line
                x1="32"
                y1={60 - micLevel * 16}
                x2="32"
                y2={60 + micLevel * 16}
                stroke={PERSONAS[persona].color}
                strokeWidth="2"
                strokeLinecap="round"
              />
              <line
                x1="88"
                y1={60 - micLevel * 16}
                x2="88"
                y2={60 + micLevel * 16}
                stroke={PERSONAS[persona].color}
                strokeWidth="2"
                strokeLinecap="round"
              />
            </>
          )}
        </svg>

        {/* State Glyph Badge with Persona Name & Switcher */}
        <div
          className="absolute -bottom-1 z-20 flex items-center gap-1.5 px-2 py-0.5 rounded-full bg-slate-950/85 border border-white/20 text-[9px] text-white/90 font-medium shadow-md cursor-pointer hover:border-cyan-400/60 transition-colors"
          onClick={(e) => {
            e.stopPropagation();
            const order: PersonaId[] = ["astro", "yoda", "mars", "tag"];
            const nextIdx = (order.indexOf(persona) + 1) % order.length;
            setPersona(order[nextIdx]);
          }}
          title="Click to cycle character (Astro / Yoda / Mars / Tag)"
        >
          {state === "listening" && (
            <>
              <Volume2 className="w-2.5 h-2.5 text-cyan-400 animate-bounce" />
              <span>Listening</span>
            </>
          )}
          {state === "thinking" && (
            <>
              <Cpu className="w-2.5 h-2.5 text-purple-400 animate-spin" />
              <span>Thinking</span>
            </>
          )}
          {state === "speaking" && (
            <>
              <Activity className="w-2.5 h-2.5 text-emerald-400 animate-pulse" />
              <span>Speaking</span>
            </>
          )}
          {state === "acting" && (
            <>
              <Sparkles className="w-2.5 h-2.5 text-amber-400 animate-spin" />
              <span>CUA Action</span>
            </>
          )}
          {state === "idle" && (
            <>
              <span
                className="w-2 h-2 rounded-full animate-ping"
                style={{ backgroundColor: PERSONAS[persona].color }}
              />
              <span className="font-semibold text-white">{PERSONAS[persona].name}</span>
            </>
          )}
        </div>
      </div>

      {/* Floating Hover Controls */}
      {showControls && (
        <div className="absolute bottom-1 z-30 flex items-center gap-1.5 bg-slate-900/90 backdrop-blur-md border border-white/15 px-2.5 py-1 rounded-full shadow-2xl animate-fade-in text-white/80">
          <button
            onClick={toggleTracking}
            className={`p-1 rounded-full hover:text-white transition-colors ${
              trackingEnabled ? "text-cyan-400" : "text-slate-400"
            }`}
            title={
              trackingEnabled
                ? "Window Tracking ON (following active tab/window)"
                : "Window Tracking Locked"
            }
          >
            {trackingEnabled ? (
              <Pin className="w-3.5 h-3.5" />
            ) : (
              <PinOff className="w-3.5 h-3.5" />
            )}
          </button>

          <button
            onClick={openHarness}
            className="p-1 rounded-full text-slate-300 hover:text-cyan-300 transition-colors"
            title="Open Dedicated Evaluation & CUA Harness Workbench"
          >
            <Layers className="w-3.5 h-3.5" />
          </button>

          <button
            onClick={closeAvatar}
            className="p-1 rounded-full text-slate-400 hover:text-rose-400 transition-colors"
            title="Dismiss Avatar"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}
    </div>
  );
}
