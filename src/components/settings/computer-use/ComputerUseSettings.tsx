import React, { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { Input } from "../../ui/Input";
import { Button } from "../../ui/Button";
import { Select, type SelectOption } from "../../ui/Select";
import { useSettings } from "../../../hooks/useSettings";
import {
  commands,
  events,
  type CuaAgentRunFinished,
  type CuaAgentRunStatus,
} from "@/bindings";

// Same polling shape `agent/AgentSettings.tsx`'s voice-state strip already
// uses: these are passive reads with no push event of their own, so a
// short interval is the only way the status shown here stays live.
const STATUS_POLL_INTERVAL_MS = 2000;

export const ComputerUseSettings: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const driverEnabled = getSetting("cua_driver_enabled") ?? false;
  const driverBinaryPath = getSetting("cua_driver_binary_path") ?? "";
  const agentEnabled = getSetting("cua_agent_enabled") ?? false;
  const agentBrain = getSetting("cua_agent_brain") ?? "gemma-4-12b-unified";
  const vlmBaseUrl = getSetting("vlm_http_base_url") ?? "";
  const vlmAutostartCommand = getSetting("vlm_http_autostart_command") ?? "";
  const vlmAutostartCwd = getSetting("vlm_http_autostart_cwd") ?? "";

  const [driverStatus, setDriverStatus] = useState<{
    running: boolean;
    message: string;
  } | null>(null);
  const [driverStarting, setDriverStarting] = useState(false);

  const refreshDriverStatus = useCallback(async () => {
    try {
      const result = await commands.cuaDriverStatus();
      setDriverStatus(result);
    } catch {
      setDriverStatus(null);
    }
  }, []);

  useEffect(() => {
    if (!driverEnabled) {
      setDriverStatus(null);
      return;
    }
    refreshDriverStatus();
    const interval = setInterval(refreshDriverStatus, STATUS_POLL_INTERVAL_MS);
    return () => clearInterval(interval);
  }, [driverEnabled, refreshDriverStatus]);

  const handleStartDriver = async () => {
    setDriverStarting(true);
    try {
      await commands.cuaDriverStart();
    } finally {
      setDriverStarting(false);
      refreshDriverStatus();
    }
  };

  const [runStatus, setRunStatus] = useState<CuaAgentRunStatus | null>(null);
  const [goal, setGoal] = useState("");
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState<string | null>(null);
  const [lastOutcome, setLastOutcome] = useState<CuaAgentRunFinished | null>(
    null,
  );
  const pollingRef = useRef<ReturnType<typeof setInterval> | null>(null);

  const refreshRunStatus = useCallback(async () => {
    try {
      const status = await commands.cuaAgentStatus();
      setRunStatus(status);
    } catch {
      setRunStatus(null);
    }
  }, []);

  useEffect(() => {
    if (!agentEnabled) {
      setRunStatus(null);
      return;
    }
    refreshRunStatus();
    pollingRef.current = setInterval(refreshRunStatus, STATUS_POLL_INTERVAL_MS);
    return () => {
      if (pollingRef.current) {
        clearInterval(pollingRef.current);
        pollingRef.current = null;
      }
    };
  }, [agentEnabled, refreshRunStatus]);

  // `cua-agent-run-finished` (docs/CUA-INTEGRATION.md §1's last leg of the
  // per-request chain) — the only way this settings page learns a run's
  // final outcome, since `cua_agent_start`'s return value is just the
  // `run_id` it started under.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    (async () => {
      unlisten = await events.cuaAgentRunFinished.listen((event) => {
        setLastOutcome(event.payload);
        refreshRunStatus();
      });
    })();
    return () => {
      unlisten?.();
    };
  }, [refreshRunStatus]);

  const handleStart = async () => {
    setStartError(null);
    setStarting(true);
    try {
      const result = await commands.cuaAgentStart(goal);
      if (result.status === "error") {
        setStartError(result.error);
      } else {
        setGoal("");
        refreshRunStatus();
      }
    } finally {
      setStarting(false);
    }
  };

  const handleAbort = async () => {
    await commands.cuaAgentAbort();
    refreshRunStatus();
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.computerUse.groups.driver")}>
        <ToggleSwitch
          checked={driverEnabled}
          onChange={(value) => updateSetting("cua_driver_enabled", value)}
          isUpdating={isUpdating("cua_driver_enabled")}
          label={t("settings.computerUse.driver.enabled.label")}
          description={t("settings.computerUse.driver.enabled.description")}
          descriptionMode="tooltip"
          grouped={true}
        />
        <SettingContainer
          title={t("settings.computerUse.driver.binaryPath.label")}
          description={t("settings.computerUse.driver.binaryPath.description")}
          descriptionMode="tooltip"
          grouped={true}
          layout="stacked"
        >
          <Input
            type="text"
            value={driverBinaryPath}
            onChange={(event) =>
              updateSetting("cua_driver_binary_path", event.target.value)
            }
            placeholder={t(
              "settings.computerUse.driver.binaryPath.placeholder",
            )}
            disabled={isUpdating("cua_driver_binary_path")}
            className="w-full"
          />
        </SettingContainer>
        {driverEnabled && (
          <SettingContainer
            title={t("settings.computerUse.driver.status.startButton")}
            description={t("settings.computerUse.driver.enabled.description")}
            descriptionMode="tooltip"
            grouped={true}
          >
            <div className="flex items-center gap-3">
              <Button
                variant="secondary"
                size="sm"
                onClick={handleStartDriver}
                disabled={driverStarting}
              >
                {driverStarting
                  ? t("settings.computerUse.driver.status.starting")
                  : t("settings.computerUse.driver.status.startButton")}
              </Button>
              {driverStatus && (
                <span
                  className={`text-sm ${driverStatus.running ? "text-green-500" : "text-mid-gray"}`}
                >
                  {driverStatus.running
                    ? t("settings.computerUse.driver.status.running")
                    : t("settings.computerUse.driver.status.notRunning")}
                </span>
              )}
            </div>
          </SettingContainer>
        )}
      </SettingsGroup>

      <SettingsGroup title={t("settings.computerUse.groups.agent")}>
        <ToggleSwitch
          checked={agentEnabled}
          onChange={(value) => updateSetting("cua_agent_enabled", value)}
          isUpdating={isUpdating("cua_agent_enabled")}
          label={t("settings.computerUse.agent.enabled.label")}
          description={t("settings.computerUse.agent.enabled.description")}
          descriptionMode="tooltip"
          grouped={true}
        />
        {agentEnabled && (
          <div className="px-4 py-3">
            <div className="flex items-start gap-2 rounded-lg border border-warning/30 bg-warning/10 p-3 text-sm text-text">
              <AlertTriangle
                className="mt-0.5 h-4 w-4 shrink-0 text-warning"
                aria-hidden="true"
              />
              <span>{t("settings.computerUse.agent.warning")}</span>
            </div>
          </div>
        )}
        {agentEnabled && (
          <>
            <SettingContainer
              title={t("settings.computerUse.agent.vlmBaseUrl.label")}
              description={t(
                "settings.computerUse.agent.vlmBaseUrl.description",
              )}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <Input
                type="text"
                value={vlmBaseUrl}
                onChange={(event) =>
                  updateSetting("vlm_http_base_url", event.target.value)
                }
                placeholder={t(
                  "settings.computerUse.agent.vlmBaseUrl.placeholder",
                )}
                disabled={isUpdating("vlm_http_base_url")}
                className="w-full"
              />
            </SettingContainer>
            <SettingContainer
              title={t("settings.computerUse.agent.vlmAutostartCommand.label")}
              description={t(
                "settings.computerUse.agent.vlmAutostartCommand.description",
              )}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <Input
                type="text"
                value={vlmAutostartCommand}
                onChange={(event) =>
                  updateSetting(
                    "vlm_http_autostart_command",
                    event.target.value,
                  )
                }
                placeholder={t(
                  "settings.computerUse.agent.vlmAutostartCommand.placeholder",
                )}
                disabled={isUpdating("vlm_http_autostart_command")}
                className="w-full"
              />
            </SettingContainer>
            <SettingContainer
              title={t("settings.computerUse.agent.vlmAutostartCwd.label")}
              description={t(
                "settings.computerUse.agent.vlmAutostartCwd.description",
              )}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <Input
                type="text"
                value={vlmAutostartCwd}
                onChange={(event) =>
                  updateSetting("vlm_http_autostart_cwd", event.target.value)
                }
                placeholder={t(
                  "settings.computerUse.agent.vlmAutostartCwd.placeholder",
                )}
                disabled={isUpdating("vlm_http_autostart_cwd")}
                className="w-full"
              />
            </SettingContainer>
            <SettingContainer
              title={t("settings.computerUse.agent.brain.label")}
              description={t("settings.computerUse.agent.brain.description")}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <Select
                value={agentBrain}
                options={
                  [
                    {
                      value: "gemma-4-12b-unified",
                      label: t("settings.computerUse.agent.brain.gemma"),
                    },
                    {
                      value: "lfm2.5-vl-3b",
                      label: t("settings.computerUse.agent.brain.lfm"),
                    },
                  ] as SelectOption[]
                }
                onChange={(value) => {
                  if (value !== null) {
                    updateSetting("cua_agent_brain", value);
                  }
                }}
                disabled={isUpdating("cua_agent_brain")}
                isClearable={false}
                className="w-full"
              />
            </SettingContainer>
          </>
        )}
      </SettingsGroup>

      <SettingsGroup title={t("settings.computerUse.groups.run")}>
        <SettingContainer
          title={t("settings.computerUse.run.goal.label")}
          description={t("settings.computerUse.agent.enabled.description")}
          descriptionMode="tooltip"
          grouped={true}
          layout="stacked"
        >
          <Input
            type="text"
            value={goal}
            onChange={(event) => setGoal(event.target.value)}
            placeholder={t("settings.computerUse.run.goal.placeholder")}
            disabled={
              !agentEnabled || starting || (runStatus?.running ?? false)
            }
            className="w-full"
          />
        </SettingContainer>
        <SettingContainer
          title={t("settings.computerUse.run.startButton")}
          description={
            agentEnabled
              ? t("settings.computerUse.agent.warning")
              : t("settings.computerUse.run.disabledNotice")
          }
          descriptionMode="tooltip"
          grouped={true}
        >
          <div className="flex flex-col gap-2">
            <div className="flex items-center gap-3">
              <Button
                variant="primary"
                size="sm"
                onClick={handleStart}
                disabled={
                  !agentEnabled ||
                  starting ||
                  !goal.trim() ||
                  (runStatus?.running ?? false)
                }
              >
                {starting
                  ? t("settings.computerUse.run.starting")
                  : t("settings.computerUse.run.startButton")}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={handleAbort}
                disabled={!runStatus?.running}
              >
                {t("settings.computerUse.run.abortButton")}
              </Button>
            </div>
            <span className="text-sm text-mid-gray">
              {runStatus?.running
                ? t("settings.computerUse.run.status.running", {
                    runId: runStatus.runId,
                  })
                : t("settings.computerUse.run.status.idle")}
            </span>
            {!runStatus?.running && runStatus?.lastStopReason && (
              <span className="text-sm text-mid-gray">
                {t("settings.computerUse.run.status.lastStopReason", {
                  reason: runStatus.lastStopReason,
                })}
              </span>
            )}
            {startError && (
              <span className="text-sm text-red-500">{startError}</span>
            )}
            {lastOutcome && (
              <span className="text-sm text-text-secondary">
                {t("settings.computerUse.run.outcome.title")}
                {": "}
                {t("settings.computerUse.run.outcome.status", {
                  status: lastOutcome.status,
                })}
                {lastOutcome.detail ? ` — ${lastOutcome.detail}` : ""}
              </span>
            )}
          </div>
        </SettingContainer>
      </SettingsGroup>
    </div>
  );
};
