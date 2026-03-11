import React, { useState, useEffect, useRef, useCallback, memo } from "react";
import { useParams, useNavigate, useLocation } from "react-router-dom";
import {
  Send,
  Plus,
  PanelLeft,
  PanelRight,
  Sparkles,
  Terminal,
  X,
  User,
  Loader2,
  Check,
  AlertTriangle,
  Brain,
  FileCode,
  Globe,
  Copy,
  Download,
  Play,
  Circle,
  Search,
  GitBranch,
  Database,
} from "lucide-react";
import Sidebar from "../../components/sidebar/sidebar";
import Markdown from "../../components/markdown/markdown";
import {
  listConversations,
  createConversation,
  deleteConversation,
  sendMessage,
  sendToolResponse,
  getConversation,
  getActiveRun,
  getRunEvents,
} from "../../api/client";
import type { Run } from "../../api/client";
import { connectStream } from "../../api/sse";
import type { Conversation as ConversationType, SseEvent } from "../../api/types";

// ── Chat message types ──────────────────────────────────────────

/** A single segment within an assistant turn — either a tool execution or text. */
interface ToolSegment {
  type: "tool";
  name: string;
  args: string;
  description: string;
  outputBrief: string;
  fullOutput: string;
  duration: number;
  isError: boolean;
}

interface TextSegment {
  type: "text";
  content: string;
}

interface ArtifactSegment {
  type: "artifact";
  id: string;
  artifactType: string;
  title: string;
  content: string;
  language: string | null;
  version: number;
}

type AssistantSegment = ToolSegment | TextSegment | ArtifactSegment;

interface ChatMessage {
  id: string;
  role: "user" | "assistant" | "info" | "error";
  content: string;
  /** Ordered segments for assistant messages: tools and text in chronological order. */
  segments?: AssistantSegment[];
  isStreaming?: boolean;
}

interface PendingConfirm {
  type: "bash" | "ask_user" | "checkpoint" | "browser_handoff";
  confirmId: string;
  command?: string;
  question?: string;
  options?: string[];
  summary?: string;
  turns?: number;
  screenshotPath?: string;
  url?: string;
  fields?: { name: string; field_type: string; label: string }[];
}

// ── Computer View types ─────────────────────────────────────────

interface ComputerLog {
  time: string;
  text: string;
  type: "info" | "error" | "success" | "command" | "pending";
}

interface ComputerContent {
  type: "terminal" | "file" | "browser" | "artifact";
  title: string;
  data: {
    logs?: ComputerLog[];
    filename?: string;
    language?: string;
    code?: string;
    url?: string;
    content?: string;
    // Artifact-specific
    artifactId?: string;
    artifactType?: string;
    version?: number;
    versions?: { version: number; content: string }[];
  };
}

// ── Artifact types ──────────────────────────────────────────────

interface Artifact {
  id: string;
  type: string;
  title: string;
  content: string;
  language: string | null;
  version: number;
  versions: { version: number; content: string }[];
}

// ── Tool output brief generator ─────────────────────────────────

function generateOutputBrief(name: string, output: string, isError: boolean): string {
  if (isError) {
    const firstLine = output.split("\n")[0]?.trim() ?? "Error";
    return firstLine.length > 120 ? firstLine.slice(0, 117) + "..." : firstLine;
  }
  const lines = output.split("\n").filter((l) => l.trim());
  switch (name) {
    case "list_files": {
      const count = lines.length;
      return count > 0 ? `${count} files found` : "Empty directory";
    }
    case "read_file": {
      const lineCount = output.split("\n").length;
      const heading = lines.find((l) => l.startsWith("//") || l.startsWith("#") || l.startsWith("///"));
      return heading ? `${lineCount} lines · ${heading.replace(/^[/#\s]+/, "").slice(0, 60)}` : `${lineCount} lines`;
    }
    case "write_file": {
      const m = output.match(/Written to (.+)/);
      return m ? `Wrote ${m[1].split("/").pop()}` : lines[0]?.slice(0, 100) ?? "File written";
    }
    case "code_edit": {
      return lines[0]?.slice(0, 100) ?? "File edited";
    }
    case "grep_search": {
      const matchCount = lines.length;
      return matchCount > 0 ? `${matchCount} matches` : "No matches";
    }
    case "web_search": {
      const resultLines = lines.filter((l) => l.startsWith("- ") || l.startsWith("* "));
      return resultLines.length > 0 ? `${resultLines.length} results` : lines[0]?.slice(0, 100) ?? "Search complete";
    }
    case "web_fetch": {
      const titleLine = lines.find((l) => l.startsWith("Title:") || l.startsWith("Page:"));
      return titleLine?.replace(/^(Title|Page):\s*/, "").slice(0, 100) ?? lines[0]?.slice(0, 100) ?? "Page fetched";
    }
    case "bash": {
      const first = lines[0]?.slice(0, 100);
      return first ?? "Command executed";
    }
    default: {
      const first = lines[0]?.slice(0, 100);
      return first ?? "Completed";
    }
  }
}

// ── Tool metadata ───────────────────────────────────────────────

interface ToolMeta {
  label: string;
  icon: "globe" | "terminal" | "file" | "search" | "code" | "brain" | "git" | "database" | "default";
  color: string;
  bg: string;
  description: (args?: string) => string;
}

const TOOL_META: Record<string, ToolMeta> = {
  web_search: {
    label: "Web Search",
    icon: "globe",
    color: "#2563eb",
    bg: "#eff6ff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.query) return `Searching: "${p.query}"`; } catch {}
      }
      return "Searching the web";
    },
  },
  web_fetch: {
    label: "Browser",
    icon: "globe",
    color: "#2563eb",
    bg: "#eff6ff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.url) return `Fetching: ${p.url}`; } catch {}
      }
      return "Fetching web content";
    },
  },
  browser_open: {
    label: "Browser",
    icon: "globe",
    color: "#2563eb",
    bg: "#eff6ff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.url) return `Opening: ${p.url}`; } catch {}
      }
      return "Opening browser";
    },
  },
  browser_action: {
    label: "Browser Action",
    icon: "globe",
    color: "#2563eb",
    bg: "#eff6ff",
    description: (args) => {
      if (args) {
        try {
          const p = JSON.parse(args);
          if (p.action === "click") return `Clicking: ${p.selector || p.text || "element"}`;
          if (p.action === "type") return `Typing: "${(p.text || "").slice(0, 50)}"`;
          if (p.action === "scroll") return "Scrolling page";
          if (p.action === "screenshot") return "Taking screenshot";
          if (p.action === "wait") return "Waiting for page";
          if (p.action) return `Browser: ${p.action}`;
        } catch {}
      }
      return "Interacting with browser";
    },
  },
  browser_close: {
    label: "Browser",
    icon: "globe",
    color: "#2563eb",
    bg: "#eff6ff",
    description: () => "Closing browser",
  },
  bash: {
    label: "Terminal",
    icon: "terminal",
    color: "#16a34a",
    bg: "#f0fdf4",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.command) return `$ ${p.command.slice(0, 80)}`; } catch {}
      }
      return "Running command";
    },
  },
  read_file: {
    label: "Read File",
    icon: "file",
    color: "#9333ea",
    bg: "#f3e8ff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.path) return `Reading: ${p.path.split("/").pop()}`; } catch {}
      }
      return "Reading file";
    },
  },
  write_file: {
    label: "Write File",
    icon: "file",
    color: "#9333ea",
    bg: "#f3e8ff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.path) return `Writing: ${p.path.split("/").pop()}`; } catch {}
      }
      return "Writing file";
    },
  },
  code_edit: {
    label: "Edit Code",
    icon: "code",
    color: "#9333ea",
    bg: "#f3e8ff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.path) return `Editing: ${p.path.split("/").pop()}`; } catch {}
      }
      return "Editing code";
    },
  },
  grep_search: {
    label: "Search Code",
    icon: "search",
    color: "#0891b2",
    bg: "#ecfeff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.pattern) return `Searching: "${p.pattern}"`; } catch {}
      }
      return "Searching codebase";
    },
  },
  glob_search: {
    label: "Find Files",
    icon: "search",
    color: "#0891b2",
    bg: "#ecfeff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.pattern) return `Finding: ${p.pattern}`; } catch {}
      }
      return "Finding files";
    },
  },
  git: {
    label: "Git",
    icon: "git",
    color: "#ea580c",
    bg: "#fff7ed",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.command) return `git ${p.command}`; } catch {}
      }
      return "Running git";
    },
  },
  clickhouse_query: {
    label: "Database",
    icon: "database",
    color: "#d97706",
    bg: "#fef3c7",
    description: () => "Querying database",
  },
  schema_discover: {
    label: "Schema",
    icon: "database",
    color: "#d97706",
    bg: "#fef3c7",
    description: () => "Discovering schema",
  },
  http_request: {
    label: "HTTP",
    icon: "globe",
    color: "#2563eb",
    bg: "#eff6ff",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.url) return `${(p.method || "GET").toUpperCase()} ${p.url}`; } catch {}
      }
      return "Making HTTP request";
    },
  },
  think: {
    label: "Thinking",
    icon: "brain",
    color: "#6b7280",
    bg: "#f3f4f6",
    description: () => "Reasoning internally",
  },
  reflect: {
    label: "Reflect",
    icon: "brain",
    color: "#6b7280",
    bg: "#f3f4f6",
    description: () => "Self-assessing progress",
  },
  spawn_agent: {
    label: "Sub-Agent",
    icon: "brain",
    color: "#6b7280",
    bg: "#f3f4f6",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.task) return `Delegating: ${p.task.slice(0, 60)}`; } catch {}
      }
      return "Spawning sub-agent";
    },
  },
  load_skill: {
    label: "Skill",
    icon: "brain",
    color: "#6b7280",
    bg: "#f3f4f6",
    description: (args) => {
      if (args) {
        try { const p = JSON.parse(args); if (p.name) return `Loading skill: ${p.name}`; } catch {}
      }
      return "Loading skill";
    },
  },
  ask_user: {
    label: "Question",
    icon: "brain",
    color: "#6b7280",
    bg: "#f3f4f6",
    description: () => "Asking for input",
  },
};

function getToolMeta(name: string): ToolMeta {
  return TOOL_META[name] || {
    label: name.replace(/_/g, " ").replace(/\b\w/g, (c) => c.toUpperCase()),
    icon: "default",
    color: "#52525b",
    bg: "#f4f4f5",
    description: () => `Running ${name}`,
  };
}

function getToolIcon(icon: ToolMeta["icon"], className: string) {
  switch (icon) {
    case "globe": return <Globe className={className} />;
    case "terminal": return <Terminal className={className} />;
    case "file": return <FileCode className={className} />;
    case "search": return <Search className={className} />;
    case "code": return <FileCode className={className} />;
    case "brain": return <Brain className={className} />;
    case "git": return <GitBranch className={className} />;
    case "database": return <Database className={className} />;
    default: return <Play className={className} />;
  }
}

/** Lightweight streaming text renderer — avoids expensive Markdown re-parsing during streaming.
 *  Renders with whitespace preservation and a blinking cursor. Switches to full
 *  Markdown only after streaming ends (handled by the caller). */
const StreamingText = React.memo(({ content }: { content: string }) => (
  <div className="whitespace-pre-wrap break-words">
    {content}
    <span className="inline-block w-[6px] h-[18px] bg-zinc-400 ml-0.5 align-middle animate-pulse rounded-sm" />
  </div>
));

/** Find the index of the last assistant message that's still streaming */
function findLastStreamingAssistant(msgs: ChatMessage[]): number {
  for (let i = msgs.length - 1; i >= 0; i--) {
    if (msgs[i].role === "assistant" && msgs[i].isStreaming) return i;
  }
  return -1;
}

/** Find the last assistant message (streaming or not) */
function findLastAssistant(msgs: ChatMessage[]): number {
  for (let i = msgs.length - 1; i >= 0; i--) {
    if (msgs[i].role === "assistant") return i;
  }
  return -1;
}

/** Strip <plan>...</plan> blocks from assistant text for display. */
function stripPlanBlocks(text: string): string {
  return text.replace(/<plan>[\s\S]*?<\/plan>/gi, "").trim();
}

/** Push a segment onto the last assistant message's segments array. Returns updated array. */
function pushSegment(msgs: ChatMessage[], segment: AssistantSegment): ChatMessage[] {
  const idx = findLastAssistant(msgs);
  if (idx < 0) return msgs;
  const msg = msgs[idx];
  const newSegs = [...(msg.segments ?? []), segment];
  const updated = [...msgs];
  updated[idx] = { ...msg, segments: newSegs };
  return updated;
}

/** Reconstruct ChatMessage[] with segments from DB rows (conversation reload). */
interface DbRow {
  id: number;
  role: string;
  content: string | null;
  tool_calls?: string | null;
  tool_call_id?: string | null;
  metadata?: string | null;
}

