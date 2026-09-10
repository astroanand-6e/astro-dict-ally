import React from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  AudioLines,
  Cog,
  Compass,
  FlaskConical,
  History,
  Info,
  Mic,
  MousePointerClick,
  Sparkles,
  Type,
  Volume2,
} from "lucide-react";
import AstroMark from "./icons/AstroMark";
import { useSettings } from "../hooks/useSettings";
import {
  CaptureSettings,
  AsrSettings,
  PostProcessingSettings,
  TTSSettings,
  OutputSettings,
  ComputerUseSettings,
  HistorySettings,
  ActivitySettings,
  AdvancedSettings,
  DebugSettings,
  AboutSettings,
} from "./settings";

export type SidebarSection = keyof typeof SECTIONS_CONFIG;

interface IconProps {
  width?: number | string;
  height?: number | string;
  size?: number | string;
  className?: string;
  [key: string]: any;
}

/** Which heading a section sits under. Order here is the order rendered. */
type SectionGroup = "pipeline" | "automation" | "app";

interface SectionConfig {
  labelKey: string;
  group: SectionGroup;
  icon: React.ComponentType<IconProps>;
  component: React.ComponentType;
  enabled: (settings: any) => boolean;
}

const GROUP_ORDER: readonly SectionGroup[] = [
  "pipeline",
  "automation",
  "app",
] as const;

/**
 * The nav is the pipeline: audio in at the top, text out at the bottom, in the
 * order it actually flows. Capture → ASR → LLM → TTS → Output.
 *
 * The previous flat list mixed stages with app chrome and hid two of the
 * stages, so the shape of the product was invisible from its own settings.
 * Everything that isn't a stage now sits under its own heading rather than
 * being interleaved.
 *
 * Rule for every section here: a section that owns an enable toggle is
 * ALWAYS visible. Gating a section on the setting it configures hides the
 * only control that can change it — which is exactly what happened to the
 * LLM stage, invisible until post-processing was on, with its toggle
 * stranded under Advanced → Experimental.
 */
export const SECTIONS_CONFIG = {
  capture: {
    labelKey: "sidebar.capture",
    group: "pipeline",
    icon: Mic,
    component: CaptureSettings,
    enabled: () => true,
  },
  asr: {
    labelKey: "sidebar.asr",
    group: "pipeline",
    icon: AudioLines,
    component: AsrSettings,
    enabled: () => true,
  },
  llm: {
    labelKey: "sidebar.llm",
    group: "pipeline",
    icon: Sparkles,
    component: PostProcessingSettings,
    enabled: () => true,
  },
  tts: {
    labelKey: "sidebar.tts",
    group: "pipeline",
    icon: Volume2,
    component: TTSSettings,
    enabled: () => true,
  },
  output: {
    labelKey: "sidebar.output",
    group: "pipeline",
    icon: Type,
    component: OutputSettings,
    enabled: () => true,
  },
  computerUse: {
    labelKey: "sidebar.computerUse",
    group: "automation",
    icon: MousePointerClick,
    component: ComputerUseSettings,
    enabled: () => true,
  },
  history: {
    labelKey: "sidebar.history",
    group: "app",
    icon: History,
    component: HistorySettings,
    enabled: () => true,
  },
  activity: {
    labelKey: "sidebar.activity",
    group: "app",
    icon: Activity,
    component: ActivitySettings,
    enabled: () => true,
  },
  settings: {
    labelKey: "sidebar.settings",
    group: "app",
    icon: Cog,
    component: AdvancedSettings,
    enabled: () => true,
  },
  debug: {
    labelKey: "sidebar.debug",
    group: "app",
    icon: FlaskConical,
    component: DebugSettings,
    enabled: (settings) => settings?.debug_mode ?? false,
  },
  about: {
    labelKey: "sidebar.about",
    group: "app",
    icon: Info,
    component: AboutSettings,
    enabled: () => true,
  },
} as const satisfies Record<string, SectionConfig>;

interface SidebarProps {
  activeSection: SidebarSection;
  onSectionChange: (section: SidebarSection) => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  activeSection,
  onSectionChange,
}) => {
  const { t } = useTranslation();
  const { settings } = useSettings();

  const availableSections = Object.entries(SECTIONS_CONFIG)
    .filter(([_, config]) => config.enabled(settings))
    .map(([id, config]) => ({ id: id as SidebarSection, ...config }));

  const groups = GROUP_ORDER.map((group) => ({
    group,
    sections: availableSections.filter((section) => section.group === group),
  })).filter((entry) => entry.sections.length > 0);

  return (
    <nav
      aria-label={t("sidebar.label")}
      className="flex flex-col w-44 h-full border-e border-mid-gray/20 px-2 overflow-y-auto"
    >
      <div className="flex justify-center py-4">
        <AstroMark width={56} height={56} />
      </div>
      <div className="flex flex-col w-full gap-4 pt-3 pb-4 border-t border-mid-gray/20">
        {groups.map(({ group, sections }) => (
          <div key={group} className="flex flex-col w-full gap-0.5">
            <h2 className="px-2 pb-1 text-[10px] font-semibold uppercase tracking-wider text-text/40">
              {t(`sidebar.groups.${group}`)}
            </h2>
            {sections.map((section) => {
              const Icon = section.icon;
              const isActive = activeSection === section.id;

              return (
                <button
                  key={section.id}
                  type="button"
                  aria-current={isActive ? "page" : undefined}
                  className={`flex gap-2 items-center p-2 w-full rounded-lg cursor-pointer text-start transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary ${
                    isActive
                      ? "bg-logo-primary/80"
                      : "hover:bg-mid-gray/20 hover:opacity-100 opacity-85"
                  }`}
                  onClick={() => onSectionChange(section.id)}
                >
                  <Icon width={20} height={20} className="shrink-0" />
                  <span
                    className="text-sm font-medium truncate"
                    title={t(section.labelKey)}
                  >
                    {t(section.labelKey)}
                  </span>
                </button>
              );
            })}
          </div>
        ))}

        <div className="mt-auto pt-3 pb-2 border-t border-mid-gray/20 flex flex-col gap-1.5">
          <button
            type="button"
            onClick={() => invoke("open_harness_window")}
            className="flex gap-2 items-center px-2.5 py-1.5 w-full rounded-lg bg-cyan-600/20 hover:bg-cyan-600/30 text-cyan-300 border border-cyan-500/30 text-start text-xs font-semibold transition-all cursor-pointer"
          >
            <Compass className="w-4 h-4 shrink-0 text-cyan-400" />
            <span className="truncate">Harness Arena</span>
          </button>
          <button
            type="button"
            onClick={() => invoke("toggle_avatar_window", { visible: null })}
            className="flex gap-2 items-center px-2.5 py-1.5 w-full rounded-lg bg-purple-600/20 hover:bg-purple-600/30 text-purple-300 border border-purple-500/30 text-start text-xs font-semibold transition-all cursor-pointer"
          >
            <Sparkles className="w-4 h-4 shrink-0 text-purple-400" />
            <span className="truncate">Floating Avatar</span>
          </button>
        </div>
      </div>
    </nav>
  );
};
