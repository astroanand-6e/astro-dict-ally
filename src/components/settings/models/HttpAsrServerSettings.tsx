import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen } from "lucide-react";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { Input } from "../../ui/Input";
import { Button } from "../../ui/Button";
import { useSettings } from "../../../hooks/useSettings";
import { commands } from "@/bindings";
import type { HttpAsrBackend } from "@/bindings";

/**
 * Editor for one `HttpAsrBackend`.
 *
 * These three fields are the only reason a working install of the code-switch
 * model can fail: the weights and the code are found automatically, but the
 * checkout they live in cannot be guessed by a bundled `.app` whose working
 * directory is `/`. Until this pane existed the only way to set them was
 * hand-editing `settings_store.json`.
 *
 * Local state rather than writing on every keystroke — a half-typed command is
 * a command that cannot start a server, and persisting it would mean a stray
 * reload leaves the model unusable.
 */
const BackendEditor: React.FC<{ backend: HttpAsrBackend }> = ({ backend }) => {
  const { t } = useTranslation();
  const { refreshSettings } = useSettings();
  const [baseUrl, setBaseUrl] = useState(backend.base_url);
  const [command, setCommand] = useState(backend.autostart_command ?? "");
  const [cwd, setCwd] = useState(backend.autostart_cwd ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Re-sync when the stored backend changes underneath us (another window, a
  // migration on load) — but only while the user is not mid-edit.
  useEffect(() => {
    setBaseUrl(backend.base_url);
    setCommand(backend.autostart_command ?? "");
    setCwd(backend.autostart_cwd ?? "");
  }, [backend.base_url, backend.autostart_command, backend.autostart_cwd]);

  const dirty =
    baseUrl !== backend.base_url ||
    command !== (backend.autostart_command ?? "") ||
    cwd !== (backend.autostart_cwd ?? "");

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      const result = await commands.updateHttpAsrBackend(
        backend.id,
        baseUrl.trim(),
        command.trim(),
        cwd.trim(),
      );
      if (result.status === "error") {
        setError(result.error);
        return;
      }
      await refreshSettings();
    } finally {
      setSaving(false);
    }
  };

  // A path typed by hand is a path typed wrong; the picker is the reason this
  // field stops being the thing that breaks the install.
  const browse = async () => {
    const picked = await open({
      directory: true,
      multiple: false,
      title: t("settings.models.asrServer.cwd.label"),
    });
    if (typeof picked === "string") setCwd(picked);
  };

  return (
    <SettingsGroup
      title={backend.name}
      description={t("settings.models.asrServer.description")}
    >
      <SettingContainer
        title={t("settings.models.asrServer.cwd.label")}
        description={t("settings.models.asrServer.cwd.description")}
        descriptionMode="inline"
        grouped={true}
        layout="stacked"
      >
        <div className="flex gap-2">
          <Input
            type="text"
            value={cwd}
            onChange={(event) => setCwd(event.target.value)}
            placeholder={t("settings.models.asrServer.cwd.placeholder")}
            className="flex-1"
          />
          <Button
            type="button"
            variant="secondary"
            onClick={browse}
            className="flex items-center gap-1.5 shrink-0"
          >
            <FolderOpen className="w-3.5 h-3.5" />
            <span>{t("settings.models.asrServer.cwd.browse")}</span>
          </Button>
        </div>
      </SettingContainer>

      <SettingContainer
        title={t("settings.models.asrServer.command.label")}
        description={t("settings.models.asrServer.command.description")}
        descriptionMode="tooltip"
        grouped={true}
        layout="stacked"
      >
        <Input
          type="text"
          value={command}
          onChange={(event) => setCommand(event.target.value)}
          placeholder={t("settings.models.asrServer.command.placeholder")}
          className="w-full font-mono text-xs"
        />
      </SettingContainer>

      <SettingContainer
        title={t("settings.models.asrServer.baseUrl.label")}
        description={t("settings.models.asrServer.baseUrl.description")}
        descriptionMode="tooltip"
        grouped={true}
        layout="stacked"
      >
        <Input
          type="text"
          value={baseUrl}
          onChange={(event) => setBaseUrl(event.target.value)}
          placeholder={t("settings.models.asrServer.baseUrl.placeholder")}
          className="w-full"
        />
      </SettingContainer>

      <SettingContainer
        title={t("settings.models.asrServer.save.label")}
        description={t("settings.models.asrServer.save.description")}
        descriptionMode="tooltip"
        grouped={true}
      >
        <div className="flex items-center gap-3">
          {error && <span className="text-xs text-red-400">{error}</span>}
          <Button
            type="button"
            variant="primary"
            onClick={save}
            disabled={!dirty || saving}
          >
            {saving
              ? t("settings.models.asrServer.save.saving")
              : t("settings.models.asrServer.save.label")}
          </Button>
        </div>
      </SettingContainer>
    </SettingsGroup>
  );
};

/**
 * Renders one editor per configured HTTP ASR backend. Absent entirely when
 * there are none, so an install that only uses the bundled Rust engines never
 * sees a pane about a Python server it does not run.
 */
export const HttpAsrServerSettings: React.FC = () => {
  const { getSetting } = useSettings();
  const backends = getSetting("http_asr_backends") ?? [];

  if (backends.length === 0) return null;

  return (
    <div className="space-y-4">
      {backends.map((backend) => (
        <BackendEditor key={backend.id} backend={backend} />
      ))}
    </div>
  );
};