function reconstructMessages(rows: DbRow[]): ChatMessage[] {
  const chatMsgs: ChatMessage[] = [];

  // Build map: tool_call_id → tool info from assistant messages
  const callIdToInfo: Record<string, { name: string; args: string }> = {};
  for (const row of rows) {
    if (row.role === "assistant" && row.tool_calls) {
      try {
        const calls = JSON.parse(row.tool_calls) as Array<{ id: string; name: string; arguments?: string }>;
        for (const call of calls) {
          callIdToInfo[call.id] = { name: call.name, args: call.arguments ?? "" };
        }
      } catch {}
    }
  }

  for (const row of rows) {
    if (row.role === "system") continue;
    if (row.role === "user") {
      chatMsgs.push({ id: String(row.id), role: "user", content: row.content ?? "" });
    } else if (row.role === "assistant") {
      // Check if previous assistant message has no text — merge tool results into one thread
      const prevIdx = chatMsgs.length > 0 ? chatMsgs.length - 1 : -1;
      const prevMsg = prevIdx >= 0 ? chatMsgs[prevIdx] : null;
      const cleaned = stripPlanBlocks(row.content ?? "");
      if (prevMsg && prevMsg.role === "assistant" && !prevMsg.content) {
        // Merge: update the existing assistant message instead of creating a new one
        chatMsgs[prevIdx] = {
          ...prevMsg,
          content: cleaned,
        };
      } else {
        chatMsgs.push({ id: String(row.id), role: "assistant", content: cleaned, segments: [] });
      }
    } else if (row.role === "tool") {
      // Parse metadata if available (stored by enriched persistence)
      let toolMeta: { name?: string; duration_ms?: number; is_error?: boolean; args_summary?: string } = {};
      if (row.metadata) {
        try { toolMeta = JSON.parse(row.metadata); } catch {}
      }

      // Resolve tool info from metadata or from assistant tool_calls
      const resolved = row.tool_call_id ? callIdToInfo[row.tool_call_id] : undefined;
      const toolName = toolMeta.name ?? resolved?.name ?? "tool";
      const toolArgs = toolMeta.args_summary ?? resolved?.args ?? "";
      const output = row.content ?? "";
      const meta = getToolMeta(toolName);
      const toolSeg: ToolSegment = {
        type: "tool",
        name: toolName,
        args: toolArgs,
        description: meta.description(toolArgs),
        outputBrief: generateOutputBrief(toolName, output, toolMeta.is_error ?? false),
        fullOutput: output,
        duration: toolMeta.duration_ms ?? 0,
        isError: toolMeta.is_error ?? false,
      };
      // Find the last assistant message to attach this segment
      const lastAssistantIdx = findLastAssistant(chatMsgs);
      if (lastAssistantIdx >= 0) {
        const msg = chatMsgs[lastAssistantIdx];
        chatMsgs[lastAssistantIdx] = {
          ...msg,
          segments: [...(msg.segments ?? []), toolSeg],
        };
      }
    }
  }

  // For assistant messages with content, ensure there's a trailing text segment
  for (let i = 0; i < chatMsgs.length; i++) {
    const msg = chatMsgs[i];
    if (msg.role === "assistant" && msg.content) {
      const segs = msg.segments ?? [];
      // Add text segment at the end (after any tool segments)
      chatMsgs[i] = {
        ...msg,
        segments: [...segs, { type: "text" as const, content: msg.content }],
      };
    }
  }

  return chatMsgs;
}

// File tools that should show file view
const FILE_TOOLS = ["read_file", "write_file", "code_edit"];
const WEB_TOOLS = ["web_fetch", "web_search", "browser_open", "browser_action", "browser_close"];

