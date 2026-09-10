import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Brain } from "lucide-react";

interface Props {
  thought: string;
}

/**
 * The model's private deliberation, collapsed by default.
 *
 * Shown at all rather than hidden because a 12B model on a laptop takes
 * seconds to think, and a user staring at a spinner deserves to know it is
 * working. Collapsed by default because deliberation is not the answer, and
 * visually equal weight would invite reading it as one.
 */
export function ThinkingDisclosure({ thought }: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

  if (!thought.trim()) return null;

  return (
    <div className="mt-1 text-xs">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        className="flex items-center gap-1 text-slate-500 hover:text-slate-300 transition-colors"
      >
        <ChevronRight
          size={12}
          className={`transition-transform ${open ? "rotate-90" : ""}`}
        />
        <Brain size={12} />
        <span>{t("chat.thinking.label")}</span>
      </button>
      {open && (
        <pre className="mt-1 whitespace-pre-wrap break-words rounded-md bg-slate-900/60 p-2 font-mono text-[11px] leading-relaxed text-slate-400">
          {thought}
        </pre>
      )}
    </div>
  );
}
