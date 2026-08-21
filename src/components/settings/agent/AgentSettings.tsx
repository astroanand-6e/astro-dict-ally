import React, { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2 } from "lucide-react";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { Input } from "../../ui/Input";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { useSettings } from "../../../hooks/useSettings";
import { commands } from "@/bindings";

const ORCHESTRATOR_OPTIONS = [
  "local-qwen-35b",
  "local-lfm-26b",
  "claude-subscription",
] as const;

// Matches the polling approach in `onboarding/AgentOnboarding.tsx`: the
// helper's voice state is not pushed via events, so we poll on an interval.
const VOICE_POLL_INTERVAL_MS = 2000;

const VOICE_STATES = ["idle", "listening", "processing", "responding"] as const;
type VoiceState = (typeof VOICE_STATES)[number];

const isVoiceState = (value: string): value is VoiceState =>
  (VOICE_STATES as readonly string[]).includes(value);

/**
 * Live indicator for the companion's voice state. Idle is deliberately muted
 * (nothing is happening); listening/processing/responding all use the
 * reserved agent-state color (`--color-agent-cursor`, #3380FF) so this strip
 * and any future agent-cursor overlays read as the same "the agent is doing
 * something" signal, with the animation style (not just color) distinguishing
 * each state.
 */
const VoiceStateStrip: React.FC<{ voiceState: VoiceState | null }> = ({
  voiceState,
}) => {
  const { t } = useTranslation();

  if (voiceState === null) {
    return (
      <div className="flex items-center gap-2 text-sm text-text-secondary">
        <span className="w-2.5 h-2.5 rounded-full bg-mid-gray/40" />
        {t("settings.agent.voiceStrip.unavailable")}
      </div>
    );
  }

  return (
    <div className="flex items-center gap-2 text-sm">
      <style>{`
        @keyframes voice-bar {
          0%, 100% { transform: scaleY(0.35); opacity: 0.6; }
          50% { transform: scaleY(1); opacity: 1; }
        }
      `}</style>
      {voiceState === "idle" && (
        <span className="w-2.5 h-2.5 rounded-full bg-mid-gray/50" />
      )}
      {voiceState === "listening" && (
        <span className="flex items-end gap-0.5 h-3">
          {[0, 1, 2].map((bar) => (
            <span
              key={bar}
              className="w-0.5 h-full rounded-full bg-agent-cursor motion-safe:animate-[voice-bar_900ms_ease-in-out_infinite] motion-reduce:opacity-80"
              style={{ animationDelay: `${bar * 150}ms` }}
            />
          ))}
        </span>
      )}
      {voiceState === "processing" && (
        <Loader2 className="w-3.5 h-3.5 text-agent-cursor motion-safe:animate-spin" />
      )}
      {voiceState === "responding" && (
        <span className="w-2.5 h-2.5 rounded-full bg-agent-cursor motion-safe:animate-pulse" />
      )}
      <span className="text-text-secondary">
        {t(`settings.agent.voiceStrip.states.${voiceState}`)}
      </span>
    </div>
  );
};

