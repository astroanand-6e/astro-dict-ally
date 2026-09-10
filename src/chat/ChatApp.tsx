import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { MessageSquare } from "lucide-react";
import { useChatStream } from "./useChatStream";
import { TurnView } from "./components/TurnView";
import { Composer } from "./components/Composer";

/**
 * Surface B — the assistant.
 *
 * Deliberately does not look like the dictation overlay. Per
 * `docs/PRODUCT-SURFACES.md` (T-092) the two surfaces must be tellable apart
 * at a glance, because the failure mode of a shared look is a user dictating
 * into the assistant or asking a question into a text field.
 */
export default function ChatApp() {
  const { t } = useTranslation();
  const { turns, isStreaming, send, cancel } = useChatStream();
  const bottomRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    // Follow the stream. `turns` changes on every token, so this keeps the
    // newest text in view as it is generated, not only when a turn ends.
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [turns]);

  return (
    <div className="flex h-full flex-col bg-slate-950 text-slate-100">
      <header className="flex items-center gap-2 border-b border-slate-800 px-4 py-2.5">
        <MessageSquare size={15} className="text-indigo-400" />
        <span className="text-sm font-medium">{t("chat.title")}</span>
        {isStreaming && (
          <span className="ml-auto text-[11px] text-indigo-400">
            {t("chat.status.streaming")}
          </span>
        )}
      </header>

      <main className="flex-1 space-y-4 overflow-y-auto px-4 py-4">
        {turns.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-1 text-center">
            <p className="text-sm text-slate-400">{t("chat.empty.title")}</p>
            <p className="max-w-[280px] text-xs text-slate-600">
              {t("chat.empty.hint")}
            </p>
          </div>
        ) : (
          turns.map((turn) => <TurnView key={turn.id} turn={turn} />)
        )}
        <div ref={bottomRef} />
      </main>

      <Composer isStreaming={isStreaming} onSend={send} onCancel={cancel} />
    </div>
  );
}
