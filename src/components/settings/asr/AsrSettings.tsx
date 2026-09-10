import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ModelSettingsCard } from "../general/ModelSettingsCard";
import { ModelsSettings } from "../models/ModelsSettings";
import { CustomWords } from "../CustomWords";

/**
 * Stage 2 of the pipeline: audio to text.
 *
 * Composed rather than merged — `ModelsSettings` is the 400-line catalog
 * browser and stays its own component. What this adds is the two things that
 * were stranded elsewhere: the active model's language/translation settings
 * (previously on the General pane, two clicks from the model they configure)
 * and the custom-word list (previously under Advanced → Transcription).
 */
export const AsrSettings: React.FC = () => {
  const { t } = useTranslation();

  return (
    <div className="w-full space-y-6">
      <div className="max-w-3xl w-full mx-auto">
        <ModelSettingsCard />
      </div>
      <ModelsSettings />
      <div className="max-w-3xl w-full mx-auto">
        <SettingsGroup title={t("settings.asr.groups.recognition")}>
          <CustomWords descriptionMode="tooltip" grouped />
        </SettingsGroup>
      </div>
    </div>
  );
};
