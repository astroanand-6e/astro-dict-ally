import { useTranslation } from "react-i18next";
import { AlertCircle } from "lucide-react";
import type { ChatTurn } from "../types";
import { ThinkingDisclosure } from "./ThinkingDisclosure";
import { ToolCallChip } from "./ToolCallChip";

interface Props {
  turn: ChatTurn;
}

/** Human-readable latency, or nothing when the server did not report one. */
function formatLatency(ms: number | null | undefined): string | null {
  if (typeof ms !== "number" || !Number.isFinite(ms)) return null;
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${Math.round(ms)}ms`;
}

/** One prompt and its reply. */
export function TurnView({ turn }: Props) {
  const { t } = useTranslation();

  const waiting = turn.phase === "loading" || turn.phase === "thinking";
  const firstToken = formatLatency(turn.firstTokenMs);
  const total = formatLatency(turn.totalMs);

  return (
    <div className="flex flex-col gap-2">
      <div className="self-end max-w-[85%] rounded-2xl rounded-br-md bg-indigo-600 px-3.5 py-2 text-sm text-white">
        {turn.prompt}
      </div>

      <div className="self-start max-w-[90%]">
        {waiting && (
          <div className="flex items-center gap-2 text-xs text-slate-500">
            <span className="inline-block h-1.5 w-1.5 animate-pulse rounded-full bg-slate-500" />
            <span>
              {turn.phase === "loading"
                ? t("chat.status.loading")
                : t("chat.status.thinking")}
            </span>
          </div>
        )}

        {turn.reply && (
          <div className="whitespace-pre-wrap break-words rounded-2xl rounded-bl-md bg-slate-800 px-3.5 py-2 text-sm text-slate-100">
            {turn.reply}
            {turn.phase === "replying" && (
              // A caret while tokens are still arriving, so a pause in
              // generation reads as "still going" rather than "finished".
              <span className="ml-0.5 inline-block h-3.5 w-[2px] animate-pulse bg-slate-300 align-middle" />
            )}
          </div>
        )}

        <ThinkingDisclosure thought={turn.thought} />

        {turn.toolCalls.length > 0 && (
          <div className="flex flex-wrap gap-1">
            {turn.toolCalls.map((call, i) => (
              <ToolCallChip key={i} call={call} />
            ))}
          </div>
        )}

        {turn.phase === "error" && (
          <div className="mt-1 flex items-start gap-1.5 rounded-lg bg-red-950/60 px-3 py-2 text-xs text-red-300">
            <AlertCircle size={13} className="mt-px shrink-0" />
            <span className="break-words">{turn.error}</span>
          </div>
        )}

        {turn.phase === "done" && (firstToken || total) && (
          <div className="mt-1 font-mono text-[10px] text-slate-600">
            {firstToken && (
              <span>{t("chat.latency.firstToken", { value: firstToken })}</span>
            )}
            {firstToken && total && <span> · </span>}
            {total && <span>{t("chat.latency.total", { value: total })}</span>}
          </div>
        )}
      </div>
    </div>
  );
}
