// ── Backend data types ──────────────────────────────────────────

export interface Conversation {
  id: string;
  title: string;
  model: string;
  created_at: string;
  updated_at: string;
}

export interface MessageRow {
  id: number;
  conversation_id: string;
  role: "system" | "user" | "assistant" | "tool";
  content: string | null;
  tool_calls: string | null;
  tool_call_id: string | null;
  usage: string | null;
  model: string | null;
  metadata?: string | null;
  created_at: string;
}

export interface ToolCall {
  id: string;
  name: string;
  arguments: string;
}

export interface TokenUsage {
  prompt_tokens: number;
  completion_tokens: number;
  total_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
}

export interface MemoryFact {
  id: number;
  content: string;
  category: string;
  confidence: number;
  source: string;
  access_count: number;
  created_at: string;
}

export interface FileRecord {
  id: string;
  conversation_id: string;
  filename: string;
  path: string;
  file_type: "code" | "document" | "data" | "image" | "report" | "other";
  size_bytes: number;
  created_at: string;
}

// ── SSE event types ─────────────────────────────────────────────

export type SseEvent =
  | { event: "stream_start" }
  | { event: "text_delta"; data: { text: string } }
  | { event: "stream_end"; data: { had_text: boolean } }
  | { event: "tool_start"; data: { name: string; args: string } }
  | {
      event: "tool_result";
      data: {
        name: string;
        output: string;
        duration_ms: number;
        is_error: boolean;
      };
    }
  | { event: "tool_blocked"; data: { name: string; reason: string } }
  | {
      event: "bash_confirm";
      data: { command: string; confirm_id: string };
    }
  | {
      event: "ask_user";
      data: { question: string; options: string[]; confirm_id: string };
    }
  | {
      event: "checkpoint";
      data: { turns: number; summary: string; confirm_id: string };
    }
  | { event: "sub_agent_start"; data: { tasks: string[] } }
  | { event: "sub_agent_update"; data: { index: number; status: string } }
  | { event: "sub_agent_done" }
  | { event: "thinking_delta"; data: { text: string } }
  | { event: "thinking_end"; data: { duration_ms: number; summary: string | null } }
  | { event: "thought"; data: { text: string } }
  | {
      event: "reflect";
      data: { observation: string; assessment: string };
    }
  | { event: "plan_start"; data: { steps: { title: string; description: string | null }[] } }
  | { event: "plan_step_update"; data: { index: number; status: string; detail: string | null } }
  | { event: "plan_complete" }
  | {
      event: "artifact";
      data: {
        id: string;
        artifact_type: string;
        title: string;
        content: string;
        language: string | null;
        version: number;
      };
    }
  | { event: "browser_screenshot"; data: { path: string } }
  | {
      event: "browser_handoff";
      data: {
        screenshot_path: string;
        url: string;
        fields: { name: string; field_type: string; label: string }[];
        confirm_id: string;
      };
    }
  | {
      event: "sandbox_output";
      data: {
        files: { path: string; file_type: string; size_bytes: number }[];
        stdout: string;
        stderr: string;
        exit_code: number;
      };
    }
  | {
      event: "turn_summary";
      data: {
        tokens_sent: number;
        tokens_recv: number;
        cache_read: number;
        tool_uses: number;
        duration_secs: number;
        cost: number;
      };
    }
  | { event: "bandit_action"; data: { action: string; confidence: number } }
  | { event: "context_update"; data: { context_pct: number } }
  | { event: "error"; data: { message: string } }
  | { event: "info"; data: { message: string } }
  | { event: "done" };
