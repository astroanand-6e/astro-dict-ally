import { useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { Send, Square } from "lucide-react";

interface Props {
  isStreaming: boolean;
  onSend: (text: string) => void;
  onCancel: () => void;
}

/** The input row: send while idle, cancel while a turn is in flight. */
export function Composer({ isStreaming, onSend, onCancel }: Props) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState("");

  const submit = () => {
    if (isStreaming || !draft.trim()) return;
    onSend(draft);
    setDraft("");
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    // Enter sends, Shift+Enter newlines — the convention for a chat box, and
    // the opposite would surprise every user who has used one before.
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      submit();
    }
  };

  return (
    <div className="flex items-end gap-2 border-t border-slate-800 bg-slate-950/80 p-3">
      <textarea
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={onKeyDown}
        rows={1}
        placeholder={t("chat.composer.placeholder")}
        aria-label={t("chat.composer.placeholder")}
        className="max-h-32 min-h-[38px] flex-1 resize-none rounded-xl border border-slate-800 bg-slate-900 px-3 py-2 text-sm text-slate-100 outline-none placeholder:text-slate-600 focus:border-indigo-600"
      />
      {isStreaming ? (
        <button
          type="button"
          onClick={onCancel}
          title={t("chat.composer.stop")}
          aria-label={t("chat.composer.stop")}
          className="flex h-[38px] w-[38px] items-center justify-center rounded-xl bg-red-600 text-white hover:bg-red-500"
        >
          <Square size={15} fill="currentColor" />
        </button>
      ) : (
        <button
          type="button"
          onClick={submit}
          disabled={!draft.trim()}
          title={t("chat.composer.send")}
          aria-label={t("chat.composer.send")}
          className="flex h-[38px] w-[38px] items-center justify-center rounded-xl bg-indigo-600 text-white disabled:opacity-40 hover:bg-indigo-500"
        >
          <Send size={15} />
        </button>
      )}
    </div>
  );
}