function nowTime(): string {
  return new Date().toLocaleTimeString("en-US", {
    hour12: false,
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

function detectLanguage(filename: string): string {
  const ext = filename.split(".").pop()?.toLowerCase() ?? "";
  const map: Record<string, string> = {
    rs: "Rust", ts: "TypeScript", tsx: "TypeScript React", js: "JavaScript",
    jsx: "JavaScript React", py: "Python", go: "Go", rb: "Ruby",
    java: "Java", c: "C", cpp: "C++", h: "C Header", css: "CSS",
    html: "HTML", json: "JSON", yaml: "YAML", yml: "YAML",
    toml: "TOML", md: "Markdown", sql: "SQL", sh: "Shell",
    bash: "Bash", zsh: "Zsh", dockerfile: "Dockerfile",
  };
  return map[ext] || ext.toUpperCase() || "Text";
}

function normalizeRunEvent(payload: any): SseEvent | null {
  if (!payload || typeof payload.event !== "string") return null;
  if (payload.data !== undefined) {
    return { event: payload.event, data: payload.data } as SseEvent;
  }
  return { event: payload.event } as SseEvent;
}

// ── Empty Computer State ────────────────────────────────────────

const EmptyComputerState = () => (
  <div className="h-full flex items-center justify-center p-6">
    <div className="text-center max-w-[240px]">
      <div
        className="w-16 h-16 rounded-2xl flex items-center justify-center mx-auto mb-4"
        style={{ backgroundColor: "#f4f4f5" }}
      >
        <Terminal className="w-8 h-8 text-zinc-400" />
      </div>
      <p className="text-sm font-medium text-zinc-600 mb-2">Computer</p>
      <p className="text-xs text-zinc-400 leading-relaxed">
        Tool executions, code artifacts, and web lookups appear here in
        real-time as the agent works
      </p>
    </div>
  </div>
);

// ── Terminal View ───────────────────────────────────────────────

const TerminalView = ({
  logs,
  title,
  isLive,
}: {
  logs: ComputerLog[];
  title: string;
  isLive: boolean;
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [logs]);

  const getColor = (type: string) => {
    switch (type) {
      case "success": return "text-emerald-400";
      case "error": return "text-red-400";
      case "command": return "text-blue-400";
      case "pending": return "text-yellow-400";
      default: return "text-zinc-300";
    }
  };

  return (
    <div className="h-full flex flex-col">
      <div
        className="flex items-center justify-between px-4 py-3 border-b"
        style={{ borderColor: "#e5e5e5", backgroundColor: "#ffffff" }}
      >
        <div className="flex items-center gap-3">
          <div
            className="w-8 h-8 rounded-lg flex items-center justify-center"
            style={{ backgroundColor: "#171717" }}
          >
            <Terminal className="w-4 h-4 text-white" />
          </div>
          <div>
            <p className="text-sm font-medium text-zinc-900">{title}</p>
            <p className="text-xs text-zinc-500">
              {isLive ? "Live execution" : "Task execution"}
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          {isLive && (
            <span className="flex items-center gap-1.5 px-2 py-1 rounded-full text-[11px] font-medium bg-emerald-50 text-emerald-600">
              <Circle className="w-2 h-2 fill-emerald-500 text-emerald-500" />
              Live
            </span>
          )}
        </div>
      </div>

      <div
        ref={scrollRef}
        className="flex-1 overflow-auto font-mono text-[13px] p-4"
        style={{ backgroundColor: "#0d0d0d" }}
      >
        {logs.map((log, i) => (
          <div key={i} className="flex gap-3 mb-1.5">
            <span className="text-zinc-600 flex-shrink-0 text-[11px] mt-0.5">
              {log.time}
            </span>
            <span className={`${getColor(log.type)} leading-relaxed break-all`}>
              {log.type === "command" ? `$ ${log.text}` : log.text}
            </span>
          </div>
        ))}
        {isLive && (
          <div className="flex items-center gap-2 mt-3 pt-2 border-t border-zinc-800">
            <span className="text-emerald-500">$</span>
            <span className="text-zinc-500 animate-pulse">_</span>
          </div>
        )}
        {!isLive && logs.length > 0 && (
          <div className="mt-3 pt-2 border-t border-zinc-800">
            <span className="text-zinc-600 text-[11px]">— execution complete —</span>
          </div>
        )}
      </div>
    </div>
  );
};

// ── Template variable resolver ──────────────────────────────────

function resolveTemplateVars(text: string): string {
  const now = new Date();
  const fmt = (d: Date) => d.toISOString().split("T")[0];
  const addMonths = (d: Date, n: number) => {
    const r = new Date(d);
    r.setMonth(r.getMonth() + n);
    return r;
  };
  return text
    .replace(/\{\{\s*current_date\s*\}\}/gi, fmt(now))
    .replace(/\{\{\s*yesterday\s*\}\}/gi, fmt(new Date(now.getTime() - 86400000)))
    .replace(/\{\{\s*current_date\s*\|\s*date_add:\s*(\d+)\s*months?\s*\}\}/gi, (_, n) => fmt(addMonths(now, parseInt(n))))
    .replace(/\{\{\s*current_date\s*\|\s*date_sub:\s*(\d+)\s*months?\s*\}\}/gi, (_, n) => fmt(addMonths(now, -parseInt(n))))
    .replace(/\{\{[^}]*\}\}/g, ""); // Strip any remaining unresolved templates
}

// ── File View ───────────────────────────────────────────────────

const FileView = ({
  filename,
  language,
  code,
}: {
  filename: string;
  language: string;
  code: string;
}) => {
  const [copied, setCopied] = useState(false);
  const isMarkdown = /^(Markdown|MD)$/i.test(language) || /\.md$/i.test(filename);
  const [viewMode, setViewMode] = useState<"preview" | "source">(isMarkdown ? "preview" : "source");

  const handleCopy = () => {
    navigator.clipboard.writeText(code);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  return (
    <div className="h-full flex flex-col">
      <div
        className="flex items-center justify-between px-4 py-3 border-b"
        style={{ borderColor: "#e5e5e5", backgroundColor: "#ffffff" }}
      >
        <div className="flex items-center gap-3">
          <div
            className="w-8 h-8 rounded-lg flex items-center justify-center"
            style={{ backgroundColor: "#f4f4f5" }}
          >
            <FileCode className="w-4 h-4 text-zinc-600" />
          </div>
          <div>
            <p className="text-sm font-medium text-zinc-900">{filename}</p>
            <p className="text-xs text-zinc-500">{language}</p>
          </div>
        </div>
        <div className="flex items-center gap-1">
          {isMarkdown && (
            <div
              className="flex items-center rounded-lg overflow-hidden border mr-1"
              style={{ borderColor: "#e5e5e5" }}
            >
              <button
                onClick={() => setViewMode("preview")}
                className="px-2.5 py-1 text-[11px] font-medium transition-colors"
                style={{
                  backgroundColor: viewMode === "preview" ? "#171717" : "#ffffff",
                  color: viewMode === "preview" ? "#ffffff" : "#71717a",
                }}
              >
                Preview
              </button>
              <button
                onClick={() => setViewMode("source")}
                className="px-2.5 py-1 text-[11px] font-medium transition-colors"
                style={{
                  backgroundColor: viewMode === "source" ? "#171717" : "#ffffff",
                  color: viewMode === "source" ? "#ffffff" : "#71717a",
                }}
              >
                Source
              </button>
            </div>
          )}
          <button
            onClick={handleCopy}
            className="p-2 rounded-lg hover:bg-zinc-100 transition-colors"
          >
            {copied ? (
              <Check className="w-4 h-4 text-emerald-500" />
            ) : (
              <Copy className="w-4 h-4 text-zinc-500" />
            )}
          </button>
          <button className="p-2 rounded-lg hover:bg-zinc-100 transition-colors">
            <Download className="w-4 h-4 text-zinc-500" />
          </button>
        </div>
      </div>

      {viewMode === "preview" && isMarkdown ? (
        <div
          className="flex-1 overflow-auto px-6 py-5 text-[15px] leading-relaxed"
          style={{ backgroundColor: "#ffffff", color: "#171717" }}
        >
          <Markdown content={resolveTemplateVars(code)} />
        </div>
      ) : (
        <div
          className="flex-1 overflow-auto p-4 font-mono text-[13px] leading-relaxed"
          style={{ backgroundColor: "#0d0d0d" }}
        >
          <pre className="text-zinc-300 whitespace-pre-wrap">{code}</pre>
        </div>
      )}
    </div>
  );
};

// ── Browser View ────────────────────────────────────────────────

/** Parse browser tool output to extract structured info */
function parseBrowserOutput(content: string): {
  pageTitle?: string;
  pageUrl?: string;
  screenshot?: string;
  textContent?: string;
} {
  const result: ReturnType<typeof parseBrowserOutput> = {};

  // Extract page title: "Page: Buea City Guide (Cameroon, 2026)"
  const titleMatch = content.match(/^Page:\s*(.+)$/m);
  if (titleMatch) result.pageTitle = titleMatch[1].trim();

  // Extract URL
  const urlMatch = content.match(/^URL:\s*(https?:\/\/.+)$/m);
  if (urlMatch) result.pageUrl = urlMatch[1].trim();

  // Extract screenshot path
  const ssMatch = content.match(/Screenshot:\s*(.+\.png)/i);
  if (ssMatch) result.screenshot = ssMatch[1].trim();

  // Extract content section (after "--- Content ---" or similar)
  const contentMatch = content.match(/---+\s*Content\s*---+([\s\S]*)/i);
  if (contentMatch) {
    result.textContent = contentMatch[1].trim();
  } else if (!result.screenshot) {
    // If no structured format, use the whole content minus metadata lines
    const lines = content.split("\n").filter(
      (l) => !l.startsWith("Page:") && !l.startsWith("URL:") && !l.startsWith("Screenshot:")
    );
    const text = lines.join("\n").trim();
    if (text) result.textContent = text;
  }

  return result;
}

const BrowserView = ({
  url,
  title,
  content,
}: {
  url: string;
  title: string;
  content?: string;
}) => {
  const parsed = content ? parseBrowserOutput(content) : null;
  const displayUrl = parsed?.pageUrl || url;
  const displayTitle = parsed?.pageTitle || title;
  const BASE = import.meta.env.VITE_API_URL ?? "";
  const [imgFailed, setImgFailed] = useState(false);
  const prevScreenshot = useRef(parsed?.screenshot);
  if (parsed?.screenshot !== prevScreenshot.current) {
    prevScreenshot.current = parsed?.screenshot;
    if (imgFailed) setImgFailed(false);
  }

  return (
    <div className="h-full flex flex-col">
      {/* URL bar */}
      <div
        className="flex items-center gap-2 px-4 py-2.5 border-b"
        style={{ borderColor: "#e5e5e5" }}
      >
        <div className="flex items-center gap-1.5 flex-shrink-0">
          <div className="w-3 h-3 rounded-full bg-red-400" />
          <div className="w-3 h-3 rounded-full bg-yellow-400" />
          <div className="w-3 h-3 rounded-full bg-green-400" />
        </div>
        <div
          className="flex-1 px-3 py-1.5 rounded-lg text-xs truncate font-mono"
          style={{ backgroundColor: "#f4f4f5", color: "#52525b" }}
        >
          {displayUrl}
        </div>
      </div>

      {/* Page title bar */}
      {displayTitle && (
        <div
          className="px-4 py-2 border-b flex items-center gap-2"
          style={{ borderColor: "#f3f4f6", backgroundColor: "#ffffff" }}
        >
          <Globe className="w-3.5 h-3.5 text-zinc-400 flex-shrink-0" />
          <span className="text-sm font-medium text-zinc-700 truncate">{displayTitle}</span>
        </div>
      )}

      {/* Content area */}
      <div className="flex-1 overflow-auto" style={{ backgroundColor: "#fafafa" }}>
        {/* Screenshot — primary content when available */}
        {parsed?.screenshot && !imgFailed && (
          <div className="p-3">
            <img
              src={`${BASE}/files/${parsed.screenshot}`}
              alt={displayTitle || "Browser screenshot"}
              className="w-full rounded-lg border border-zinc-200 shadow-sm"
              onError={() => setImgFailed(true)}
            />
          </div>
        )}

        {/* Text content fallback — only when no screenshot or screenshot failed to load */}
        {parsed?.textContent && (!parsed?.screenshot || imgFailed) && (
          <div className="px-4 py-3">
            <div
              className="rounded-lg p-4 text-sm leading-relaxed text-zinc-600"
              style={{ backgroundColor: "#ffffff", border: "1px solid #e5e5e5" }}
            >
              <Markdown content={parsed.textContent} />
            </div>
          </div>
        )}

        {/* Raw content fallback */}
        {content && !parsed?.screenshot && !parsed?.textContent && (
          <div className="px-4 py-3">
            <div
              className="rounded-lg p-4 text-sm leading-relaxed text-zinc-600"
              style={{ backgroundColor: "#ffffff", border: "1px solid #e5e5e5" }}
            >
              <Markdown content={content} />
            </div>
          </div>
        )}

        {/* Loading placeholder */}
        {!content && (
          <div className="p-4 space-y-3">
            <div className="h-4 bg-zinc-100 rounded w-full animate-pulse" />
            <div className="h-4 bg-zinc-100 rounded w-5/6 animate-pulse" />
            <div className="h-4 bg-zinc-100 rounded w-4/6 animate-pulse" />
            <div className="h-40 bg-zinc-100 rounded mt-4 animate-pulse" />
          </div>
        )}
      </div>
    </div>
  );
};

// ── Artifact View (right panel renderer) ─────────────────────────

const ArtifactView = ({
  title,
  artifactType,
  language,
  content,
  version,
  versions,
}: {
  title: string;
  artifactType: string;
  language?: string;
  content: string;
  version: number;
  versions: { version: number; content: string }[];
}) => {
  const [activeVersion, setActiveVersion] = useState(version);
  const [showSource, setShowSource] = useState(false);

  const displayContent = versions.find((v) => v.version === activeVersion)?.content ?? content;

  // HTML live preview
  if (artifactType === "html" && !showSource) {
    return (
      <div className="flex flex-col h-full">
        <div className="flex items-center justify-between px-4 py-2 border-b" style={{ borderColor: "#e5e5e5" }}>
          <div className="flex items-center gap-2">
            <Globe className="w-4 h-4 text-blue-500" />
            <span className="text-sm font-medium text-zinc-700">{title}</span>
            <span className="text-[10px] px-1.5 py-0.5 rounded-full bg-blue-50 text-blue-600 uppercase">html</span>
          </div>
          <div className="flex items-center gap-2">
            {versions.length > 1 && (
              <select
                value={activeVersion}
                onChange={(e) => setActiveVersion(Number(e.target.value))}
                className="text-xs px-2 py-1 rounded border border-zinc-200 bg-white text-zinc-600"
              >
                {versions.map((v) => (
                  <option key={v.version} value={v.version}>v{v.version}</option>
                ))}
              </select>
            )}
            <button onClick={() => setShowSource(true)} className="text-xs px-2 py-1 rounded border border-zinc-200 hover:bg-zinc-50 text-zinc-600">
              View Source
            </button>
            <button
              onClick={() => {
                const blob = new Blob([displayContent], { type: "text/html" });
                const url = URL.createObjectURL(blob);
                const a = document.createElement("a");
                a.href = url; a.download = title; a.click();
                URL.revokeObjectURL(url);
              }}
              className="p-1.5 rounded hover:bg-zinc-100 transition-colors"
            >
              <Download className="w-3.5 h-3.5 text-zinc-500" />
            </button>
          </div>
        </div>
        <div className="flex-1 overflow-hidden bg-white">
          <iframe
            srcDoc={displayContent}
            title={title}
            className="w-full h-full border-0"
            sandbox="allow-scripts allow-same-origin"
          />
        </div>
      </div>
    );
  }

  // SVG preview
  if (artifactType === "svg" && !showSource) {
    return (
      <div className="flex flex-col h-full">
        <div className="flex items-center justify-between px-4 py-2 border-b" style={{ borderColor: "#e5e5e5" }}>
          <div className="flex items-center gap-2">
            <FileCode className="w-4 h-4 text-amber-500" />
            <span className="text-sm font-medium text-zinc-700">{title}</span>
            <span className="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-50 text-amber-600 uppercase">svg</span>
          </div>
          <div className="flex items-center gap-2">
            {versions.length > 1 && (
              <select
                value={activeVersion}
                onChange={(e) => setActiveVersion(Number(e.target.value))}
                className="text-xs px-2 py-1 rounded border border-zinc-200 bg-white text-zinc-600"
              >
                {versions.map((v) => (
                  <option key={v.version} value={v.version}>v{v.version}</option>
                ))}
              </select>
            )}
            <button onClick={() => setShowSource(true)} className="text-xs px-2 py-1 rounded border border-zinc-200 hover:bg-zinc-50 text-zinc-600">
              View Source
            </button>
          </div>
        </div>
        <div className="flex-1 overflow-auto p-8 flex items-center justify-center bg-white">
          <img
            src={`data:image/svg+xml;utf8,${encodeURIComponent(displayContent)}`}
            alt={title}
            className="max-w-full max-h-full"
          />
        </div>
      </div>
    );
  }

  // Document (markdown) preview
  if (artifactType === "document" && !showSource) {
    return (
      <div className="flex flex-col h-full">
        <div className="flex items-center justify-between px-4 py-2 border-b" style={{ borderColor: "#e5e5e5" }}>
          <div className="flex items-center gap-2">
            <FileCode className="w-4 h-4 text-emerald-500" />
            <span className="text-sm font-medium text-zinc-700">{title}</span>
            <span className="text-[10px] px-1.5 py-0.5 rounded-full bg-emerald-50 text-emerald-600 uppercase">document</span>
          </div>
          <div className="flex items-center gap-2">
            {versions.length > 1 && (
              <select
                value={activeVersion}
                onChange={(e) => setActiveVersion(Number(e.target.value))}
                className="text-xs px-2 py-1 rounded border border-zinc-200 bg-white text-zinc-600"
              >
                {versions.map((v) => (
                  <option key={v.version} value={v.version}>v{v.version}</option>
                ))}
              </select>
            )}
            <button onClick={() => setShowSource(true)} className="text-xs px-2 py-1 rounded border border-zinc-200 hover:bg-zinc-50 text-zinc-600">
              View Source
            </button>
          </div>
        </div>
        <div className="flex-1 overflow-auto px-8 py-6 bg-white">
          <div className="max-w-prose mx-auto prose prose-zinc prose-sm">
            <Markdown content={displayContent} />
          </div>
        </div>
      </div>
    );
  }

  // Code view (default — also used for "View Source" toggle)
  const lines = displayContent.split("\n");
  return (
    <div className="flex flex-col h-full">
      <div className="flex items-center justify-between px-4 py-2 border-b" style={{ borderColor: "#e5e5e5" }}>
        <div className="flex items-center gap-2">
          <FileCode className="w-4 h-4 text-violet-500" />
          <span className="text-sm font-medium text-zinc-700">{title}</span>
          {language && (
            <span className="text-[10px] px-1.5 py-0.5 rounded-full bg-violet-50 text-violet-600 uppercase">{language}</span>
          )}
        </div>
        <div className="flex items-center gap-2">
          {versions.length > 1 && (
            <select
              value={activeVersion}
              onChange={(e) => setActiveVersion(Number(e.target.value))}
              className="text-xs px-2 py-1 rounded border border-zinc-200 bg-white text-zinc-600"
            >
              {versions.map((v) => (
                <option key={v.version} value={v.version}>v{v.version}</option>
              ))}
            </select>
          )}
          {showSource && (artifactType === "html" || artifactType === "svg" || artifactType === "document") && (
            <button onClick={() => setShowSource(false)} className="text-xs px-2 py-1 rounded border border-zinc-200 hover:bg-zinc-50 text-zinc-600">
              Preview
            </button>
          )}
          <button
            onClick={() => navigator.clipboard.writeText(displayContent)}
            className="p-1.5 rounded hover:bg-zinc-100 transition-colors"
            title="Copy to clipboard"
          >
            <Copy className="w-3.5 h-3.5 text-zinc-500" />
          </button>
          <button
            onClick={() => {
              const blob = new Blob([displayContent], { type: "text/plain" });
              const url = URL.createObjectURL(blob);
              const a = document.createElement("a");
              a.href = url; a.download = title; a.click();
              URL.revokeObjectURL(url);
            }}
            className="p-1.5 rounded hover:bg-zinc-100 transition-colors"
            title="Download"
          >
            <Download className="w-3.5 h-3.5 text-zinc-500" />
          </button>
        </div>
      </div>
      <div className="flex-1 overflow-auto bg-zinc-950 text-sm">
        <table className="w-full border-collapse">
          <tbody>
            {lines.map((line, i) => (
              <tr key={i} className="hover:bg-white/5">
                <td className="px-4 py-0 text-right text-zinc-600 select-none w-12 text-xs font-mono">{i + 1}</td>
                <td className="px-4 py-0 text-zinc-200 whitespace-pre font-mono text-xs">{line}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
};

// ── Computer Panel ──────────────────────────────────────────────

const ComputerPanel = ({
  isOpen,
  onClose,
  content,
  isLive,
}: {
  isOpen: boolean;
  onClose: () => void;
  content: ComputerContent | null;
  isLive: boolean;
}) => {
  if (!isOpen) return null;

  const renderContent = () => {
    if (!content) return <EmptyComputerState />;

    switch (content.type) {
      case "terminal":
        return (
          <TerminalView
            logs={content.data.logs ?? []}
            title={content.title}
            isLive={isLive}
          />
        );
      case "file":
        return (
          <FileView
            filename={content.data.filename ?? "unknown"}
            language={content.data.language ?? "Text"}
            code={content.data.code ?? ""}
          />
        );
      case "browser":
        return (
          <BrowserView
            url={content.data.url ?? ""}
            title={content.title}
            content={content.data.content}
          />
        );
      case "artifact":
        return (
          <ArtifactView
            title={content.title}
            artifactType={content.data.artifactType ?? "code"}
            language={content.data.language ?? undefined}
            content={content.data.content ?? ""}
            version={content.data.version ?? 1}
            versions={content.data.versions ?? []}
          />
        );
      default:
        return <EmptyComputerState />;
    }
  };

  return (
    <aside
      className="w-[840px] flex-shrink-0 flex flex-col border-l"
      style={{ backgroundColor: "#fafafa", borderColor: "#e5e5e5" }}
    >
      <div
        className="h-12 flex items-center justify-between px-4 border-b"
        style={{ borderColor: "#e5e5e5" }}
      >
        <span className="text-xs font-medium text-zinc-500 uppercase tracking-wider">
          Computer
        </span>
        <button
          onClick={onClose}
          className="p-1.5 rounded hover:bg-black/5 transition-colors"
        >
          <X className="w-4 h-4 text-zinc-500" />
        </button>
      </div>
      <div className="flex-1 overflow-hidden">{renderContent()}</div>
    </aside>
  );
};

// ── Bash Confirm Dialog ─────────────────────────────────────────

const BashConfirmDialog = ({
  pending,
  onRespond,
}: {
  pending: PendingConfirm;
  onRespond: (confirmId: string, response: string) => void;
}) => {
  const [handoffValues, setHandoffValues] = useState<Record<string, string>>({});

  // Browser handoff has its own layout
  if (pending.type === "browser_handoff") {
    return (
      <div
        className="mx-auto max-w-3xl mb-4 rounded-xl overflow-hidden"
        style={{ border: "1px solid #60a5fa", backgroundColor: "#eff6ff" }}
      >
        <div className="px-4 py-3">
          <div className="flex items-center gap-2 mb-2">
            <Globe className="w-5 h-5 text-blue-500 flex-shrink-0" />
            <p className="text-sm font-medium text-blue-800">
              Login or CAPTCHA required
            </p>
          </div>
          <p className="text-xs text-blue-600 mb-3 break-all">{pending.url}</p>
          {pending.screenshotPath && (
            <div className="mb-3 rounded-lg overflow-hidden border border-blue-200">
              <img
                src={`/output/screenshots/${pending.screenshotPath.split("/").pop()}`}
                alt="Browser screenshot"
                className="w-full"
              />
            </div>
          )}
          {pending.fields && pending.fields.length > 0 && (
            <div className="space-y-2 mb-3">
              {pending.fields.map((field) => (
                <div key={field.name}>
                  <label className="text-xs font-medium text-blue-700 block mb-1">
                    {field.label}
                  </label>
                  <input
                    type={field.field_type === "password" ? "password" : "text"}
                    value={handoffValues[field.name] || ""}
                    onChange={(e) =>
                      setHandoffValues((prev) => ({ ...prev, [field.name]: e.target.value }))
                    }
                    className="w-full px-3 py-1.5 rounded-lg text-sm border border-blue-200 bg-white text-zinc-800 focus:outline-none focus:ring-2 focus:ring-blue-400"
                    placeholder={field.label}
                  />
                </div>
              ))}
            </div>
          )}
          <div className="flex gap-2">
            <button
              onClick={() => {
                const response = JSON.stringify(handoffValues);
                onRespond(pending.confirmId, response);
              }}
              className="px-4 py-1.5 rounded-lg text-xs font-medium text-white transition-colors"
              style={{ backgroundColor: "#2563eb" }}
            >
              Submit
            </button>
            <button
              onClick={() => onRespond(pending.confirmId, "(skipped)")}
              className="px-4 py-1.5 rounded-lg text-xs font-medium text-zinc-600 bg-white border border-zinc-200 hover:bg-zinc-50 transition-colors"
            >
              Skip
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div
      className="mx-auto max-w-3xl mb-4 rounded-xl overflow-hidden"
      style={{ border: "1px solid #fbbf24", backgroundColor: "#fffbeb" }}
    >
      <div className="px-4 py-3 flex items-start gap-3">
        <AlertTriangle className="w-5 h-5 text-amber-500 mt-0.5 flex-shrink-0" />
        <div className="flex-1">
          <p className="text-sm font-medium text-amber-800 mb-1">
            {pending.type === "bash"
              ? "Bash command requires approval"
              : pending.type === "checkpoint"
              ? `Checkpoint (${pending.turns} turns)`
              : pending.question}
          </p>
          {pending.command && (
            <pre className="text-xs bg-amber-100 rounded px-3 py-2 mt-1 font-mono text-amber-900 overflow-x-auto whitespace-pre-wrap break-all">
              {pending.command}
            </pre>
          )}
          {pending.summary && (
            <p className="text-xs text-amber-700 mt-1">{pending.summary}</p>
          )}
          {pending.options && pending.options.length > 0 && (
            <div className="flex gap-2 mt-2 flex-wrap">
              {pending.options.map((opt) => (
                <button
                  key={opt}
                  onClick={() => onRespond(pending.confirmId, opt)}
                  className="px-3 py-1.5 rounded-lg text-xs font-medium bg-white border border-amber-300 text-amber-800 hover:bg-amber-50 transition-colors"
                >
                  {opt}
                </button>
              ))}
            </div>
          )}
          <div className="flex gap-2 mt-3">
            <button
              onClick={() => onRespond(pending.confirmId, "yes")}
              className="px-4 py-1.5 rounded-lg text-xs font-medium text-white transition-colors"
              style={{ backgroundColor: "#171717" }}
              onKeyDown={(e) => { if (e.key === "Enter") onRespond(pending.confirmId, "yes"); }}
            >
              {pending.type === "checkpoint" ? "Continue" : "Approve"}
            </button>
            <button
              onClick={() => onRespond(pending.confirmId, "no")}
              className="px-4 py-1.5 rounded-lg text-xs font-medium text-zinc-600 bg-white border border-zinc-200 hover:bg-zinc-50 transition-colors"
            >
              {pending.type === "checkpoint" ? "Stop" : "Deny"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};

// ── Tool Segment Entry ───────────────────────────────────────────

const ToolSegmentEntry = ({
  segment,
  onClick,
}: {
  segment: ToolSegment;
  onClick?: () => void;
}) => {
  const meta = getToolMeta(segment.name);

  return (
    <div className="my-2">
      {/* Description: what the tool is doing */}
      <p className="text-[13px] text-zinc-500 mb-1 leading-relaxed">{segment.description}</p>
      {/* Pill row: icon + tool name + duration + status */}
      <button
        onClick={onClick}
        className="inline-flex items-center gap-2 px-3 py-1.5 rounded-full transition-colors hover:bg-zinc-100"
        style={{ backgroundColor: segment.isError ? "#fef2f2" : "#f4f4f5" }}
      >
        {segment.isError ? (
          <AlertTriangle className="w-3.5 h-3.5 text-red-500" />
        ) : (
          <span style={{ color: meta.color }}>{getToolIcon(meta.icon, "w-3.5 h-3.5")}</span>
        )}
        <span className="text-[13px]" style={{ color: segment.isError ? "#dc2626" : "#374151" }}>
          {meta.label}
        </span>
        {segment.duration > 0 && (
          <span className="text-[11px] text-zinc-400">{segment.duration}ms</span>
        )}
        {!segment.isError && <Check className="w-3.5 h-3.5 text-emerald-500" />}
      </button>
      {/* Brief output summary */}
      {segment.outputBrief && (
        <p className="text-[12px] text-zinc-400 mt-1 ml-1 leading-relaxed">
          {segment.outputBrief}
        </p>
      )}
    </div>
  );
};

// ── File path detection ──────────────────────────────────────────

/** Extract file paths from text content (paths like reports/foo.md, output/bar.csv) */
function extractFilePaths(text: string): string[] {
  // Match backtick-wrapped paths and bare paths with known prefixes
  const backtickPaths = [...text.matchAll(/`((?:reports|output|prompts|config|memory|agents)\/[^\s`]+\.\w+)`/g)].map((m) => m[1]);
  const barePaths = [...text.matchAll(/(?:^|\s)((?:reports|output|prompts|config|memory|agents)\/[^\s,)]+\.\w+)/gm)].map((m) => m[1]);
  // Deduplicate
  const all = [...new Set([...backtickPaths, ...barePaths])];
  return all;
}

const FileReference = ({
  path,
  onClick,
}: {
  path: string;
  onClick: () => void;
}) => {
  const filename = path.split("/").pop() ?? path;
  const ext = filename.split(".").pop()?.toLowerCase() ?? "";
  const isReport = path.startsWith("reports/");
  const color = isReport ? "#059669" : "#9333ea";

  return (
    <button
      onClick={onClick}
      className="inline-flex items-center gap-2 px-3 py-2 rounded-lg border transition-all hover:shadow-sm hover:border-zinc-300 text-left mr-2 mb-2"
      style={{ backgroundColor: "#fafafa", borderColor: "#e5e7eb" }}
    >
      <div
        className="w-7 h-7 rounded-md flex items-center justify-center flex-shrink-0"
        style={{ backgroundColor: `${color}12` }}
      >
        <FileCode className="w-3.5 h-3.5" style={{ color }} />
      </div>
      <div className="min-w-0">
        <span className="text-sm font-medium text-zinc-800 block truncate">{filename}</span>
        <span className="text-[11px] text-zinc-400">{ext.toUpperCase()}</span>
      </div>
      <PanelRight className="w-3.5 h-3.5 text-zinc-300 flex-shrink-0" />
    </button>
  );
};

// ── Message renderer ────────────────────────────────────────────

const MessageItem = ({
  message,
  onSegmentClick,
  onFileClick,
}: {
  message: ChatMessage;
  onSegmentClick?: (segment: ToolSegment | ArtifactSegment) => void;
  onFileClick?: (path: string) => void;
}) => {
  if (message.role === "info" || message.role === "error") {
    return (
      <div className="flex justify-center mb-4">
        <span
          className={`text-xs px-3 py-1.5 rounded-full ${
            message.role === "error"
              ? "bg-red-50 text-red-600"
              : "bg-zinc-100 text-zinc-500"
          }`}
        >
          {message.content}
        </span>
      </div>
    );
  }

  if (message.role === "user") {
    return (
      <div className="flex justify-end mb-6">
        <div className="flex items-start gap-3 max-w-[70%]">
          <div
            className="px-4 py-3 rounded-2xl text-[15px] leading-relaxed"
            style={{ backgroundColor: "#f4f4f4", color: "#171717" }}
          >
            {message.content}
          </div>
          <div
            className="w-8 h-8 rounded-full flex-shrink-0 flex items-center justify-center"
            style={{ backgroundColor: "#e5e5e5" }}
          >
            <User className="w-4 h-4 text-zinc-600" />
          </div>
        </div>
      </div>
    );
  }

  // ── Assistant: render segments in chronological order ──
  const allSegments = message.segments ?? [];
  const isLive = !!message.isStreaming;

  // Segments to render: keep tool entries even after refresh
  const segments = allSegments;

  const hasContent = segments.length > 0 || message.content;
  if (!hasContent) return null;

  // Extract brief for artifact cards
  const getArtifactBrief = (seg: ArtifactSegment): string => {
    const lines = seg.content.split("\n").filter((l) => l.trim());
    // Find first heading or meaningful line
    const heading = lines.find((l) => l.startsWith("# ") || l.startsWith("## "));
    if (heading) return heading.replace(/^#+\s*/, "").slice(0, 100);
    // Skip frontmatter-like lines, grab first real content
    const content = lines.find((l) => !l.startsWith("---") && !l.startsWith("```") && l.length > 10);
    return content?.slice(0, 100) ?? "";
  };

  return (
    <div className="flex gap-4 mb-6">
      <div
        className="w-8 h-8 rounded-full flex-shrink-0 flex items-center justify-center mt-1"
        style={{ backgroundColor: "#171717" }}
      >
        <Sparkles className="w-4 h-4 text-white" />
      </div>
      <div className="flex-1 pt-1 max-w-[85%]">
        {segments.map((seg, i) => {
          if (seg.type === "tool") {
            return (
              <ToolSegmentEntry
                key={`seg-tool-${i}`}
                segment={seg}
                onClick={() => onSegmentClick?.(seg)}
              />
            );
          }
          if (seg.type === "artifact") {
            const artColor = ARTIFACT_COLORS[seg.artifactType] ?? "#8b5cf6";
            const brief = getArtifactBrief(seg);
            return (
              <div key={`seg-art-${i}`} className="my-3">
                <button
                  onClick={() => onSegmentClick?.(seg)}
                  className="flex items-center gap-3 w-full max-w-md px-4 py-3 rounded-xl border transition-all hover:shadow-sm hover:border-zinc-300 text-left"
                  style={{ backgroundColor: "#fafafa", borderColor: "#e5e7eb" }}
                >
                  <div
                    className="w-9 h-9 rounded-lg flex items-center justify-center flex-shrink-0"
                    style={{ backgroundColor: `${artColor}15` }}
                  >
                    <FileCode className="w-4.5 h-4.5" style={{ color: artColor }} />
                  </div>
                  <div className="flex-1 min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-medium text-zinc-800 truncate">{seg.title}</span>
                      <span
                        className="text-[10px] font-medium px-1.5 py-0.5 rounded-full uppercase tracking-wider flex-shrink-0"
                        style={{ backgroundColor: `${artColor}15`, color: artColor }}
                      >
                        {seg.artifactType}
                      </span>
                      {seg.version > 1 && (
                        <span className="text-[10px] font-mono text-zinc-400 flex-shrink-0">v{seg.version}</span>
                      )}
                    </div>
                    {brief && (
                      <p className="text-xs text-zinc-400 mt-0.5 truncate">{brief}</p>
                    )}
                  </div>
                  <PanelRight className="w-4 h-4 text-zinc-300 flex-shrink-0" />
                </button>
              </div>
            );
          }
          // text segment — stream as plain text, render Markdown after completion
          if (seg.content) {
            return (
              <div key={`seg-text-${i}`} className="text-[15px] leading-relaxed" style={{ color: "#171717" }}>
                {isLive ? (
                  <StreamingText content={seg.content} />
                ) : (
                  <Markdown content={seg.content} />
                )}
              </div>
            );
          }
          return null;
        })}
        {/* Fallback: if no segments but has direct content (legacy / reload) */}
        {segments.length === 0 && message.content && (
          <div className="text-[15px] leading-relaxed" style={{ color: "#171717" }}>
            <Markdown content={message.content} />
          </div>
        )}
        {/* File references — clickable file paths extracted from text */}
        {!isLive && (() => {
          const textSegs = allSegments.filter((s): s is TextSegment => s.type === "text");
          const allText = textSegs.map((s) => s.content).join("\n") || message.content;
          const filePaths = extractFilePaths(allText);
          if (filePaths.length === 0) return null;
          return (
            <div className="flex flex-wrap mt-3">
              {filePaths.map((fp) => (
                <FileReference key={fp} path={fp} onClick={() => onFileClick?.(fp)} />
              ))}
            </div>
          );
        })()}
      </div>
    </div>
  );
};

// ── Context-Aware Thinking Indicator ─────────────────────────────


// ── Plan Checklist ──────────────────────────────────────────────

const PlanChecklist = ({
  steps,
  active,
  collapsed,
  onToggleCollapse,
}: {
  steps: { title: string; description: string | null; status: string }[];
  active: boolean;
  collapsed: boolean;
  onToggleCollapse: () => void;
}) => {
  const completedCount = steps.filter((s) => s.status === "completed").length;

  if (collapsed) {
    return (
      <div
        className="flex items-center gap-2 mb-4 ml-12 cursor-pointer group"
        onClick={onToggleCollapse}
      >
        <Check className="w-3.5 h-3.5 text-emerald-500" />
        <span className="text-xs text-zinc-500">
          Completed {completedCount}/{steps.length} steps
        </span>
        <span className="text-xs text-zinc-400 group-hover:text-zinc-600">▸</span>
      </div>
    );
  }

  return (
    <div className="mb-4 ml-12">
      <div
        className="rounded-lg border px-4 py-3"
        style={{ backgroundColor: "#fafafa", borderColor: "#e5e7eb" }}
      >
        <div className="flex items-center justify-between mb-2">
          <span className="text-xs font-medium text-zinc-600">
            Plan {active ? `(${completedCount}/${steps.length})` : ""}
          </span>
          {!active && (
            <button onClick={onToggleCollapse} className="text-xs text-zinc-400 hover:text-zinc-600">
              Collapse
            </button>
          )}
        </div>
        <div className="space-y-1.5">
          {steps.map((step, i) => (
            <div key={i} className="flex items-start gap-2">
              <div className="mt-0.5 flex-shrink-0">
                {step.status === "completed" && <Check className="w-3.5 h-3.5 text-emerald-500" />}
                {step.status === "in_progress" && <Loader2 className="w-3.5 h-3.5 text-blue-500 animate-spin" />}
                {step.status === "failed" && <X className="w-3.5 h-3.5 text-red-500" />}
                {step.status === "skipped" && <span className="w-3.5 h-3.5 block text-center text-zinc-400 text-xs">–</span>}
                {step.status === "pending" && <Circle className="w-3.5 h-3.5 text-zinc-300" />}
              </div>
              <span
                className={`text-xs leading-snug ${
                  step.status === "in_progress"
                    ? "text-zinc-900 font-medium"
                    : step.status === "completed"
                      ? "text-zinc-500"
                      : step.status === "failed"
                        ? "text-red-600"
                        : "text-zinc-400"
                }`}
              >
                {step.title}
              </span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
};

// ── Artifact color mapping ───────────────────────────────────────

const ARTIFACT_COLORS: Record<string, string> = {
  code: "#8b5cf6",
  document: "#059669",
  html: "#2563eb",
  svg: "#d97706",
  diagram: "#7c3aed",
};

// ── Session Replay Timeline ─────────────────────────────────────

interface ReplaySegment {
  type: "user" | "assistant" | "tool" | "thinking";
  label: string;
  messageId: string;
  timestamp: number;
}

const ReplayTimeline = ({
  segments,
  onSegmentClick,
  isPlaying,
  onTogglePlay,
  playbackSpeed,
  onSpeedChange,
  activeIndex,
}: {
  segments: ReplaySegment[];
  onSegmentClick: (index: number) => void;
  isPlaying: boolean;
  onTogglePlay: () => void;
  playbackSpeed: number;
  onSpeedChange: (speed: number) => void;
  activeIndex: number;
}) => {
  if (segments.length === 0) return null;

  const segmentColors: Record<ReplaySegment["type"], string> = {
    user: "#3b82f6",
    assistant: "#22c55e",
    tool: "#a855f7",
    thinking: "#9ca3af",
  };

  return (
    <div
      className="flex items-center gap-2 px-4 py-2 border-b border-zinc-200"
      style={{ backgroundColor: "#fafafa" }}
    >
      <button
        onClick={onTogglePlay}
        className="flex items-center justify-center w-7 h-7 rounded-full hover:bg-zinc-200 transition-colors flex-shrink-0"
        title={isPlaying ? "Pause" : "Play"}
      >
        {isPlaying ? (
          <div className="flex gap-0.5">
            <div className="w-1 h-3 bg-zinc-600 rounded-sm" />
            <div className="w-1 h-3 bg-zinc-600 rounded-sm" />
          </div>
        ) : (
          <Play className="w-3.5 h-3.5 text-zinc-600 ml-0.5" />
        )}
      </button>

      <div className="flex items-center gap-0.5 flex-1 min-w-0 overflow-x-auto py-1">
        {segments.map((seg, i) => (
          <button
            key={`${seg.messageId}-${i}`}
            onClick={() => onSegmentClick(i)}
            className="flex-shrink-0 rounded-sm transition-all hover:scale-y-150"
            style={{
              width: seg.type === "user" ? 8 : seg.type === "tool" ? 6 : 10,
              height: i === activeIndex ? 16 : 10,
              backgroundColor: segmentColors[seg.type],
              opacity: i <= activeIndex ? 1 : 0.35,
            }}
            title={`${seg.type}: ${seg.label}`}
          />
        ))}
      </div>

      <button
        onClick={() => {
          const speeds = [1, 2, 5];
          const next = speeds[(speeds.indexOf(playbackSpeed) + 1) % speeds.length];
          onSpeedChange(next);
        }}
        className="px-2 py-0.5 text-xs font-mono text-zinc-500 hover:text-zinc-800 hover:bg-zinc-200 rounded transition-colors flex-shrink-0"
      >
        {playbackSpeed}x
      </button>
    </div>
  );
};

// ── Main Conversation Component ─────────────────────────────────

const Conversation = () => {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const location = useLocation();
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [rightPanelOpen, setRightPanelOpen] = useState(false);
  const [conversations, setConversations] = useState<ConversationType[]>([]);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [input, setInput] = useState("");
  const [isStreaming, setIsStreaming] = useState(false);
  const [activeRun, setActiveRun] = useState<Run | null>(null);
  const [pendingConfirm, setPendingConfirm] = useState<PendingConfirm | null>(null);
  const [convId, setConvId] = useState<string | null>(id === "new" ? null : id ?? null);
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const disconnectRef = useRef<(() => void) | null>(null);
  const streamingTextRef = useRef("");
  const rafRef = useRef<number | null>(null);
  const lastFlushTextRef = useRef("");
  const messagesRef = useRef<ChatMessage[]>([]);
  // Track whether we already have a streaming assistant message (avoids duplicates on multi-turn)
  const hasStreamingMsgRef = useRef(false);
  // Pending tool: track the tool_start until tool_result arrives
  const pendingToolRef = useRef<{ name: string; args: string; description: string } | null>(null);
  // Stable ref to latest SSE handler — avoids useEffect re-subscriptions when callback identity changes
  const sseHandlerRef = useRef<(event: SseEvent) => void>(() => {});

  // Artifact state
  const artifactsRef = useRef<Map<string, Artifact>>(new Map());

  // Thinking text accumulator (for computer log, not rendered in chat)
  const thinkingTextRef = useRef("");

  // Thinking timer
  const thinkingStartRef = useRef<number | null>(null);
  const [thinkingElapsed, setThinkingElapsed] = useState(0);
  const thinkingTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);

  // Live activity status — shows what the agent is doing right now
  const [activityStatus, setActivityStatus] = useState<string | null>(null);

  // Plan state (Sprint 3)
  const [planSteps, setPlanSteps] = useState<
    { title: string; description: string | null; status: string }[]
  >([]);
  const [planActive, setPlanActive] = useState(false);
  const [planCollapsed, setPlanCollapsed] = useState(false);
  // Ephemeral status line (ChatGPT-style "Thinking..." / "Planning...")
  const [statusLine, setStatusLine] = useState<"thinking" | "planning" | null>(null);
  const [statusText, setStatusText] = useState("");
  const statusClearRef = useRef<number | null>(null);
  const statusSinceRef = useRef<number | null>(null);
  const lastEventAtRef = useRef<number>(Date.now());

  // Replay state
  const [replayMode, setReplayMode] = useState(false);
  const [replaySegments, setReplaySegments] = useState<ReplaySegment[]>([]);
  const [replayIndex, setReplayIndex] = useState(-1);
  const [replayPlaying, setReplayPlaying] = useState(false);
  const [replaySpeed, setReplaySpeed] = useState(2);
  const replayTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);

  // Computer view state — stored in refs for perf (updated from SSE hot path)
  const [computerContent, setComputerContent] = useState<ComputerContent | null>(null);
  const computerLogsRef = useRef<ComputerLog[]>([]);
  const lastScreenshotRef = useRef<string | null>(null);
  const computerRafRef = useRef<number | null>(null);
  // Track if panel was manually closed during this run
  const panelClosedManuallyRef = useRef(false);

  // Keep messagesRef in sync with React state
  useEffect(() => {
    messagesRef.current = messages;
  }, [messages]);

  // ── Computer view helpers ─────────────────────────────────────

  const appendComputerLog = useCallback(
    (text: string, type: ComputerLog["type"] = "info") => {
      computerLogsRef.current = [
        ...computerLogsRef.current,
        { time: nowTime(), text, type },
      ];
      // Batch terminal updates via RAF
      if (computerRafRef.current === null) {
        computerRafRef.current = requestAnimationFrame(() => {
          computerRafRef.current = null;
          setComputerContent((prev) => {
            if (prev?.type === "terminal") {
              return { ...prev, data: { ...prev.data, logs: [...computerLogsRef.current] } };
            }
            return prev;
          });
        });
      }
    },
    []
  );

  const showTerminal = useCallback(
    (title: string, autoOpen = false) => {
      setComputerContent({
        type: "terminal",
        title,
        data: { logs: computerLogsRef.current },
      });
      if (autoOpen && !panelClosedManuallyRef.current) {
        setRightPanelOpen(true);
      }
    },
    []
  );

  const showFile = useCallback(
    (filename: string, code: string) => {
      const lang = detectLanguage(filename);
      setComputerContent({
        type: "file",
        title: filename,
        data: { filename, language: lang, code },
      });
      if (!panelClosedManuallyRef.current) {
        setRightPanelOpen(true);
      }
    },
    []
  );

  const showBrowser = useCallback(
    (url: string, title: string, content?: string) => {
      setComputerContent({
        type: "browser",
        title,
        data: { url, content },
      });
      if (!panelClosedManuallyRef.current) {
        setRightPanelOpen(true);
      }
    },
    []
  );

  const resetComputer = useCallback(() => {
    computerLogsRef.current = [];
    lastScreenshotRef.current = null;
    panelClosedManuallyRef.current = false;
  }, []);

  // ── Data loading ──────────────────────────────────────────────

  useEffect(() => {
    listConversations().then(setConversations).catch(() => {});
  }, []);

  useEffect(() => {
    if (!convId || convId === "new") return;

    // Load conversation history and recover any active run state
    const load = async () => {
      try {
        const { messages: rows } = await getConversation(convId);
        const chatMsgs: ChatMessage[] = reconstructMessages(rows);
        setMessages(chatMsgs);
        messagesRef.current = chatMsgs;

        // ── Recover active run state ────────────────────────────
        // Check if there's an in-progress run. This restores the
        // streaming/thinking UI state after a page refresh so the
        // user sees that the agent is still working.
        const run = await getActiveRun(convId);
        setActiveRun(run);
        if (run && run.status !== "completed" && run.status !== "failed") {
          // Agent is still working — restore streaming UI state
          setIsStreaming(true);
          hasStreamingMsgRef.current = true;

          // If the run captured a screenshot, show it in the browser panel
          if (run.screenshot_path) {
            showBrowser(
              "browser",
              run.current_tool ?? "Browser",
              `Screenshot: ${run.screenshot_path}`
            );
          }

          // Replay persisted run events to rebuild tool/thinking/plan state
          try {
            const events = await getRunEvents(convId, { active: true });
            for (const payload of events) {
              const evt = normalizeRunEvent(payload);
              if (evt) handleSseEvent(evt);
            }
          } catch {
            // ignore replay errors
          }

          // SSE reconnection is handled by the dedicated SSE useEffect
          // which fires on convId change — no need to connect here
        }
      } catch {
        // Conversation may have been deleted or network error
      }
    };

    load();
  }, [convId]);

  useEffect(() => {
    const initialMessage = (location.state as { initialMessage?: string })?.initialMessage;
    if (initialMessage && convId) {
      handleSend(initialMessage);
    }
  }, [convId]);

  // Scroll to bottom on new messages or prompts — but NOT during streaming text updates.
  // During streaming, only scroll when a new message is added (length changes), not on content updates.
  const prevMsgCountRef = useRef(0);
  useEffect(() => {
    const msgCount = messages.length;
    const isNewMessage = msgCount !== prevMsgCountRef.current;
    prevMsgCountRef.current = msgCount;

    if (isNewMessage || pendingConfirm) {
      messagesEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [messages.length, pendingConfirm]);

  // ── SSE event handler ─────────────────────────────────────────

  const handleSseEvent = useCallback(
    (event: SseEvent) => {
      lastEventAtRef.current = Date.now();
      console.log(`[handleSseEvent] event=${event.event}`, "data" in event ? (event as any).data : undefined);
      switch (event.event) {
        case "stream_start":
          console.log("[handleSseEvent] stream_start — hasStreamingMsg:", hasStreamingMsgRef.current, "messagesRef len:", messagesRef.current.length);
          setIsStreaming(true);
          streamingTextRef.current = "";
          setActivityStatus(null);
          setStatusLine("thinking");
          setStatusText("Thinking...");
          statusSinceRef.current = Date.now();
          if (!hasStreamingMsgRef.current) {
            // First turn: create a new assistant message
            hasStreamingMsgRef.current = true;
            const newMsg: ChatMessage = {
              id: `assistant-${Date.now()}`,
              role: "assistant",
              content: "",
              segments: [],
              isStreaming: true,
            };
            const updated = [...messagesRef.current, newMsg];
            messagesRef.current = updated;
            setMessages(updated);
          } else {
            // Multi-turn continuation: reuse the last assistant message (mark it streaming again)
            const curMsgs = messagesRef.current;
            const lastIdx = findLastAssistant(curMsgs);
            if (lastIdx >= 0 && !curMsgs[lastIdx].isStreaming) {
              const updated = [...curMsgs];
              updated[lastIdx] = { ...updated[lastIdx], isStreaming: true };
              messagesRef.current = updated;
              setMessages(updated);
            } else if (lastIdx < 0) {
              // No assistant message found — create one
              const newMsg: ChatMessage = {
                id: `assistant-${Date.now()}`,
                role: "assistant",
                content: "",
                segments: [],
                isStreaming: true,
              };
              const updated = [...curMsgs, newMsg];
              messagesRef.current = updated;
              setMessages(updated);
            }
          }
          appendComputerLog("LLM stream started", "info");
          break;

        case "text_delta": {
          const text = (event as { data: { text: string } }).data.text;
          streamingTextRef.current += text;
          if (statusLine) {
            if (statusClearRef.current === null) {
              const minMs = 300;
              const since = statusSinceRef.current ?? Date.now();
              const elapsed = Date.now() - since;
              const delay = elapsed >= minMs ? 0 : minMs - elapsed;
              statusClearRef.current = window.setTimeout(() => {
                setStatusLine(null);
                setStatusText("");
                statusClearRef.current = null;
                statusSinceRef.current = null;
              }, delay);
            }
          }
          if (streamingTextRef.current.length <= 20 || streamingTextRef.current.length % 200 === 0) {
            console.log("[handleSseEvent] text_delta — accumulated:", streamingTextRef.current.length, "chars, hasStreamingMsg:", hasStreamingMsgRef.current);
          }

          // If stream_start was missed (SSE reconnection race), create the assistant message now
          if (!hasStreamingMsgRef.current) {
            hasStreamingMsgRef.current = true;
            setIsStreaming(true);
            const newMsg: ChatMessage = {
              id: `assistant-${Date.now()}`,
              role: "assistant",
              content: "",
              segments: [],
              isStreaming: true,
            };
            // Update ref synchronously so the throttled flush below can find the message
            const updated = [...messagesRef.current, newMsg];
            messagesRef.current = updated;
            setMessages(updated);
          }

          // Throttle UI updates to ~20fps to avoid layout thrashing with fast streaming
          if (rafRef.current === null) {
            rafRef.current = window.setTimeout(() => {
              rafRef.current = null;
              const current = streamingTextRef.current;
              const msgs = messagesRef.current;
              const idx = findLastStreamingAssistant(msgs);
              console.log("[text_delta flush] idx:", idx, "msgs.length:", msgs.length, "text.length:", current.length);
              if (current === lastFlushTextRef.current) return;
              const displayText = stripPlanBlocks(current);
              if (idx >= 0) {
                const msg = msgs[idx];
                const segs = msg.segments ?? [];
                // Find or create the trailing text segment
                const lastSeg = segs[segs.length - 1];
                let newSegs: AssistantSegment[];
                if (lastSeg && lastSeg.type === "text") {
                  newSegs = [...segs.slice(0, -1), { type: "text", content: displayText }];
                } else {
                  newSegs = [...segs, { type: "text", content: displayText }];
                }
                const updated = { ...msg, segments: newSegs, content: displayText };
                const newMsgs = [...msgs];
                newMsgs[idx] = updated;
                messagesRef.current = newMsgs;
                setMessages(newMsgs);
                lastFlushTextRef.current = current;
              } else if (displayText) {
                // Fallback: no streaming assistant found (race). Append one now.
                const newMsg: ChatMessage = {
                  id: `assistant-${Date.now()}`,
                  role: "assistant",
                  content: displayText,
                  segments: [{ type: "text", content: displayText }],
                  isStreaming: true,
                };
                const newMsgs = [...msgs, newMsg];
                messagesRef.current = newMsgs;
                setMessages(newMsgs);
                lastFlushTextRef.current = current;
              }
            }, 120) as unknown as number;
          }
          break;
        }

        case "stream_end": {
          // Cancel any pending text_delta flush to prevent races
          if (rafRef.current !== null) {
            clearTimeout(rafRef.current);
            rafRef.current = null;
          }
          if (statusLine) {
            if (statusClearRef.current !== null) {
              clearTimeout(statusClearRef.current);
              statusClearRef.current = null;
            }
            setStatusLine(null);
            setStatusText("");
            statusSinceRef.current = null;
          }
          // Flush accumulated text into segments using refs (avoids React batching races).
          // Keep isStreaming: true — only `done` should finalize that.
          const endText = streamingTextRef.current;
          if (endText) {
            const msgs = messagesRef.current;
            const idx = findLastStreamingAssistant(msgs);
            const displayText = stripPlanBlocks(endText);
            if (idx >= 0) {
              const msg = msgs[idx];
              const segs = msg.segments ?? [];
              const lastSeg = segs[segs.length - 1];
              let finalSegs: AssistantSegment[];
              if (lastSeg && lastSeg.type === "text") {
                finalSegs = [...segs.slice(0, -1), { type: "text" as const, content: displayText }];
              } else {
                finalSegs = [...segs, { type: "text" as const, content: displayText }];
              }
              const newMsgs = [...msgs];
              newMsgs[idx] = { ...msg, segments: finalSegs, content: displayText, isStreaming: false };
              messagesRef.current = newMsgs;
              setMessages(newMsgs);
              lastFlushTextRef.current = endText;
            } else {
              // Fallback: no streaming assistant found, append a new one.
              const newMsg: ChatMessage = {
                id: `assistant-${Date.now()}`,
                role: "assistant",
                content: displayText,
                segments: [{ type: "text", content: displayText }],
                isStreaming: true,
              };
              const newMsgs = [...msgs, newMsg];
              messagesRef.current = newMsgs;
              setMessages(newMsgs);
              lastFlushTextRef.current = endText;
            }
          }
          streamingTextRef.current = "";
          break;
        }

        case "tool_start": {
          if (statusLine) {
            if (statusClearRef.current !== null) {
              clearTimeout(statusClearRef.current);
              statusClearRef.current = null;
            }
            setStatusLine(null);
            setStatusText("");
            statusSinceRef.current = null;
          }
          // If stream_start was missed (SSE reconnection race), create the assistant message now
          if (!hasStreamingMsgRef.current) {
            hasStreamingMsgRef.current = true;
            setIsStreaming(true);
            const newMsg: ChatMessage = {
              id: `assistant-${Date.now()}`,
              role: "assistant",
              content: "",
              segments: [],
              isStreaming: true,
            };
            const updated = [...messagesRef.current, newMsg];
            messagesRef.current = updated;
            setMessages(updated);
          }
          const { name, args } = (event as { data: { name: string; args: string } }).data;
          const toolMeta = getToolMeta(name);
          const toolDesc = toolMeta.description(args);
          // Store pending tool so tool_result can complete it
          pendingToolRef.current = { name, args, description: toolDesc };
          setActivityStatus(toolDesc);

          // Update plan step to in_progress if plan is active
          setPlanSteps((prev) => {
            if (prev.length === 0) return prev;
            const idx = prev.findIndex((s) => s.status === "pending");
            if (idx < 0) return prev;
            const updated = [...prev];
            updated[idx] = { ...updated[idx], status: "in_progress" };
            return updated;
          });

          // Computer: log the tool start
          appendComputerLog(toolDesc, "command");
          // Switch panel to appropriate view
          if (WEB_TOOLS.includes(name)) {
            let browserUrl = "browser";
            try { const p = JSON.parse(args); if (p.url) browserUrl = p.url; } catch {}
            setComputerContent((prev) => {
              if (prev?.type === "browser" && prev.data.content) {
                if (browserUrl !== "browser") return { ...prev, data: { ...prev.data, url: browserUrl } };
                return prev;
              }
              return { type: "browser", title: toolMeta.label, data: { url: browserUrl } };
            });
            if (!panelClosedManuallyRef.current) setRightPanelOpen(true);
          } else {
            setComputerContent((prev) => {
              if (prev?.type !== "terminal") {
                return { type: "terminal", title: "Agent Execution", data: { logs: computerLogsRef.current } };
              }
              return prev;
            });
          }
          break;
        }

        case "tool_result": {
          const data = (event as {
            data: { name: string; output: string; duration_ms: number; is_error: boolean };
          }).data;

          // Build tool segment and push into the current assistant message
          const pending = pendingToolRef.current;
          const desc = pending?.name === data.name ? pending.description : getToolMeta(data.name).description();
          const args = pending?.name === data.name ? pending.args : "";
          pendingToolRef.current = null;

          const toolSeg: ToolSegment = {
            type: "tool",
            name: data.name,
            args,
            description: desc,
            outputBrief: generateOutputBrief(data.name, data.output, data.is_error),
            fullOutput: data.output,
            duration: data.duration_ms,
            isError: data.is_error,
          };

          // Push tool segment using refs (avoids React batching races)
          {
            const newMsgs = pushSegment(messagesRef.current, toolSeg);
            messagesRef.current = newMsgs;
            setMessages(newMsgs);
          }

          // Computer panel: route to appropriate view
          if (FILE_TOOLS.includes(data.name) && !data.is_error) {
            let filename = data.name === "read_file" ? "file" : "output";
            const fnMatch = data.output.match(/^(?:Reading |Writing |Edited )(.+?)(?:\n|$)/);
            if (fnMatch) filename = fnMatch[1].trim();
            showFile(filename, data.output);
            appendComputerLog(`${data.name} → ${filename} (${data.duration_ms}ms)`, "success");
          } else if (WEB_TOOLS.includes(data.name) && !data.is_error) {
            const parsed = parseBrowserOutput(data.output);
            const meta = getToolMeta(data.name);
            if (parsed.screenshot) lastScreenshotRef.current = parsed.screenshot;
            if (parsed.screenshot || parsed.pageUrl || parsed.pageTitle) {
              showBrowser(parsed.pageUrl || "browser", parsed.pageTitle || meta.label, data.output);
            } else if (data.output.trim()) {
              const currentUrl = computerContent?.type === "browser" && computerContent.data.url ? computerContent.data.url : "browser";
              const currentTitle = computerContent?.type === "browser" && computerContent.title ? computerContent.title : meta.label;
              const enrichedOutput = lastScreenshotRef.current ? `Screenshot: ${lastScreenshotRef.current}\n${data.output}` : data.output;
              showBrowser(currentUrl, currentTitle, enrichedOutput);
            }
            appendComputerLog(`${meta.label} completed (${data.duration_ms}ms)`, "success");
          } else {
            appendComputerLog(`${data.name} completed (${data.duration_ms}ms)`, data.is_error ? "error" : "success");
          }

          // Mark plan step
          setPlanSteps((prev) => {
            if (prev.length === 0) return prev;
            const idx = prev.findIndex((s) => s.status === "in_progress");
            if (idx < 0) return prev;
            const updated = [...prev];
            updated[idx] = { ...updated[idx], status: data.is_error ? "failed" : "completed" };
            return updated;
          });
          break;
        }

        case "tool_blocked": {
          const { name, reason } = (event as { data: { name: string; reason: string } }).data;
          setMessages((prev) => [
            ...prev,
            { id: `blocked-${Date.now()}`, role: "error", content: `${name} blocked: ${reason}` },
          ]);
          appendComputerLog(`${name} BLOCKED: ${reason}`, "error");
          break;
        }

        case "bash_confirm": {
          const { command, confirm_id } = (event as {
            data: { command: string; confirm_id: string };
          }).data;
          setPendingConfirm({ type: "bash", confirmId: confirm_id, command });
          appendComputerLog(command, "command");
          appendComputerLog("Awaiting user approval...", "pending");
          break;
        }

        case "ask_user": {
          const { question, options, confirm_id } = (event as {
            data: { question: string; options: string[]; confirm_id: string };
          }).data;
          setPendingConfirm({ type: "ask_user", confirmId: confirm_id, question, options });
          appendComputerLog(`Question: ${question}`, "pending");
          break;
        }

        case "checkpoint": {
          const { turns, confirm_id } = (event as {
            data: { turns: number; summary: string; confirm_id: string };
          }).data;
          // Auto-continue checkpoints in web UI — no user interruption needed
          appendComputerLog(`Checkpoint at turn ${turns} — auto-continuing`, "info");
          if (convId) {
            sendToolResponse(convId, confirm_id, "yes").catch(() => {});
          }
          break;
        }

        case "sub_agent_start": {
          const { tasks } = (event as { data: { tasks: string[] } }).data;
          setActivityStatus(`Delegating ${tasks.length} task${tasks.length > 1 ? "s" : ""} to sub-agents`);
          appendComputerLog(`Spawning ${tasks.length} sub-agent(s)`, "info");
          tasks.forEach((t, i) => appendComputerLog(`  [${i}] ${t}`, "info"));
          break;
        }

        case "sub_agent_update": {
          const { index, status } = (event as { data: { index: number; status: string } }).data;
          setActivityStatus(`Sub-agent ${index + 1}: ${status.slice(0, 60)}`);
          appendComputerLog(`Sub-agent [${index}]: ${status}`, "info");
          break;
        }

        case "sub_agent_done":
          appendComputerLog("All sub-agents completed", "success");
          break;

        case "bandit_action": {
          const { action, confidence } = (event as { data: { action: string; confidence: number } }).data;
          appendComputerLog(`Auto-loaded: ${action} (${confidence.toFixed(0)}% confidence)`, "success");
          break;
        }

        case "context_update": {
          const { context_pct } = (event as { data: { context_pct: number } }).data;
          appendComputerLog(`Context: ${(context_pct * 100).toFixed(0)}% used`, "info");
          break;
        }

        case "reflect": {
          const { observation, assessment } = (event as { data: { observation: string; assessment: string } }).data;
          appendComputerLog(`Reflect: ${observation.slice(0, 80)}... → ${assessment}`, "info");
          break;
        }

        case "thinking_delta": {
          const { text } = (event as { data: { text: string } }).data;
          thinkingTextRef.current += text;
          break;
        }

        case "thinking_end": {
          const { duration_ms, summary } = (event as { data: { duration_ms: number; summary: string | null } }).data;
          const fullText = thinkingTextRef.current;
          thinkingTextRef.current = "";
          appendComputerLog(`Thinking (${duration_ms}ms): ${(summary ?? fullText).slice(0, 100)}`, "info");
          break;
        }

        case "thought": {
          // Legacy single-shot thinking — convert to a thinking block
          const { text } = (event as { data: { text: string } }).data;
          appendComputerLog(`Thinking: ${text.slice(0, 100)}${text.length > 100 ? "..." : ""}`, "info");
          break;
        }

        case "plan_start": {
          const { steps } = (event as { data: { steps: { title: string; description: string | null }[] } }).data;
          setPlanSteps(steps.map((s) => ({ ...s, status: "pending" })));
          setPlanActive(true);
          setPlanCollapsed(false);
          // Ensure status line is visible even if plan arrives before stream_start
          setIsStreaming(true);
          setStatusLine("planning");
          setStatusText(`Planning (${steps.length} steps)`);
          statusSinceRef.current = Date.now();
          // Auto-clear planning line after a short delay if nothing else clears it
          if (statusClearRef.current !== null) {
            clearTimeout(statusClearRef.current);
          }
          statusClearRef.current = window.setTimeout(() => {
            setStatusLine(null);
            setStatusText("");
            statusClearRef.current = null;
            statusSinceRef.current = null;
          }, 1200);
          appendComputerLog(`Plan: ${steps.length} steps`, "info");
          break;
        }

        case "plan_step_update": {
          const { index, status, detail } = (event as { data: { index: number; status: string; detail: string | null } }).data;
          setPlanSteps((prev) => {
            if (index >= prev.length) return prev;
            const updated = [...prev];
            updated[index] = { ...updated[index], status };
            return updated;
          });
          if (detail) appendComputerLog(`Plan step ${index + 1}: ${detail}`, "info");
          break;
        }

        case "plan_complete":
          setPlanActive(false);
          setPlanCollapsed(true);
          if (statusLine === "planning") {
            if (statusClearRef.current !== null) {
              clearTimeout(statusClearRef.current);
              statusClearRef.current = null;
            }
            setStatusLine(null);
            setStatusText("");
            statusSinceRef.current = null;
          }
          appendComputerLog("Plan completed", "success");
          break;

        case "artifact": {
          const { id, artifact_type, title, content, language, version } = (event as {
            data: { id: string; artifact_type: string; title: string; content: string; language: string | null; version: number };
          }).data;

          // Store/update artifact with version history
          const existing = artifactsRef.current.get(id);
          const versions = existing ? [...existing.versions, { version, content }] : [{ version, content }];
          artifactsRef.current.set(id, { id, type: artifact_type, title, content, language, version, versions });

          // Push an ArtifactSegment into the current assistant message
          const artSeg: ArtifactSegment = {
            type: "artifact",
            id,
            artifactType: artifact_type,
            title,
            content,
            language,
            version,
          };
          {
            const newMsgs = pushSegment(messagesRef.current, artSeg);
            messagesRef.current = newMsgs;
            setMessages(newMsgs);
          }

          appendComputerLog(`Artifact: ${title} (${artifact_type} v${version})`, "success");
          break;
        }

        case "browser_screenshot": {
          const { path } = (event as { data: { path: string } }).data;
          lastScreenshotRef.current = path;
          // Update BrowserView with the new screenshot
          setComputerContent((prev) => {
            const url = prev?.type === "browser" && prev.data.url ? prev.data.url : "browser";
            const title = prev?.type === "browser" ? prev.title : "Browser";
            return {
              type: "browser",
              title,
              data: { url, content: `Screenshot: ${path}` },
            };
          });
          if (!panelClosedManuallyRef.current) {
            setRightPanelOpen(true);
          }
          appendComputerLog(`Screenshot updated`, "info");
          break;
        }

        case "browser_handoff": {
          const { screenshot_path, url, fields, confirm_id } = (event as {
            data: {
              screenshot_path: string;
              url: string;
              fields: { name: string; field_type: string; label: string }[];
              confirm_id: string;
            };
          }).data;
          lastScreenshotRef.current = screenshot_path;
          setPendingConfirm({
            type: "browser_handoff",
            confirmId: confirm_id,
            screenshotPath: screenshot_path,
            url,
            fields,
          });
          // Show the screenshot in the browser panel
          setComputerContent({
            type: "browser",
            title: `Login required — ${url}`,
            data: { url, content: `Screenshot: ${screenshot_path}` },
          });
          if (!panelClosedManuallyRef.current) {
            setRightPanelOpen(true);
          }
          appendComputerLog(`Browser handoff: login/CAPTCHA required at ${url}`, "pending");
          break;
        }

        case "sandbox_output": {
          const { files, stdout, stderr, exit_code } = (event as {
            data: {
              files: { path: string; file_type: string; size_bytes: number }[];
              stdout: string;
              stderr: string;
              exit_code: number;
            };
          }).data;
          // Build a display string for the terminal view
          const parts: string[] = [];
          if (stdout.trim()) parts.push(`--- stdout ---\n${stdout.trim()}`);
          if (stderr.trim()) parts.push(`--- stderr ---\n${stderr.trim()}`);
          parts.push(`Exit code: ${exit_code}`);
          if (files.length > 0) {
            parts.push(`Output files: ${files.map((f) => f.path).join(", ")}`);
          }
          const sandboxOutput = parts.join("\n\n");
          appendComputerLog(`Sandbox: exit ${exit_code}, ${files.length} file(s)`, exit_code === 0 ? "success" : "error");
          if (stdout.trim()) {
            for (const line of stdout.trim().split("\n").slice(0, 8)) {
              appendComputerLog(`  ${line}`, "info");
            }
          }
          if (stderr.trim()) {
            for (const line of stderr.trim().split("\n").slice(0, 4)) {
              appendComputerLog(`  ${line}`, "error");
            }
          }
          break;
        }

        case "error": {
          const { message } = (event as { data: { message: string } }).data;
          setMessages((prev) => [
            ...prev,
            { id: `error-${Date.now()}`, role: "error", content: message },
          ]);
          appendComputerLog(`ERROR: ${message}`, "error");
          break;
        }

        case "info": {
          const { message } = (event as { data: { message: string } }).data;
          // Info events go to computer terminal only — never shown in chat
          appendComputerLog(message, "info");
          break;
        }

        case "turn_summary": {
          const data = (event as {
            data: { tokens_sent: number; tokens_recv: number; tool_uses: number; cost: number; duration_secs: number };
          }).data;
          appendComputerLog(
            `Summary: ${data.tool_uses} tools · ${data.tokens_sent + data.tokens_recv} tokens · ${data.duration_secs.toFixed(1)}s · $${data.cost.toFixed(4)}`,
            "success"
          );
          break;
        }

        case "done": {
          console.log("[handleSseEvent] done — messagesRef.length:", messagesRef.current.length, "streamingText.length:", streamingTextRef.current.length);
          console.log("[handleSseEvent] done — messages:", messagesRef.current.map(m => ({ id: m.id, role: m.role, isStreaming: m.isStreaming, contentLen: m.content?.length, segCount: m.segments?.length })));
          setIsStreaming(false);
          hasStreamingMsgRef.current = false;
          thinkingTextRef.current = "";
          setActivityStatus(null);
          setActiveRun(null);
          if (statusClearRef.current !== null) {
            clearTimeout(statusClearRef.current);
            statusClearRef.current = null;
          }
          setStatusLine(null);
          setStatusText("");
          statusSinceRef.current = null;
          if (planActive) {
            setPlanActive(false);
            setPlanCollapsed(true);
          }
          if (rafRef.current !== null) {
            clearTimeout(rafRef.current);
            rafRef.current = null;
          }
          // Finalize using refs — find last assistant (not just streaming) to handle
          // cases where stream_end already flushed text but isStreaming wasn't cleared
          const doneMsgs = messagesRef.current;
          const doneIdx = findLastAssistant(doneMsgs);
          if (doneIdx >= 0) {
            const msg = doneMsgs[doneIdx];
            const finalTextRaw = streamingTextRef.current || msg.content;
            const finalText = finalTextRaw ? stripPlanBlocks(finalTextRaw) : finalTextRaw;
            if (!msg.isStreaming && !finalText) {
              break;
            }
            const segs = msg.segments ?? [];
            let finalSegs = segs;
            if (finalText) {
              const lastSeg = segs[segs.length - 1];
              if (lastSeg && lastSeg.type === "text") {
                finalSegs = [...segs.slice(0, -1), { type: "text" as const, content: finalText }];
              } else {
                finalSegs = [...segs, { type: "text" as const, content: finalText }];
              }
            }
            const newMsgs = [...doneMsgs];
            newMsgs[doneIdx] = {
              ...msg,
              content: finalText,
              segments: finalSegs,
              isStreaming: false,
            };
            messagesRef.current = newMsgs;
            setMessages(newMsgs);
          }
          streamingTextRef.current = "";
          lastFlushTextRef.current = "";
          appendComputerLog("Done", "success");
          listConversations().then(setConversations).catch(() => {});
          break;
        }
      }
    },
    [appendComputerLog, showTerminal, showFile, showBrowser, resetComputer]
  );

  // Keep sseHandlerRef in sync with latest handleSseEvent
  useEffect(() => {
    sseHandlerRef.current = handleSseEvent;
  }, [handleSseEvent]);

  // Stable wrapper that delegates to the ref — never changes identity
  const stableSseHandler = useCallback((event: SseEvent) => {
    console.log(`[stableSseHandler] delegating event=${event.event}`);
    sseHandlerRef.current(event);
  }, []);

  // Connect SSE on page load / navigation (only re-subscribes when convId changes).
  useEffect(() => {
    if (!convId || convId === "new") return;
    disconnectRef.current?.();
    disconnectRef.current = connectStream(convId, stableSseHandler, { wait: true });
    return () => {
      disconnectRef.current?.();
      disconnectRef.current = null;
    };
  }, [convId, stableSseHandler]);

  // Poll active run status to clear stuck "thinking" badges if SSE ends early.
  useEffect(() => {
    if (!convId || convId === "new") return;
    const interval = setInterval(async () => {
      try {
        const run = await getActiveRun(convId);
        setActiveRun(run);
        if (!run) {
          setIsStreaming(false);
          setStatusLine(null);
          setStatusText("");
          statusSinceRef.current = null;
          if (statusClearRef.current !== null) {
            clearTimeout(statusClearRef.current);
            statusClearRef.current = null;
          }
        }
      } catch {
        // ignore
      }
    }, 5000);
    return () => clearInterval(interval);
  }, [convId]);

  // Safety: if no SSE activity for a while and we have assistant output, clear "thinking".
  useEffect(() => {
    if (!convId || convId === "new") return;
    const interval = setInterval(() => {
      const idleMs = Date.now() - lastEventAtRef.current;
      if (idleMs < 10000) return;
      const hasAssistantOutput = messagesRef.current.some(
        (m) => m.role === "assistant" && !!m.content && !m.isStreaming
      );
      if (hasAssistantOutput) {
        setIsStreaming(false);
        setStatusLine(null);
        setStatusText("");
        statusSinceRef.current = null;
        if (statusClearRef.current !== null) {
          clearTimeout(statusClearRef.current);
          statusClearRef.current = null;
        }
        setActiveRun(null);
      }
    }, 5000);
    return () => clearInterval(interval);
  }, [convId]);

  // ── Replay logic ──────────────────────────────────────────────
  const buildReplaySegments = useCallback(() => {
    const segs: ReplaySegment[] = [];
    for (const msg of messages) {
      if (msg.role === "user") {
        segs.push({ type: "user", label: msg.content.slice(0, 60), messageId: msg.id, timestamp: Date.now() });
      } else if (msg.role === "assistant") {
        // Add a segment for each tool/text within the assistant message
        for (const seg of (msg.segments ?? [])) {
          if (seg.type === "tool") {
            segs.push({ type: "tool", label: seg.name, messageId: msg.id, timestamp: Date.now() });
          } else if (seg.type === "text") {
            segs.push({ type: "assistant", label: seg.content.slice(0, 60) || "Response", messageId: msg.id, timestamp: Date.now() });
          }
        }
        // Fallback for legacy messages without segments
        if (!msg.segments?.length && msg.content) {
          segs.push({ type: "assistant", label: msg.content.slice(0, 60), messageId: msg.id, timestamp: Date.now() });
        }
      }
    }
    return segs;
  }, [messages]);

  const toggleReplay = useCallback(() => {
    if (replayMode) {
      setReplayMode(false);
      setReplayPlaying(false);
      setReplayIndex(-1);
      if (replayTimerRef.current) clearInterval(replayTimerRef.current);
      replayTimerRef.current = null;
    } else {
      const segs = buildReplaySegments();
      setReplaySegments(segs);
      setReplayMode(true);
      setReplayIndex(0);
    }
  }, [replayMode, buildReplaySegments]);

  const scrollToSegment = useCallback((index: number) => {
    setReplayIndex(index);
    const seg = replaySegments[index];
    if (!seg) return;
    const el = document.getElementById(`msg-${seg.messageId}`);
    if (el) el.scrollIntoView({ behavior: "smooth", block: "center" });
  }, [replaySegments]);

  const toggleReplayPlay = useCallback(() => {
    if (replayPlaying) {
      setReplayPlaying(false);
      if (replayTimerRef.current) clearInterval(replayTimerRef.current);
      replayTimerRef.current = null;
    } else {
      setReplayPlaying(true);
      let idx = replayIndex < 0 ? 0 : replayIndex;
      replayTimerRef.current = setInterval(() => {
        idx++;
        if (idx >= replaySegments.length) {
          setReplayPlaying(false);
          if (replayTimerRef.current) clearInterval(replayTimerRef.current);
          replayTimerRef.current = null;
          return;
        }
        scrollToSegment(idx);
      }, 2000 / replaySpeed);
    }
  }, [replayPlaying, replayIndex, replaySegments, replaySpeed, scrollToSegment]);

  // Cleanup replay timer on unmount
  useEffect(() => {
    return () => {
      if (replayTimerRef.current) clearInterval(replayTimerRef.current);
    };
  }, []);

  // Thinking elapsed timer — ticks every 100ms while streaming
  useEffect(() => {
    if (isStreaming) {
      if (thinkingStartRef.current === null) {
        thinkingStartRef.current = Date.now();
      }
      thinkingTimerRef.current = setInterval(() => {
        setThinkingElapsed(Math.floor((Date.now() - (thinkingStartRef.current ?? Date.now())) / 1000));
      }, 100);
      return () => {
        if (thinkingTimerRef.current) clearInterval(thinkingTimerRef.current);
      };
    } else {
      thinkingStartRef.current = null;
      setThinkingElapsed(0);
      if (thinkingTimerRef.current) {
        clearInterval(thinkingTimerRef.current);
        thinkingTimerRef.current = null;
      }
    }
  }, [isStreaming]);

  // ── Handlers ──────────────────────────────────────────────────

  const handleSend = async (text?: string) => {
    const content = (text ?? input).trim();
    if (!content || isStreaming) return;
    setInput("");

    let currentConvId = convId;
    if (!currentConvId || currentConvId === "new") {
      try {
        const conv = await createConversation();
        currentConvId = conv.id;
        setConvId(conv.id);
        navigate(`/conversation/${conv.id}`, { replace: true });
      } catch {
        return;
      }
    }

    setMessages((prev) => [
      ...prev,
      { id: `user-${Date.now()}`, role: "user", content },
    ]);

    // Immediately show thinking state — don't wait for SSE stream_start
    setIsStreaming(true);
            hasStreamingMsgRef.current = false;
    setPlanSteps([]);
    setPlanActive(false);
    setPlanCollapsed(false);
    setStatusLine("thinking");
    setStatusText("Thinking...");
    statusSinceRef.current = Date.now();
    thinkingTextRef.current = "";
    resetComputer();
    // Prepare terminal logs in background (panel only opens for browser/file content)
    computerLogsRef.current = [{ time: nowTime(), text: "Connecting to agent...", type: "info" }];

    disconnectRef.current?.();
    disconnectRef.current = connectStream(currentConvId, stableSseHandler, { wait: true });

    try {
      const run = await sendMessage(currentConvId, content);
      if (run?.run_id) {
        setActiveRun({
          id: run.run_id,
          conversation_id: currentConvId,
          status: "queued",
          current_tool: null,
          tool_args: null,
          screenshot_path: null,
          tokens_sent: 0,
          tokens_recv: 0,
          tool_count: 0,
          error_message: null,
          created_at: new Date().toISOString(),
          updated_at: new Date().toISOString(),
          completed_at: null,
        });
      }
    } catch (e) {
      disconnectRef.current?.();
      disconnectRef.current = null;
      setMessages((prev) => [
        ...prev,
        { id: `error-${Date.now()}`, role: "error", content: `Failed to send: ${e}` },
      ]);
    }
  };

  const handleConfirmResponse = async (confirmId: string, response: string) => {
    if (!convId) return;
    setPendingConfirm(null);
    appendComputerLog(`User: ${response}`, "info");
    try {
      await sendToolResponse(convId, confirmId, response);
    } catch {}
  };

  const handleNewChat = async () => {
      disconnectRef.current?.();
      resetComputer();
      setComputerContent(null);
      hasStreamingMsgRef.current = false;
      setStatusLine(null);
      setStatusText("");
      statusSinceRef.current = null;
      if (statusClearRef.current !== null) {
        clearTimeout(statusClearRef.current);
        statusClearRef.current = null;
      }
    
    try {
      const conv = await createConversation();
      setConversations((prev) => [conv, ...prev]);
      setMessages([]);
      setConvId(conv.id);
      setIsStreaming(false);
      setPendingConfirm(null);
      navigate(`/conversation/${conv.id}`);
    } catch {
      navigate(`/conversation/new`);
    }
  };

  const handleSelectChat = (chatId: string) => {
    disconnectRef.current?.();
    setIsStreaming(false);
    setPendingConfirm(null);
    
    hasStreamingMsgRef.current = false;
    setStatusLine(null);
    setStatusText("");
    statusSinceRef.current = null;
    if (statusClearRef.current !== null) {
      clearTimeout(statusClearRef.current);
      statusClearRef.current = null;
    }
    resetComputer();
    setComputerContent(null);

    getConversation(chatId)
      .then(({ messages: rows }) => {
        setMessages(reconstructMessages(rows));
      })
      .catch(() => setMessages([]));

    setConvId(chatId);
    navigate(`/conversation/${chatId}`);
  };

  const handleDeleteChat = async (chatId: string) => {
    try {
      await deleteConversation(chatId);
      setConversations((prev) => prev.filter((c) => c.id !== chatId));
      if (chatId === convId) navigate("/overview");
    } catch {}
  };

  const handleSegmentClick = (segment: ToolSegment | ArtifactSegment) => {
    if (segment.type === "artifact") {
      const artifact = artifactsRef.current.get(segment.id);
      if (!artifact) return;
      setComputerContent({
        type: "artifact",
        title: artifact.title,
        data: {
          artifactId: artifact.id,
          artifactType: artifact.type,
          language: artifact.language ?? undefined,
          content: artifact.content,
          code: artifact.content,
          version: artifact.version,
          versions: artifact.versions,
        },
      });
      panelClosedManuallyRef.current = false;
      setRightPanelOpen(true);
      return;
    }

    // Tool segment
    const toolName = segment.name;
    const output = segment.fullOutput;
    if (!output) return;

    // File tools → file view
    if (FILE_TOOLS.includes(toolName)) {
      showFile(toolName, output);
      setRightPanelOpen(true);
      return;
    }

    // Web tools → browser view
    if (WEB_TOOLS.includes(toolName)) {
      const urlMatch = output.match(/https?:\/\/[^\s)]+/);
      showBrowser(urlMatch?.[0] ?? "web result", `${toolName} result`, output);
      setRightPanelOpen(true);
      return;
    }

    // Everything else → terminal with output
    const logs: ComputerLog[] = output.split("\n").map((line) => ({
      time: "",
      text: line,
      type: (segment.isError ? "error" : "info") as ComputerLog["type"],
    }));
    setComputerContent({
      type: "terminal",
      title: toolName,
      data: { logs },
    });
    setRightPanelOpen(true);
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSend();
    }
  };

  const handleClosePanel = () => {
    setRightPanelOpen(false);
    if (isStreaming) {
      panelClosedManuallyRef.current = true;
    }
  };

  const handleFileClick = useCallback(async (filePath: string) => {
    const filename = filePath.split("/").pop() ?? filePath;

    // 1. Search tool segments for write_file that wrote to this path
    for (const msg of messagesRef.current) {
      if (msg.role !== "assistant" || !msg.segments) continue;
      for (const seg of msg.segments) {
        if (seg.type !== "tool") continue;
        if (seg.name === "write_file" || seg.name === "code_edit") {
          try {
            const parsed = JSON.parse(seg.args);
            const toolPath = parsed.path ?? parsed.file ?? "";
            if (toolPath === filePath || toolPath.endsWith(`/${filePath}`) || filePath.endsWith(toolPath)) {
              // For write_file, content is in args; show it
              if (parsed.content) {
                showFile(filename, parsed.content);
                setRightPanelOpen(true);
                return;
              }
            }
          } catch {}
        }
        // Also check read_file results that match the path
        if (seg.name === "read_file") {
          try {
            const parsed = JSON.parse(seg.args);
            const toolPath = parsed.path ?? "";
            if (toolPath === filePath || toolPath.endsWith(`/${filePath}`) || filePath.endsWith(toolPath)) {
              if (seg.fullOutput) {
                showFile(filename, seg.fullOutput);
                setRightPanelOpen(true);
                return;
              }
            }
          } catch {}
        }
      }
    }

    // 2. Fall back to fetching from server
    const BASE = import.meta.env.VITE_API_URL ?? "";
    try {
      const res = await fetch(`${BASE}/files/${filePath}`);
      if (res.ok) {
        const text = await res.text();
        if (text.trim()) {
          showFile(filename, text);
          setRightPanelOpen(true);
          return;
        }
      }
    } catch {}

    // 3. Last resort: show unavailable message
    showFile(filename, `(File content not available — ${filePath})`);
    setRightPanelOpen(true);
  }, [showFile]);

  // Cleanup on unmount
  useEffect(() => {
    return () => {
      disconnectRef.current?.();
      if (rafRef.current !== null) clearTimeout(rafRef.current);
      if (computerRafRef.current !== null) cancelAnimationFrame(computerRafRef.current);
    };
  }, []);

  // ── Render ────────────────────────────────────────────────────

  return (
    <div className="h-screen flex" style={{ backgroundColor: "#ffffff" }}>
      <Sidebar
        isOpen={sidebarOpen}
        onClose={() => setSidebarOpen(false)}
        conversations={conversations}
        currentId={convId ?? ""}
        onNewChat={handleNewChat}
        onSelectChat={handleSelectChat}
        onDeleteChat={handleDeleteChat}
      />

      <div className="flex-1 flex flex-col min-w-0">
        <header
          className="h-12 flex items-center justify-between px-4 border-b"
          style={{ borderColor: "#f3f4f6" }}
        >
          <div className="flex items-center gap-1">
            {!sidebarOpen && (
              <>
                <button
                  onClick={() => setSidebarOpen(true)}
                  className="p-2 rounded-lg hover:bg-zinc-100 transition-colors"
                >
                  <PanelLeft className="w-5 h-5 text-zinc-500" />
                </button>
                <button
                  onClick={handleNewChat}
                  className="p-2 rounded-lg hover:bg-zinc-100 transition-colors"
                >
                  <Plus className="w-5 h-5 text-zinc-500" />
                </button>
              </>
            )}
            {activeRun && activeRun.status !== "completed" && activeRun.status !== "failed" && (
              <span className="ml-2 px-2 py-0.5 text-[11px] rounded-full bg-amber-50 text-amber-700 border border-amber-200">
                {activeRun.status.replace("_", " ")}
              </span>
            )}
          </div>
          <div className="flex items-center gap-1">
            {!isStreaming && messages.length > 0 && (
              <button
                onClick={toggleReplay}
                className={`px-3 py-1.5 rounded-lg text-xs font-medium transition-colors ${
                  replayMode
                    ? "bg-zinc-900 text-white"
                    : "text-zinc-500 hover:bg-zinc-100"
                }`}
              >
                {replayMode ? "Exit Replay" : "Replay"}
              </button>
            )}
            <button
              onClick={() => {
                setRightPanelOpen(!rightPanelOpen);
                panelClosedManuallyRef.current = false;
              }}
              className={`p-2 rounded-lg transition-colors ${
                rightPanelOpen ? "bg-zinc-100" : "hover:bg-zinc-100"
              }`}
            >
              <PanelRight className="w-5 h-5 text-zinc-500" />
            </button>
          </div>
        </header>

        <main className="flex-1 overflow-hidden flex flex-col">
          {replayMode && (
            <ReplayTimeline
              segments={replaySegments}
              onSegmentClick={scrollToSegment}
              isPlaying={replayPlaying}
              onTogglePlay={toggleReplayPlay}
              playbackSpeed={replaySpeed}
              onSpeedChange={setReplaySpeed}
              activeIndex={replayIndex}
            />
          )}
          <div className="flex-1 overflow-y-auto">
            <div className="max-w-3xl mx-auto w-full px-4 py-6">
              {messages.length === 0 && !isStreaming && (
                <div className="flex flex-col items-center justify-center h-full min-h-[400px]">
                  <div
                    className="w-16 h-16 rounded-2xl flex items-center justify-center mb-4"
                    style={{ backgroundColor: "#171717" }}
                  >
                    <Sparkles className="w-8 h-8 text-white" />
                  </div>
                  <h2 className="text-xl font-semibold mb-2" style={{ color: "#171717" }}>
                    How can I help?
                  </h2>
                  <p className="text-sm text-zinc-500">Start a conversation with Maven</p>
                </div>
              )}

              {messages.map((msg) => {
                // Skip legacy tool-role messages (should not exist for new SSE flows)
                if ((msg.role as string) === "tool") return null;
                return (
                  <div key={msg.id} id={`msg-${msg.id}`}>
                    <MessageItem message={msg} onSegmentClick={handleSegmentClick} onFileClick={handleFileClick} />
                  </div>
                );
              })}

              {/* Activity indicator — shows what the agent is doing when no text is streaming yet */}
              {statusLine && (
                <div className="flex items-start gap-3 mb-4 ml-12 transition-all duration-300">
                  <Loader2 className="w-3.5 h-3.5 text-zinc-400 animate-spin mt-0.5 flex-shrink-0" />
                  <div className="min-w-0">
                    <span className="text-xs text-zinc-400">
                      {statusText}
                      {statusLine === "thinking" && thinkingElapsed > 0 && (
                        <span className="ml-1 tabular-nums">{thinkingElapsed}s</span>
                      )}
                    </span>
                  </div>
                </div>
              )}

              {pendingConfirm && (
                <BashConfirmDialog pending={pendingConfirm} onRespond={handleConfirmResponse} />
              )}

              <div ref={messagesEndRef} />
            </div>
          </div>

          <div
            className="border-t py-4"
            style={{ backgroundColor: "#ffffff", borderColor: "#f3f4f6" }}
          >
            <div className="w-full max-w-3xl mx-auto px-4">
              <div
                className="relative rounded-2xl overflow-hidden transition-all"
                style={{
                  backgroundColor: "#ffffff",
                  border: "1px solid #e5e5e5",
                  boxShadow: "0 2px 8px rgba(0,0,0,0.04)",
                }}
              >
                <textarea
                  value={input}
                  onChange={(e) => setInput(e.target.value)}
                  onKeyDown={handleKeyDown}
                  placeholder="Message Maven..."
                  rows={1}
                  disabled={isStreaming}
                  className="w-full px-4 py-4 pr-14 text-[15px] bg-transparent resize-none outline-none disabled:opacity-50"
                  style={{ color: "#171717" }}
                />
                <button
                  onClick={() => handleSend()}
                  disabled={!input.trim() || isStreaming}
                  className="absolute right-3 bottom-3 w-8 h-8 flex items-center justify-center rounded-lg transition-all disabled:opacity-30"
                  style={{ backgroundColor: "#171717" }}
                >
                  {isStreaming ? (
                    <Loader2 className="w-4 h-4 text-white animate-spin" />
                  ) : (
                    <Send className="w-4 h-4 text-white" />
                  )}
                </button>
              </div>
              <p className="text-center text-xs mt-3 mb-4" style={{ color: "#9ca3af" }}>
                Maven may produce inaccurate information.
              </p>
            </div>
          </div>
        </main>
      </div>

      <ComputerPanel
        isOpen={rightPanelOpen}
        onClose={handleClosePanel}
        content={computerContent}
        isLive={isStreaming}
      />
    </div>
  );
};

export default Conversation;
