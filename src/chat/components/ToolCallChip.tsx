import { useTranslation } from "react-i18next";
import { Wrench, AlertTriangle } from "lucide-react";

interface Props {
  call: unknown;
}

/** Best-effort name for a tool call that may be malformed. */
function toolName(call: unknown): string | null {
  if (typeof call !== "object" || call === null) return null;
  const name = (call as Record<string, unknown>).name;
  return typeof name === "string" ? name : null;
}

function isMalformed(call: unknown): boolean {
  return (
    typeof call === "object" &&
    call !== null &&
    "error" in (call as Record<string, unknown>)
  );
}

/**
 * One tool call the model emitted, as a compact chip.
 *
 * A malformed call gets its own visual treatment rather than being dropped:
 * the model tried to do something and failed to say it properly, and silently
 * hiding that makes the assistant look like it ignored the request.
 */
export function ToolCallChip({ call }: Props) {
  const { t } = useTranslation();
  const malformed = isMalformed(call);
  const name = toolName(call);

  return (
    <div
      className={`mt-1 inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] ${
        malformed
          ? "bg-amber-950/60 text-amber-300"
          : "bg-sky-950/60 text-sky-300"
      }`}
      title={JSON.stringify(call, null, 2)}
    >
      {malformed ? <AlertTriangle size={11} /> : <Wrench size={11} />}
      <span className="font-mono">
        {malformed
          ? t("chat.toolCall.malformed")
          : (name ?? t("chat.toolCall.unnamed"))}
      </span>
    </div>
  );
}
