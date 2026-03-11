import type { Conversation, FileRecord, MemoryFact, MessageRow } from "./types";

// In dev, Vite proxy forwards /conversations/* to backend.
// In production, set VITE_API_URL to the backend origin.
const BASE = import.meta.env.VITE_API_URL ?? "";

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${BASE}${path}`, {
    headers: { "Content-Type": "application/json" },
    ...init,
  });
  if (!res.ok) {
    const text = await res.text().catch(() => res.statusText);
    throw new Error(`${res.status}: ${text}`);
  }
  if (res.status === 204) return undefined as T;
  // 202 Accepted now returns JSON body (e.g. run_id from send_message)
  if (res.status === 202) return res.json();
  return res.json();
}

// ── Conversations ───────────────────────────────────────────────

export function listConversations(
  limit = 50,
  offset = 0
): Promise<Conversation[]> {
  return request(`/conversations?limit=${limit}&offset=${offset}`);
}

export function createConversation(
  model?: string
): Promise<Conversation> {
  return request("/conversations", {
    method: "POST",
    body: JSON.stringify({ model: model ?? undefined }),
  });
}

export function getConversation(
  id: string
): Promise<{ conversation: Conversation; messages: MessageRow[] }> {
  return request(`/conversations/${id}`);
}

export function deleteConversation(id: string): Promise<void> {
  return request(`/conversations/${id}`, { method: "DELETE" });
}

// ── Messages ────────────────────────────────────────────────────

export function sendMessage(
  conversationId: string,
  content: string
): Promise<{ run_id: string; status: string }> {
  return request(`/conversations/${conversationId}/messages`, {
    method: "POST",
    body: JSON.stringify({ content }),
  });
}

// ── Runs ───────────────────────────────────────────────────────

/** Fetch the latest run state for a conversation.
 *  Returns null if no run exists (404). */
export async function getActiveRun(
  conversationId: string
): Promise<Run | null> {
  try {
    return await request<Run>(`/conversations/${conversationId}/run`);
  } catch {
    return null;
  }
}

export interface Run {
  id: string;
  conversation_id: string;
  status: "queued" | "thinking" | "tool_running" | "awaiting_user" | "completed" | "failed";
  current_tool: string | null;
  tool_args: string | null;
  screenshot_path: string | null;
  tokens_sent: number;
  tokens_recv: number;
  tool_count: number;
  error_message: string | null;
  created_at: string;
  updated_at: string;
  completed_at: string | null;
}

// ── Run Events ────────────────────────────────────────────────

export function getRunEvents(
  conversationId: string,
  opts?: { runId?: string; active?: boolean }
): Promise<any[]> {
  const params = new URLSearchParams();
  if (opts?.runId) params.set("run_id", opts.runId);
  if (opts?.active !== undefined) params.set("active", String(opts.active));
  const qs = params.toString();
  return request(`/conversations/${conversationId}/run-events${qs ? `?${qs}` : ""}`);
}

export function sendToolResponse(
  conversationId: string,
  confirmId: string,
  response: string
): Promise<void> {
  return request(`/conversations/${conversationId}/tool-response`, {
    method: "POST",
    body: JSON.stringify({ confirm_id: confirmId, response }),
  });
}

// ── Files ───────────────────────────────────────────────────────

export function listConversationFiles(
  conversationId: string
): Promise<FileRecord[]> {
  return request(`/conversations/${conversationId}/files`);
}

export function listLibrary(
  limit = 50,
  offset = 0
): Promise<FileRecord[]> {
  return request(`/library?limit=${limit}&offset=${offset}`);
}

// ── Memory ──────────────────────────────────────────────────────

export function listMemory(
  limit = 50,
  offset = 0
): Promise<MemoryFact[]> {
  return request(`/memory?limit=${limit}&offset=${offset}`);
}

export function createMemory(
  content: string,
  category = "general"
): Promise<{ message: string }> {
  return request("/memory", {
    method: "POST",
    body: JSON.stringify({ content, category }),
  });
}

export function updateMemory(
  id: number,
  content: string
): Promise<void> {
  return request(`/memory/${id}`, {
    method: "PUT",
    body: JSON.stringify({ content }),
  });
}

export function deleteMemory(id: number): Promise<void> {
  return request(`/memory/${id}`, { method: "DELETE" });
}

// ── Models ──────────────────────────────────────────────────────

export function getModels(): Promise<{
  default_model: string;
  utility_model: string;
}> {
  return request("/models");
}
