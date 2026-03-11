import type { SseEvent } from "./types";

const BASE = import.meta.env.VITE_API_URL ?? "";

export type SseHandler = (event: SseEvent) => void;

/**
 * Connect to the SSE stream for a conversation.
 * Returns an abort function to close the connection.
 */
export function connectStream(
  conversationId: string,
  onEvent: SseHandler,
  options?: { wait?: boolean }
): () => void {
  const wait = options?.wait ? "?wait=true" : "";
  const url = `${BASE}/conversations/${conversationId}/stream${wait}`;
  const source = new EventSource(url);

  const eventTypes = [
    "stream_start",
    "text_delta",
    "stream_end",
    "tool_start",
    "tool_result",
    "tool_blocked",
    "bash_confirm",
    "ask_user",
    "checkpoint",
    "sub_agent_start",
    "sub_agent_update",
    "sub_agent_done",
    "thinking_delta",
    "thinking_end",
    "thought",
    "reflect",
    "plan_start",
    "plan_step_update",
    "plan_complete",
    "artifact",
    "browser_screenshot",
    "browser_handoff",
    "sandbox_output",
    "turn_summary",
    "bandit_action",
    "context_update",
    "error",
    "info",
    "done",
  ] as const;

  for (const type of eventTypes) {
    source.addEventListener(type, (e: MessageEvent) => {
      console.log(`[SSE] received event: ${type}`, e.data?.slice?.(0, 120));
      if (type === "done") {
        onEvent({ event: "done" });
        source.close();
        return;
      }

      try {
        // Backend sends the full SsePayload as JSON data.
        // The payload shape varies — some have nested "data", some have fields directly.
        const parsed = JSON.parse(e.data);

        // The SsePayload is tagged: { event: "...", data: { ... } }
        // But some variants like StreamStart have no data field.
        if (parsed.data !== undefined) {
          onEvent({ event: type, data: parsed.data } as SseEvent);
        } else {
          // For payloads where fields are at top level (e.g., { event: "text_delta", text: "..." })
          const { event: _evt, ...rest } = parsed;
          onEvent({ event: type, data: rest } as SseEvent);
        }
      } catch {
        onEvent({ event: type } as SseEvent);
      }
    });
  }

  // Also listen for generic "message" events in case backend sends without event: field
  source.addEventListener("message", (e: MessageEvent) => {
    console.warn("[SSE] got generic 'message' event (no event type):", e.data?.slice?.(0, 200));
  });

  source.onerror = () => {
    source.close();
  };

  return () => source.close();
}
