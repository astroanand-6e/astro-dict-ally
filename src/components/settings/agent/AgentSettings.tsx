import React, { useState } from "react";
import { useTranslation } from "react-i18next";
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
