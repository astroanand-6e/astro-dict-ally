import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Volume2 } from "lucide-react";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { Input } from "../../ui/Input";
import { Button } from "../../ui/Button";
import { Select, type SelectOption } from "../../ui/Select";
import { useSettings } from "../../../hooks/useSettings";
import { commands, type TtsServerConfig } from "@/bindings";

/**
 * Speech *out* — the mirror of the ASR pane, talking to
 * `server/tts/serve_http.py` on port 8768.
 *
 * Everything selectable here is read from the running server's `/config`
 * rather than hardcoded: the voice bank lives in
 * `server/tts/engines/kokoro_mlx.py`, and a second copy of it in this file
 * would start lying the first time that file changed. Until the server has
 * answered once, the voice control stays a plain text field — offering an
 * empty dropdown would look like "no voices exist" rather than "we haven't
 * asked yet".
 */

const PREVIEW_PLACEHOLDER = "Hello — this is what Astro sounds like.";

export const TTSSettings: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const enabled = getSetting("tts_enabled") ?? false;
  const baseUrl = getSetting("tts_http_base_url") ?? "";
  const autostartCommand = getSetting("tts_http_autostart_command") ?? "";
  const autostartCwd = getSetting("tts_http_autostart_cwd") ?? "";
  const voice = getSetting("tts_voice") ?? "";

  const [config, setConfig] = useState<TtsServerConfig | null>(null);
  const [starting, setStarting] = useState(false);
  const [serverError, setServerError] = useState<string | null>(null);

  const [previewText, setPreviewText] = useState("");
  const [speaking, setSpeaking] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [failedLanguages, setFailedLanguages] = useState<string[]>([]);

  // A cached read, not a probe: `tts_config` returns whatever the client last
  // saw without touching the network, so mounting this pane never
  // accidentally starts or wakes a server.
  const refreshConfig = useCallback(async () => {
    try {
      setConfig(await commands.ttsConfig());
    } catch {
      setConfig(null);
    }
  }, []);

  useEffect(() => {
    refreshConfig();
  }, [refreshConfig]);

  const handleStart = async () => {
    setServerError(null);
    setStarting(true);
    try {
      const result = await commands.ttsStart();
      if (result.status === "error") {
        setServerError(result.error);
        setConfig(null);
      } else {
        setConfig(result.data);
      }
    } finally {
      setStarting(false);
    }
  };

  const handlePreview = async () => {
    setPreviewError(null);
    setFailedLanguages([]);
    setSpeaking(true);
    try {
      const result = await commands.ttsPreview(
        previewText.trim() || PREVIEW_PLACEHOLDER,
      );
      if (result.status === "error") {
        setPreviewError(result.error);
      } else {
        // Not an error: a failed span means part of the text had no engine,
        // and the rest was still spoken. See `server/tts/router.py`.
        setFailedLanguages(result.data);
      }
    } finally {
      setSpeaking(false);
    }
  };

  const voiceOptions: SelectOption[] = config
    ? Object.entries(config.engines)
        .map(([language, engine]) => ({ language, engine }))
        .filter((entry) => entry.engine?.voice)
        .map(({ language, engine }) => ({
          value: engine!.voice!,
          label: `${engine!.voice!} · ${language}`,
        }))
    : [];

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.tts.groups.server")}>
        <ToggleSwitch
          checked={enabled}
          onChange={(value) => updateSetting("tts_enabled", value)}
          isUpdating={isUpdating("tts_enabled")}
          label={t("settings.tts.enabled.label")}
          description={t("settings.tts.enabled.description")}
          descriptionMode="tooltip"
          grouped={true}
        />
        {enabled && (
          <>
            <SettingContainer
              title={t("settings.tts.baseUrl.label")}
              description={t("settings.tts.baseUrl.description")}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <Input
                type="text"
                value={baseUrl}
                onChange={(event) =>
                  updateSetting("tts_http_base_url", event.target.value)
                }
                placeholder={t("settings.tts.baseUrl.placeholder")}
                disabled={isUpdating("tts_http_base_url")}
                className="w-full"
              />
            </SettingContainer>
            <SettingContainer
              title={t("settings.tts.autostartCommand.label")}
              description={t("settings.tts.autostartCommand.description")}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <Input
                type="text"
                value={autostartCommand}
                onChange={(event) =>
                  updateSetting(
                    "tts_http_autostart_command",
                    event.target.value,
                  )
                }
                placeholder={t("settings.tts.autostartCommand.placeholder")}
                disabled={isUpdating("tts_http_autostart_command")}
                className="w-full"
              />
            </SettingContainer>
            <SettingContainer
              title={t("settings.tts.autostartCwd.label")}
              description={t("settings.tts.autostartCwd.description")}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <Input
                type="text"
                value={autostartCwd}
                onChange={(event) =>
                  updateSetting("tts_http_autostart_cwd", event.target.value)
                }
                placeholder={t("settings.tts.autostartCwd.placeholder")}
                disabled={isUpdating("tts_http_autostart_cwd")}
                className="w-full"
              />
            </SettingContainer>
            <SettingContainer
              title={t("settings.tts.status.label")}
              description={t("settings.tts.status.description")}
              descriptionMode="tooltip"
              grouped={true}
              layout="stacked"
            >
              <div className="flex flex-col gap-2">
                <div className="flex items-center gap-3">
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={handleStart}
                    disabled={starting}
                  >
                    {starting
                      ? t("settings.tts.status.starting")
                      : t("settings.tts.status.startButton")}
                  </Button>
                  <span
                    className={`text-sm ${config ? "text-green-500" : "text-mid-gray"}`}
                  >
                    {config
                      ? t("settings.tts.status.running", {
                          count: config.languages.length,
                        })
                      : t("settings.tts.status.notRunning")}
                  </span>
                </div>
                {config && (
                  <span className="text-sm text-text-secondary">
                    {t("settings.tts.status.languages", {
                      languages: config.languages.join(", ") || "—",
                    })}
                  </span>
                )}
                {serverError && (
                  <span className="text-sm text-red-500">{serverError}</span>
                )}
              </div>
            </SettingContainer>
          </>
        )}
      </SettingsGroup>

      {enabled && (
        <SettingsGroup title={t("settings.tts.groups.voice")}>
          <SettingContainer
            title={t("settings.tts.voice.label")}
            description={t("settings.tts.voice.description")}
            descriptionMode="tooltip"
            grouped={true}
            layout="stacked"
          >
            {voiceOptions.length > 0 ? (
              <Select
                value={voice}
                options={voiceOptions}
                onChange={(value) => updateSetting("tts_voice", value ?? "")}
                disabled={isUpdating("tts_voice")}
                isClearable={true}
                placeholder={t("settings.tts.voice.serverDefault")}
                className="w-full"
              />
            ) : (
              <Input
                type="text"
                value={voice}
                onChange={(event) =>
                  updateSetting("tts_voice", event.target.value)
                }
                placeholder={t("settings.tts.voice.serverDefault")}
                disabled={isUpdating("tts_voice")}
                className="w-full"
              />
            )}
          </SettingContainer>

          {config && !config.allow_hindi_voices && (
            <div className="px-4 py-3">
              <div className="flex items-start gap-2 rounded-lg border border-warning/30 bg-warning/10 p-3 text-sm text-text">
                <AlertTriangle
                  className="mt-0.5 h-4 w-4 shrink-0 text-warning"
                  aria-hidden="true"
                />
                <span>{t("settings.tts.hindiDisabled")}</span>
              </div>
            </div>
          )}

          <SettingContainer
            title={t("settings.tts.preview.label")}
            description={t("settings.tts.preview.description")}
            descriptionMode="tooltip"
            grouped={true}
            layout="stacked"
          >
            <div className="flex flex-col gap-2">
              <Input
                type="text"
                value={previewText}
                onChange={(event) => setPreviewText(event.target.value)}
                placeholder={PREVIEW_PLACEHOLDER}
                disabled={speaking}
                className="w-full"
              />
              <div className="flex items-center gap-3">
                <Button
                  variant="primary"
                  size="sm"
                  className="flex items-center gap-2"
                  onClick={handlePreview}
                  disabled={speaking}
                >
                  <Volume2 className="h-4 w-4" aria-hidden="true" />
                  {speaking
                    ? t("settings.tts.preview.speaking")
                    : t("settings.tts.preview.speakButton")}
                </Button>
              </div>
              {failedLanguages.length > 0 && (
                <span className="text-sm text-warning">
                  {t("settings.tts.preview.partial", {
                    languages: failedLanguages.join(", "),
                  })}
                </span>
              )}
              {previewError && (
                <span className="text-sm text-red-500">{previewError}</span>
              )}
            </div>
          </SettingContainer>
        </SettingsGroup>
      )}
    </div>
  );
};
