import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import type { ChatStreamEvent, ChatTurn, TurnPhase } from "./types";

const CHAT_STREAM_EVENT = "chat-stream-event";

/** Maps the server's lifecycle `status` strings onto UI phases. */
function phaseForStatus(status: string): TurnPhase {
  if (status === "loading") return "loading";
  if (status === "thinking") return "thinking";
  return "thinking";
}

function newTurn(prompt: string): ChatTurn {
  return {
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
    prompt,
    reply: "",
    thought: "",
    toolCalls: [],
    visualTargets: [],
    phase: "thinking",
  };
}

/**
 * Applies one stream event to the turn it belongs to.
 *
 * Returns a new turn rather than mutating: React needs a fresh reference to
 * re-render, and a token stream re-renders on every single frame.
 */
function applyEvent(turn: ChatTurn, event: ChatStreamEvent): ChatTurn {
  switch (event.kind) {
    case "status":
      return { ...turn, phase: phaseForStatus(event.text) };
    case "thought":
      return { ...turn, thought: turn.thought + event.text };
    case "reply":
      // First reply delta is what flips the UI out of "thinking" — the
      // model has stopped deliberating and started answering.
      return { ...turn, reply: turn.reply + event.text, phase: "replying" };
    case "tool_call":
      return { ...turn, toolCalls: [...turn.toolCalls, event.payload] };
    case "visual_target":
      return { ...turn, visualTargets: [...turn.visualTargets, event.payload] };
    case "done":
      return {
        ...turn,
        // Prefer the server's assembled reply: it is the authoritative
        // version, and using it repairs any delta the UI missed.
        reply: event.payload?.reply ?? turn.reply,
        phase: "done",
        firstTokenMs: event.payload?.first_token_ms ?? null,
        totalMs: event.payload?.total_ms ?? null,
      };
    case "error":
      return { ...turn, phase: "error", error: event.text };
    default:
      // An event kind this build does not know about. Ignored rather than
      // shown, matching the Rust client's `Unknown`.
      return turn;
  }
}

/**
 * Owns the conversation and its live stream subscription.
 *
 * The event listener is registered once for the window's lifetime and always
 * applies frames to the *last* turn, because the backend serialises turns
 * (`_turn_lock` in `server/s2s/serve_http.py`) — only one can be in flight.
 */
export function useChatStream() {
  const [turns, setTurns] = useState<ChatTurn[]>([]);
  const [isStreaming, setIsStreaming] = useState(false);
  const streamingRef = useRef(false);

  useEffect(() => {
    let disposed = false;
    const unlistenPromise = listen<ChatStreamEvent>(CHAT_STREAM_EVENT, (e) => {
      const event = e.payload;
      setTurns((prev) => {
        if (prev.length === 0) return prev;
        const last = prev[prev.length - 1];
        return [...prev.slice(0, -1), applyEvent(last, event)];
      });
      if (event.kind === "done" || event.kind === "error") {
        streamingRef.current = false;
        setIsStreaming(false);
      }
    });

    return () => {
      disposed = true;
      unlistenPromise.then((unlisten) => {
        if (disposed) unlisten();
      });
    };
  }, []);

  const send = useCallback(async (text: string) => {
    const trimmed = text.trim();
    if (!trimmed || streamingRef.current) return;

    streamingRef.current = true;
    setIsStreaming(true);
    setTurns((prev) => [...prev, newTurn(trimmed)]);

    try {
      await invoke("chat_send_message", { text: trimmed, imagePath: null });
    } catch (e) {
      // The command rejected before the stream began (assistant disabled,
      // client missing). No `error` frame will arrive, so close the turn here.
      streamingRef.current = false;
      setIsStreaming(false);
      setTurns((prev) => {
        if (prev.length === 0) return prev;
        const last = prev[prev.length - 1];
        return [
          ...prev.slice(0, -1),
          { ...last, phase: "error" as TurnPhase, error: String(e) },
        ];
      });
    }
  }, []);

  const cancel = useCallback(async () => {
    try {
      await invoke("chat_cancel");
    } catch (e) {
      console.warn("Failed to cancel chat turn", e);
    }
    // The dropped connection produces no terminal frame, so the UI closes the
    // turn itself rather than waiting for one that will never come.
    streamingRef.current = false;
    setIsStreaming(false);
    setTurns((prev) => {
      if (prev.length === 0) return prev;
      const last = prev[prev.length - 1];
      if (last.phase === "done" || last.phase === "error") return prev;
      return [...prev.slice(0, -1), { ...last, phase: "done" as TurnPhase }];
    });
  }, []);

  return { turns, isStreaming, send, cancel };
}
