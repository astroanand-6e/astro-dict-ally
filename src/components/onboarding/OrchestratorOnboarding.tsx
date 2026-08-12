import React from "react";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import { useSettings } from "../../hooks/useSettings";
import AstroLogo from "../icons/AstroLogo";
import { Button } from "../ui/Button";

interface OrchestratorOnboardingProps {
  onComplete: () => void;
}

const ORCHESTRATOR_OPTIONS = [
  "local-qwen-35b",
  "local-lfm-26b",
  "claude-subscription",
] as const;

const OrchestratorOnboarding: React.FC<OrchestratorOnboardingProps> = ({
  onComplete,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const selected = getSetting("clicky_orchestrator") ?? "local-qwen-35b";

  return (
    <div className="h-screen w-screen flex flex-col p-6 gap-6 items-center justify-center overflow-y-auto">
      <div className="flex flex-col items-center gap-2 shrink-0">
        <AstroLogo width={200} />
      </div>

      <div className="max-w-md w-full flex flex-col gap-4">
        <div className="text-center mb-2">
          <h2 className="text-xl font-semibold text-text mb-2">
            {t("onboarding.orchestrator.title")}
          </h2>
          <p className="text-text/70">
            {t("onboarding.orchestrator.description")}
          </p>
        </div>

        <div className="flex flex-col gap-3">
          {ORCHESTRATOR_OPTIONS.map((option) => {
            const isSelected = selected === option;
            return (
              <button
                key={option}
                type="button"
                onClick={() => updateSetting("clicky_orchestrator", option)}
                disabled={isUpdating("clicky_orchestrator")}
                className={`w-full text-start p-4 rounded-lg border transition-colors ${
                  isSelected
                    ? "border-logo-primary bg-logo-primary/10"
                    : "border-mid-gray/20 bg-white/5 hover:border-logo-primary/50"
                }`}
              >
                <div className="flex items-center justify-between gap-4">
                  <span className="font-medium text-text">
                    {t(`onboarding.orchestrator.options.${option}.label`)}
                  </span>
                  {isSelected && (
                    <Check className="w-5 h-5 text-logo-primary shrink-0" />
                  )}
                </div>
                <p className="text-sm text-text/60 mt-1">
                  {t(`onboarding.orchestrator.options.${option}.description`)}
                </p>
              </button>
            );
          })}
        </div>

        <div className="flex items-center justify-between mt-2">
          <button
            type="button"
            onClick={onComplete}
            className="text-sm font-medium text-text/60 hover:text-text transition-colors"
          >
            {t("onboarding.orchestrator.skip")}
          </button>
          <Button variant="primary" size="md" onClick={onComplete}>
            {t("common.continue")}
          </Button>
        </div>
      </div>
    </div>
  );
};

export default OrchestratorOnboarding;
