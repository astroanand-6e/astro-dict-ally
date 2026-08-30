import React, { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, Loader2, X } from "lucide-react";
import { commands } from "@/bindings";
import type { ClickyState } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";
import AstroLogo from "../icons/AstroLogo";
import { Button } from "../ui/Button";

interface AgentOnboardingProps {
  onComplete: () => void;
}

type HealthStatus = { healthy: boolean; message: string } | null;

const POLL_INTERVAL_MS = 2000;

const AgentOnboarding: React.FC<AgentOnboardingProps> = ({ onComplete }) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const enabled = getSetting("clicky_enabled") ?? false;

  const [healthStatus, setHealthStatus] = useState<HealthStatus>(null);
  const [checkingHealth, setCheckingHealth] = useState(false);
  const [clickyState, setClickyState] = useState<ClickyState | null>(null);
  const [requestingPermissions, setRequestingPermissions] = useState(false);
  const pollingRef = useRef<ReturnType<typeof setInterval> | null>(null);

  const refreshState = useCallback(async () => {
    try {
      // tauri-specta wraps fallible commands in a Result rather than throwing,
      // so an unreachable helper arrives here as `{status: "error"}` — not an
      // exception. Unwrapping is what distinguishes "helper is down" from
      // "helper answered", and both must clear stale flags rather than leave
      // the last good reading on screen.
      const result = await commands.clickyState();
      setClickyState(result.status === "ok" ? result.data : null);
    } catch {
      setClickyState(null);
    }
  }, []);

  useEffect(() => {
    refreshState();
    pollingRef.current = setInterval(refreshState, POLL_INTERVAL_MS);
    return () => {
      if (pollingRef.current) {
        clearInterval(pollingRef.current);
        pollingRef.current = null;
      }
    };
  }, [refreshState]);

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
    refreshState();
  };

  const handleRequestPermissions = async () => {
    setRequestingPermissions(true);
    try {
      await commands.clickyRequestPermissions();
    } catch (error) {
      console.warn("Failed to request Clicky permissions:", error);
    } finally {
      setRequestingPermissions(false);
    }
    refreshState();
  };

  const permissionRows: { key: keyof ClickyState; label: string }[] = [
    {
      key: "hasAccessibilityPermission",
      label: t("onboarding.agent.permissions.accessibility"),
    },
    {
      key: "hasScreenRecordingPermission",
      label: t("onboarding.agent.permissions.screenRecording"),
    },
    {
      key: "hasScreenContentPermission",
      label: t("onboarding.agent.permissions.screenContent"),
    },
    {
      key: "hasMicrophonePermission",
      label: t("onboarding.agent.permissions.microphone"),
    },
  ];

  return (
    <div className="h-screen w-screen flex flex-col p-6 gap-6 items-center justify-center overflow-y-auto">
      <div className="flex flex-col items-center gap-2 shrink-0">
        <AstroLogo width={200} />
      </div>

      <div className="max-w-md w-full flex flex-col gap-4">
        <div className="text-center mb-2">
          <h2 className="text-xl font-semibold text-text mb-2">
            {t("onboarding.agent.title")}
          </h2>
          <p className="text-text/70">{t("onboarding.agent.description")}</p>
          <p className="text-xs text-text/50 mt-2">
            {t("onboarding.agent.separateAppNotice")}
          </p>
        </div>

        <div className="w-full p-4 rounded-lg bg-white/5 border border-mid-gray/20 flex items-center justify-between gap-4">
          <span className="font-medium text-text">
            {t("onboarding.agent.enabled.label")}
          </span>
          <label className="flex items-center cursor-pointer">
            <input
              type="checkbox"
              className="sr-only peer"
              checked={enabled}
              disabled={isUpdating("clicky_enabled")}
              onChange={(e) =>
                updateSetting("clicky_enabled", e.target.checked)
              }
            />
            <div className="relative w-11 h-6 bg-mid-gray/20 peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-logo-primary rounded-full peer peer-checked:after:translate-x-full rtl:peer-checked:after:-translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:start-[2px] after:bg-white after:border-gray-300 after:border after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-background-ui peer-disabled:opacity-50"></div>
          </label>
        </div>

        <div className="w-full p-4 rounded-lg bg-white/5 border border-mid-gray/20 flex flex-col gap-3">
          <div className="flex items-center gap-3">
            <Button
              variant="secondary"
              size="sm"
              onClick={handleCheckHealth}
              disabled={checkingHealth}
            >
              {checkingHealth
                ? t("onboarding.agent.checkConnection.checking")
                : t("onboarding.agent.checkConnection.button")}
            </Button>
            {healthStatus && (
              <span
                className={`text-sm ${
                  healthStatus.healthy ? "text-green-500" : "text-red-500"
                }`}
              >
                {healthStatus.healthy
                  ? t("onboarding.agent.checkConnection.healthy")
                  : t("onboarding.agent.checkConnection.unhealthy")}
                {": "}
                {healthStatus.message}
              </span>
            )}
          </div>

          <div>
            <h3 className="font-medium text-text mb-2">
              {t("onboarding.agent.permissions.title")}
            </h3>
            {clickyState ? (
              <ul className="flex flex-col gap-1.5">
                {permissionRows.map((row) => {
                  const granted = clickyState[row.key] === true;
                  return (
                    <li
                      key={row.key}
                      className="flex items-center justify-between text-sm"
                    >
                      <span className="text-text/80">{row.label}</span>
                      {granted ? (
                        <span className="flex items-center gap-1 text-emerald-400">
                          <Check className="w-4 h-4" />
                          {t("onboarding.agent.permissions.granted")}
                        </span>
                      ) : (
                        <span className="flex items-center gap-1 text-red-400">
                          <X className="w-4 h-4" />
                          {t("onboarding.agent.permissions.notGranted")}
                        </span>
                      )}
                    </li>
                  );
                })}
              </ul>
            ) : (
              <p className="text-sm text-text/50">
                {t("onboarding.agent.permissions.unavailable")}
              </p>
            )}

            <div className="flex items-center gap-3 mt-3">
              <Button
                variant="secondary"
                size="sm"
                onClick={handleRequestPermissions}
                disabled={requestingPermissions}
              >
                {requestingPermissions ? (
                  <span className="flex items-center gap-1.5">
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    {t("onboarding.agent.permissions.requesting")}
                  </span>
                ) : (
                  t("onboarding.agent.permissions.requestButton")
                )}
              </Button>
            </div>
            <p className="text-xs text-text/50 mt-2">
              {t("onboarding.agent.permissions.restartNotice")}
            </p>
          </div>
        </div>

        <div className="flex items-center justify-between mt-2">
          <button
            type="button"
            onClick={onComplete}
            className="text-sm font-medium text-text/60 hover:text-text transition-colors"
          >
            {t("onboarding.agent.skip")}
          </button>
          <Button variant="primary" size="md" onClick={onComplete}>
            {t("common.continue")}
          </Button>
        </div>
      </div>
    </div>
  );
};

export default AgentOnboarding;
