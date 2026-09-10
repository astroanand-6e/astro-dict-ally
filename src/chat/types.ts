/**
 * Mirror of `ChatStreamEvent` in `src-tauri/src/managers/chat_client.rs`.
 *
 * These are hand-written rather than taken from `bindings.ts` because the
 * events arrive over Tauri's event channel, not as a command return value, so
 * tauri-specta does not generate a type for them.
 */
export type ChatStreamEvent =
  | { kind: "status"; text: string }
  | { kind: "thought"; text: string }
  | { kind: "reply"; text: string }
  | { kind: "tool_call"; payload: unknown }
  | { kind: "visual_target"; payload: unknown }
  | { kind: "done"; payload: DonePayload }
  | { kind: "error"; text: string }
  | { kind: "unknown" };

export interface DonePayload {
  reply?: string;
  thought?: string;
  tool_calls?: unknown[];
  visual_targets?: unknown[];
  first_token_ms?: number | null;
  total_ms?: number | null;
}

/** Lifecycle of one assistant turn, as the UI sees it. */
export type TurnPhase =
  | "idle"
  | "loading"
  | "thinking"
  | "replying"
  | "done"
  | "error";

export interface ChatTurn {
  id: string;
  /** What the user typed. */
  prompt: string;
  /** Speakable reply, accumulated from `reply` deltas. */
  reply: string;
  /**
   * Private deliberation, accumulated from `thought` deltas. Kept on a
   * separate field, never concatenated into `reply` — see the channel
   * separation note in `chat_client.rs`.
   */
  thought: string;
  toolCalls: unknown[];
  visualTargets: unknown[];
  phase: TurnPhase;
  /** Set only when `phase === "error"`. */
  error?: string;
  firstTokenMs?: number | null;
  totalMs?: number | null;
}