export const AgentSettings: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const enabled = getSetting("clicky_enabled") ?? false;
  const baseUrl = getSetting("clicky_base_url") ?? "";
  const autostartCommand = getSetting("clicky_autostart_command") ?? "";
  const autostartCwd = getSetting("clicky_autostart_cwd") ?? "";
  const orchestrator = getSetting("clicky_orchestrator") ?? "local-qwen-35b";

  const orchestratorOptions = ORCHESTRATOR_OPTIONS.map((value) => ({
    value,
    label: t(`settings.agent.orchestrator.options.${value}`),
  }));

  const [healthStatus, setHealthStatus] = useState<{
    healthy: boolean;
    message: string;
  } | null>(null);
  const [checkingHealth, setCheckingHealth] = useState(false);

  const [voiceState, setVoiceState] = useState<VoiceState | null>(null);
  const pollingRef = useRef<ReturnType<typeof setInterval> | null>(null);

  const refreshVoiceState = useCallback(async () => {
    try {
      // Same unwrap-or-clear behavior as AgentOnboarding.refreshState: a
      // tauri-specta Result must be unwrapped, and any failure (including an
      // unreachable helper) clears the stale reading rather than leaving the
      // last good state on screen.
      const result = await commands.clickyState();
      if (result.status === "ok" && isVoiceState(result.data.voiceState)) {
        setVoiceState(result.data.voiceState);
      } else {
        setVoiceState(null);
      }
    } catch {
      setVoiceState(null);
    }
  }, []);

  useEffect(() => {
    if (!enabled) {
      setVoiceState(null);
      return;
    }

    refreshVoiceState();
    pollingRef.current = setInterval(refreshVoiceState, VOICE_POLL_INTERVAL_MS);
    return () => {
      if (pollingRef.current) {
        clearInterval(pollingRef.current);
        pollingRef.current = null;
      }
    };
  }, [enabled, refreshVoiceState]);

  const handleCheckHealth = async () => {
    setCheckingHealth(true);
    setHealthStatus(null);
    try {
      const result = await commands.clickyHealth();
      setHealthStatus(result);
    } catch (error) {
      setHealthStatus({
        healthy: false,
        message: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setCheckingHealth(false);
    }
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      {enabled && (
        <SettingsGroup title={t("settings.agent.groups.voice")}>
          <SettingContainer
            title={t("settings.agent.voiceStrip.title")}
            description={t("settings.agent.voiceStrip.description")}
            descriptionMode="tooltip"
            grouped={true}
          >
            <VoiceStateStrip voiceState={voiceState} />
          </SettingContainer>
        </SettingsGroup>
      )}

      <SettingsGroup title={t("settings.agent.groups.connection")}>
        <ToggleSwitch
          checked={enabled}
          onChange={(value) => updateSetting("clicky_enabled", value)}
          isUpdating={isUpdating("clicky_enabled")}
          label={t("settings.agent.enabled.label")}
          description={t("settings.agent.enabled.description")}
          descriptionMode="tooltip"
          grouped={true}
        />

        <SettingContainer
          title={t("settings.agent.baseUrl.label")}
          description={t("settings.agent.baseUrl.description")}
          descriptionMode="tooltip"
          grouped={true}
          layout="stacked"
        >
          <Input
            type="text"
            value={baseUrl}
            onChange={(event) =>
              updateSetting("clicky_base_url", event.target.value)
            }
            placeholder={t("settings.agent.baseUrl.placeholder")}
            disabled={isUpdating("clicky_base_url")}
            className="w-full"
          />
        </SettingContainer>

        <SettingContainer
          title={t("settings.agent.autostartCommand.label")}
          description={t("settings.agent.autostartCommand.description")}
          descriptionMode="tooltip"
          grouped={true}
          layout="stacked"
        >
          <Input
            type="text"
            value={autostartCommand}
            onChange={(event) =>
              updateSetting("clicky_autostart_command", event.target.value)
            }
            placeholder={t("settings.agent.autostartCommand.placeholder")}
            disabled={isUpdating("clicky_autostart_command")}
            className="w-full"
          />
        </SettingContainer>

        <SettingContainer
          title={t("settings.agent.autostartCwd.label")}
          description={t("settings.agent.autostartCwd.description")}
          descriptionMode="tooltip"
          grouped={true}
          layout="stacked"
        >
          <Input
            type="text"
            value={autostartCwd}
            onChange={(event) =>
              updateSetting("clicky_autostart_cwd", event.target.value)
            }
            placeholder={t("settings.agent.autostartCwd.placeholder")}
            disabled={isUpdating("clicky_autostart_cwd")}
            className="w-full"
          />
        </SettingContainer>

        <SettingContainer
          title={t("settings.agent.healthCheck.button")}
          description={t("settings.agent.baseUrl.description")}
          descriptionMode="tooltip"
          grouped={true}
        >
          <div className="flex items-center gap-3">
            <Button
              variant="secondary"
              size="sm"
              onClick={handleCheckHealth}
              disabled={checkingHealth}
            >
              {checkingHealth
                ? t("settings.agent.healthCheck.checking")
                : t("settings.agent.healthCheck.button")}
            </Button>
            {healthStatus && (
              <span
                className={`text-sm ${
                  healthStatus.healthy ? "text-green-500" : "text-red-500"
                }`}
              >
                {healthStatus.healthy
                  ? t("settings.agent.healthCheck.healthy")
                  : t("settings.agent.healthCheck.unhealthy")}
                {": "}
                {healthStatus.message}
              </span>
            )}
          </div>
        </SettingContainer>
      </SettingsGroup>

      <SettingsGroup title={t("settings.agent.groups.orchestrator")}>
        <SettingContainer
          title={t("settings.agent.orchestrator.label")}
          description={t("settings.agent.orchestrator.description")}
          descriptionMode="tooltip"
          grouped={true}
        >
          <Dropdown
            options={orchestratorOptions}
            selectedValue={orchestrator}
            onSelect={(value) => updateSetting("clicky_orchestrator", value)}
            disabled={isUpdating("clicky_orchestrator")}
          />
        </SettingContainer>
      </SettingsGroup>
    </div>
  );
};
