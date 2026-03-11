# Maven Runtime — Feature Specification

Detailed component breakdown of every feature in the system. Each feature is documented end-to-end: backend data model, API contract, event flow, frontend state, and UI behavior.

---

## Table of Contents

1. [Conversation Management](#1-conversation-management)
2. [Message Send & Agent Execution](#2-message-send--agent-execution)
3. [SSE Streaming](#3-sse-streaming)
4. [Text Streaming & Markdown Rendering](#4-text-streaming--markdown-rendering)
5. [Tool Execution Display](#5-tool-execution-display)
6. [Bash Confirmation Dialog](#6-bash-confirmation-dialog)
7. [Ask User Dialog](#7-ask-user-dialog)
8. [Checkpoint Dialog](#8-checkpoint-dialog)
9. [Thinking Blocks](#9-thinking-blocks)
10. [Plan Checklist](#10-plan-checklist)
11. [Artifact System](#11-artifact-system)
12. [Computer Panel — Terminal View](#12-computer-panel--terminal-view)
13. [Computer Panel — File View](#13-computer-panel--file-view)
14. [Computer Panel — Browser View](#14-computer-panel--browser-view)
15. [Computer Panel — Artifact View](#15-computer-panel--artifact-view)
16. [Sub-Agent Execution](#16-sub-agent-execution)
17. [Browser Automation](#17-browser-automation)
18. [Browser Handoff (Login/CAPTCHA)](#18-browser-handoff-logincaptcha)
19. [Docker Sandbox](#19-docker-sandbox)
20. [File Library](#20-file-library)
21. [Semantic Memory](#21-semantic-memory)
22. [Session Replay](#22-session-replay)
23. [Sidebar & Navigation](#23-sidebar--navigation)
24. [Settings Modal](#24-settings-modal)
25. [Reinforcement Learning — Bandits](#25-reinforcement-learning--bandits)
26. [Reinforcement Learning — Trajectories](#26-reinforcement-learning--trajectories)
27. [Task Queue & Workers](#27-task-queue--workers)
28. [Run State Tracking](#28-run-state-tracking)
29. [Safety & Limits](#29-safety--limits)
30. [Approval Queue](#30-approval-queue)
31. [Scheduler & Webhooks](#31-scheduler--webhooks)
32. [Context Management](#32-context-management)

---

## 1. Conversation Management

Conversations are the top-level container for all agent interactions. Each conversation holds an ordered sequence of messages and associated metadata.

### Backend Components

**Database Table: `conversations`**

| Column | Type | Default |
|--------|------|---------|
| `id` | VARCHAR(36) | UUID v4 |
| `title` | VARCHAR(255) | "New conversation" |
| `model` | VARCHAR(255) | From config `default_model` |
| `created_at` | TIMESTAMP | CURRENT_TIMESTAMP |
| `updated_at` | TIMESTAMP | ON UPDATE CURRENT_TIMESTAMP |

**Database Operations** (`src/server/db.rs`):
- `create_conversation(db, model)` — inserts row, returns `Conversation`
- `list_conversations(db, limit, offset)` — ordered by `updated_at DESC`
- `get_conversation(db, id)` — returns `Option<Conversation>`
- `delete_conversation(db, id)` — cascade deletes messages, runs, files
- `update_conversation_title(db, id, title)` — sets title
- `touch_conversation(db, id)` — forces `updated_at` update (called after agent run)

**Auto-titling:** On the first message sent to a conversation, the title is set to the first 80 characters of the user's message content.

### API Endpoints

| Method | Path | Request Body | Response | Status |
|--------|------|-------------|----------|--------|
| GET | `/conversations` | Query: `limit` (default 50), `offset` (default 0) | `Conversation[]` | 200 |
| POST | `/conversations` | `{ model?: string }` | `Conversation` | 201 |
| GET | `/conversations/{id}` | — | `{ conversation: Conversation, messages: MessageRow[] }` | 200 / 404 |
| DELETE | `/conversations/{id}` | — | — | 204 / 404 |

**Conversation shape:**
```json
{
  "id": "uuid-string",
  "title": "New conversation",
  "model": "anthropic/claude-sonnet-4-20250514",
  "created_at": "2026-03-10T10:00:00Z",
  "updated_at": "2026-03-10T10:05:00Z"
}
```

### Frontend Components

**State** (in `Conversation` page component):
- `conversations: Conversation[]` — sidebar list
- `convId: string | null` — active conversation ID

**API Client** (`ui/src/api/client.ts`):
- `listConversations(limit, offset)` → `Promise<Conversation[]>`
- `createConversation(model?)` → `Promise<Conversation>`
- `getConversation(id)` → `Promise<{ conversation, messages }>`
- `deleteConversation(id)` → `Promise<void>`

**User Flows:**
1. **Create**: User clicks "+" → `createConversation()` → navigate to `/conversation/{id}` → empty chat
2. **Select**: User clicks conversation in sidebar → `getConversation(id)` → load messages into chat → reconstruct tool pills from DB rows
3. **Delete**: User clicks trash icon on hover → `deleteConversation(id)` → remove from list → navigate away if active
4. **Auto-create on first message**: If `convId === "new"`, create conversation before sending

**Message Reconstruction** (on conversation load):
- Parse `MessageRow[]` from DB
- Build `callIdToName` map from assistant `tool_calls` JSON
- Convert `user` rows → user bubbles, `assistant` rows → assistant bubbles, `tool` rows → tool pills (resolved via `tool_call_id` → `callIdToName`)
- Consecutive same-tool results are merged into single pill

---

## 2. Message Send & Agent Execution

Sending a message triggers an asynchronous agent run via the Redis task queue. The API returns immediately with a run ID while the agent processes in the background.

### Backend Components

**Database Table: `messages`**

| Column | Type | Notes |
|--------|------|-------|
| `id` | BIGINT | AUTO_INCREMENT PK |
| `conversation_id` | VARCHAR(36) | FK → conversations |
| `role` | VARCHAR(20) | system / user / assistant / tool |
| `content` | MEDIUMTEXT | Nullable (assistant may have only tool_calls) |
| `tool_calls` | MEDIUMTEXT | JSON array, nullable (assistant only) |
| `tool_call_id` | VARCHAR(255) | Links tool result to parent call |
| `usage` | TEXT | JSON TokenUsage, nullable |
| `model` | VARCHAR(255) | Nullable |
| `created_at` | TIMESTAMP | CURRENT_TIMESTAMP |

**Message Flow:**
1. `POST /conversations/{id}/messages` received
2. Validate: conversation exists, content non-empty
3. Persist user message to `messages` table
4. Auto-title conversation (if first message)
5. Create `Run` record (status: `queued`)
6. Serialize `Task` and `LPUSH` to `maven:tasks` Redis list
7. Return `202 Accepted` with `{ run_id, status: "queued" }`

**Task shape** (Redis payload):
```json
{
  "task_id": "uuid",
  "conversation_id": "uuid",
  "run_id": "uuid",
  "content": "user message text",
  "model": "model-id",
  "created_at": "2026-03-10T10:00:00Z"
}
```

### API Endpoint

| Method | Path | Request Body | Response | Status |
|--------|------|-------------|----------|--------|
| POST | `/conversations/{id}/messages` | `{ content: string }` | `{ run_id: string, status: "queued" }` | 202 |

**Error codes:** 404 (conversation not found), 400 (empty content)

### Frontend Components

**State:**
- `input: string` — textarea content
- `isStreaming: boolean` — true while agent is responding

**Flow:**
1. User types message, presses Enter (or click Send)
2. If `convId === "new"` → create conversation first
3. Append user message to `messages` state
4. Clear input
5. Connect SSE stream with `wait: true` (blocks until agent starts)
6. Call `sendMessage(convId, content)`
7. SSE events arrive → update UI (see Feature 3)

**Keyboard:** Enter sends, Shift+Enter for newline

---

## 3. SSE Streaming

Server-Sent Events provide real-time updates from the agent to the frontend. Events flow through Redis PUBSUB from the worker to the API server, then to the browser via EventSource.

### Backend Components

**Event Pipeline:**
```
Agent Loop (agent::run)
  → UiEvent (mpsc channel)
    → Worker Forwarder Thread (worker::forwarder_loop)
      → SsePayload (ui_event_to_sse conversion)
        → Redis PUBSUB (maven:events:{conv_id})
          → API Server SSE Handler (routes::stream_conversation)
            → EventSource (browser)
```

**SSE Wire Format:**
```
event: text_delta
data: {"event":"text_delta","data":{"text":"Hello"}}

```

Each SSE frame has:
- `event:` line with the event type name
- `data:` line with JSON-serialized `SsePayload`
- Empty line terminator

**29 Event Types:**

| Category | Events |
|----------|--------|
| Streaming | `stream_start`, `text_delta`, `stream_end` |
| Tools | `tool_start`, `tool_result`, `tool_blocked` |
| Interactive | `bash_confirm`, `ask_user`, `checkpoint`, `browser_handoff` |
| Sub-agents | `sub_agent_start`, `sub_agent_update`, `sub_agent_done` |
| Thinking | `thinking_delta`, `thinking_end`, `thought`, `reflect` |
| Planning | `plan_start`, `plan_step_update`, `plan_complete` |
| Output | `artifact`, `browser_screenshot`, `sandbox_output` |
| Session | `turn_summary`, `bandit_action`, `context_update` |
| Status | `error`, `info`, `done` |

### API Endpoint

| Method | Path | Query | Response |
|--------|------|-------|----------|
| GET | `/conversations/{id}/stream` | `wait=true` (optional) | SSE stream |

**`wait=true` behavior:** If no worker is currently publishing events for this conversation, the endpoint polls Redis `is_running(conv_id)` up to 10 times (1s each). If the worker starts within that window, the SSE stream begins. Otherwise returns an empty stream.

### Frontend Components

**SSE Client** (`ui/src/api/sse.ts`):
- `connectStream(conversationId, onEvent, options?)` → `() => void` (abort function)
- Creates `EventSource` to `/conversations/{id}/stream`
- Registers listeners for all 29 event types
- Parses JSON data, normalizes to `SseEvent` union type
- Auto-closes on `done` event or error
- Returns cleanup function stored in `disconnectRef`

**Event Handling** (`handleSseEvent` callback):
- Giant switch statement over all event types
- Each case updates React state (messages, streaming, panels, plans, etc.)
- Performance: text_delta batched via `requestAnimationFrame`

**Connection Lifecycle:**
1. On conversation load → `connectStream(convId, handleSseEvent)`
2. On conversation switch → disconnect old, connect new
3. On unmount → disconnect
4. On `done` event → SSE client auto-closes

---

## 4. Text Streaming & Markdown Rendering

The agent's text response streams token-by-token via `text_delta` events and renders as formatted markdown.

### SSE Events

| Event | Payload | Purpose |
|-------|---------|---------|
| `stream_start` | — | Initialize streaming state |
| `text_delta` | `{ text: string }` | Incremental text chunk |
| `stream_end` | `{ had_text: boolean }` | Stream finished |

### Frontend Components

**State:**
- `isStreaming: boolean` — spinner/cursor animation
- `streamingTextRef: React.MutableRefObject<string>` — accumulated text (ref for RAF performance)
- `hasStreamingMsgRef` — prevents duplicate assistant messages
- `rafRef` — requestAnimationFrame handle for batched updates

**Streaming Flow:**
1. `stream_start` → set `isStreaming=true`, create new assistant `ChatMessage` with `isStreaming: true`
2. `text_delta` → append to `streamingTextRef`, schedule RAF to flush into message state
3. `stream_end` → finalize message (set `isStreaming: false`, attach `toolsUsed` array)
4. `done` → clear all streaming state, cancel pending RAFs

**RAF Batching Detail:**
- Multiple `text_delta` events arrive between animation frames
- Text is accumulated in `streamingTextRef` (a plain ref, not state)
- A single RAF callback reads the ref and writes to React state
- This coalesces N deltas into one render per frame (~60fps)

**Multi-turn Handling:**
- If agent does tool calls mid-stream, a new `stream_start` fires for the continuation
- `hasStreamingMsgRef` prevents creating duplicate assistant messages
- Each new turn after tools creates a fresh assistant message

**Markdown Renderer** (`ui/src/components/markdown/markdown.tsx`):
- Library: `react-markdown` + `remark-gfm`
- Syntax highlighting: `react-syntax-highlighter` with `oneLight` theme
- Code blocks: copy button, language badge
- Tables: bordered with header styling
- Links: open in new tab
- All standard GFM: headings, lists, blockquotes, bold, italic, strikethrough

---

## 5. Tool Execution Display

When the agent calls a tool, the UI shows a descriptive action pill with tool metadata, timing, and clickable expansion into the computer panel.

### SSE Events

| Event | Payload |
|-------|---------|
| `tool_start` | `{ name: string, args: string }` |
| `tool_result` | `{ name: string, output: string, duration_ms: number, is_error: boolean }` |
| `tool_blocked` | `{ name: string, reason: string }` |

### Frontend Components

**Tool Meta Registry** (`TOOL_META`):
Each tool has display metadata:
```typescript
{
  label: string,           // "Web Search", "Terminal", "Read File"
  icon: IconType,          // globe, terminal, file, search, code, brain, git, database
  color: string,           // hex color for icon
  bg: string,              // background color for pill
  description: (args) => string  // human-readable action description
}
```

**Tool Groups:**
- **Web Tools** (`WEB_TOOLS`): web_search, web_fetch, browser_open, browser_action, browser_close
- **File Tools** (`FILE_TOOLS`): read_file, write_file, code_edit, list_files

**ToolActionPill Component:**
- Description text above pill (generated from `meta.description(args)`)
- Pill button with: tool icon (colored) + "Maven used {label}" + check mark (or AlertTriangle if error)
- Click → routes to appropriate computer panel view (terminal/file/browser)
- Error styling: red background, AlertTriangle icon

**Flow:**
1. `tool_start` → push tool name to `toolsUsedRef`, store in `pendingToolRef`, log to computer terminal, update plan step to "in_progress"
2. `tool_result` → create `ChatMessage` with role `"tool"`, attach tool metadata, route output to computer panel view, mark plan step complete/failed
3. `tool_blocked` → insert error message in chat

**Computer Panel Routing on tool_result:**
- File tools → `showFile(filename, output)` → FileView
- Web tools → `showBrowser(url, title, output)` → BrowserView (parses screenshot paths)
- Other tools → append to terminal logs

**Message Reordering:**
Tool pills from tool-only assistant turns (no text content) are reordered to appear after the next assistant message with text. This ensures tool pills always display below the assistant's explanation, not orphaned above it.

---

## 6. Bash Confirmation Dialog

Every bash command requires user approval before execution. The agent blocks until the user responds.

### SSE Event

| Event | Payload |
|-------|---------|
| `bash_confirm` | `{ command: string, confirm_id: string }` |

### Backend Flow

1. Agent calls `bash` tool → `UiEvent::BashConfirm { command, response_tx }` emitted
2. Worker forwarder increments `confirm_counter`, generates `confirm_id`
3. Publishes `SsePayload::BashConfirm { command, confirm_id }` to Redis
4. Worker blocks on `BLPOP maven:resp:{conv_id}:{confirm_id}` (300s timeout)
5. Client responds → `POST /conversations/{id}/tool-response` → `LPUSH` to Redis
6. Worker receives response: "yes"/"y"/"true" → approved, anything else → denied
7. Sends boolean via oneshot `response_tx` → agent proceeds or skips

### Frontend Components

**State:**
- `pendingConfirm: PendingConfirm | null` — `{ type: "bash", confirmId, command }`

**BashConfirmDialog Component:**
- Amber warning box with AlertTriangle icon
- Header: "Bash command requires approval"
- Command display: `<pre>` block with monospace font, word-wrap
- Buttons: "Approve" (dark) / "Deny" (outlined)

**Interaction:**
1. `bash_confirm` SSE event → `setPendingConfirm({ type: "bash", confirmId, command })`
2. Dialog renders at bottom of chat area
3. User clicks Approve → `sendToolResponse(convId, confirmId, "yes")` → clear pendingConfirm
4. User clicks Deny → `sendToolResponse(convId, confirmId, "no")` → clear pendingConfirm

**Response Endpoint:**

| Method | Path | Body | Response |
|--------|------|------|----------|
| POST | `/conversations/{id}/tool-response` | `{ confirm_id: string, response: string }` | 200 |

---

## 7. Ask User Dialog

The agent can ask the user a question with optional multiple-choice options. The agent blocks until the user responds.

### SSE Event

| Event | Payload |
|-------|---------|
| `ask_user` | `{ question: string, options: string[], confirm_id: string }` |

### Backend Flow

Same as bash confirm but:
- Worker sends `SsePayload::AskUser { question, options, confirm_id }`
- Response is free text (user's selected option or typed answer)
- Sent back to agent via oneshot `response_tx: Sender<String>`

### Frontend Components

**State:**
- `pendingConfirm: PendingConfirm | null` — `{ type: "ask_user", confirmId, question, options }`

**Dialog:**
- Same amber box as bash confirm
- Header: the question text
- If options provided: styled pill buttons for each option (click to select and submit)
- Approve/Deny buttons for yes/no fallback

---

## 8. Checkpoint Dialog

After every N turns (configurable), the agent pauses for user confirmation to continue.

### SSE Event

| Event | Payload |
|-------|---------|
| `checkpoint` | `{ turns: number, summary: string, confirm_id: string }` |

### Backend Flow

- Agent emits `UiEvent::Checkpoint { turns, summary, response_tx }`
- Worker publishes checkpoint event, waits on BLPOP
- Response: anything except "stop"/"no" → continue

### Frontend Behavior

**Auto-continue:** The web UI automatically sends "yes" for checkpoint events without showing a dialog. The checkpoint is logged to the computer terminal: `"Checkpoint at turn {N} — auto-continuing"`.

This is intentional — checkpoints are designed for the CLI REPL where long-running tasks need periodic user attention. The web UI is already interactive (user can see progress via SSE), so auto-continuation is the right UX.

---

## 9. Thinking Blocks

The agent can use `think` and `reflect` tools for internal reasoning. These produce collapsible thinking blocks in the chat.

### SSE Events

| Event | Payload | Purpose |
|-------|---------|---------|
| `thinking_delta` | `{ text: string }` | Incremental thinking text |
| `thinking_end` | `{ duration_ms: number, summary: string \| null }` | Thinking complete |
| `thought` | `{ text: string }` | Legacy single-shot thinking |
| `reflect` | `{ observation: string, assessment: string }` | Self-assessment |

### Frontend Components

**State:**
- `thinkingBlocks: { id, text, durationMs, summary, expanded }[]`
- `thinkingTextRef: string` — accumulator for incremental thinking

**ThinkingBlock Component:**
- Collapsible box with Brain icon + chevron toggle
- Collapsed: shows summary (first 80 chars) + duration badge
- Expanded: full thinking text in smaller gray font
- Left border accent (zinc-200)

**Flow:**
1. `thinking_delta` → accumulate in `thinkingTextRef`
2. `thinking_end` → create ThinkingBlock from accumulated text, reset ref
3. `thought` (legacy) → create ThinkingBlock directly from text
4. `reflect` → log to computer terminal only (observation + assessment)
5. Thinking blocks render above the streaming assistant message
6. All thinking blocks are cleared on `done` event

---

## 10. Plan Checklist

The agent can declare an execution plan with steps, tracked visually as a checklist.

### SSE Events

| Event | Payload |
|-------|---------|
| `plan_start` | `{ steps: { title: string, description: string \| null }[] }` |
| `plan_step_update` | `{ index: number, status: string, detail: string \| null }` |
| `plan_complete` | — |

### Frontend Components

**State:**
- `planSteps: { title, description, status }[]` — status: pending/in_progress/completed/failed/skipped
- `planActive: boolean` — plan is being executed
- `planCollapsed: boolean` — collapsed after completion

**PlanChecklist Component:**
- Grid of steps with status icons:
  - `completed` → green Check
  - `in_progress` → spinning blue Loader2
  - `failed` → red X
  - `skipped` → gray dash
  - `pending` → gray Circle
- Active state: shows "(N/M)" progress count
- Collapsed state: single line "Completed N/M steps" with toggle
- Each step: title text + optional description

**Implicit Updates:**
- `tool_start` events auto-advance the first `pending` step to `in_progress`
- `tool_result` events auto-advance the first `in_progress` step to `completed` (or `failed` if error)
- This provides plan progress tracking even without explicit `plan_step_update` events

---

## 11. Artifact System

The agent can produce structured artifacts (code files, documents, HTML, SVG) with version tracking and rich preview.

### SSE Event

| Event | Payload |
|-------|---------|
| `artifact` | `{ id: string, artifact_type: string, title: string, content: string, language: string \| null, version: number }` |

### Backend Components

**Artifact Detection** (`src/agent/mod.rs: maybe_emit_artifact`):
- Triggered on `write_file` tool results (not `code_edit`)
- Extracts file path from tool arguments
- Maps extension to `ArtifactType`: Code, Document, Html, Svg, Diagram
- Minimum content threshold: configurable min lines
- Extracts content from `write_file` args (not from disk)
- Assigns version number (incrementing per artifact ID within a run)
- Language inferred from extension (python, rust, typescript, etc.)

**Supported Extensions:**
- Code: py, rs, ts, tsx, js, jsx, go, java, c, cpp, rb, php, swift, kt, sh, sql, css, yaml, json, xml, lua, zig, cs, dart, vue, svelte
- Document: md, mdx
- HTML: html, htm
- SVG: svg
- Diagram: mmd, mermaid

### Frontend Components

**State:**
- `artifactsRef: Map<string, Artifact>` — keyed by artifact ID
- `Artifact { id, type, title, content, language, version, versions[] }`

**ArtifactCard Component** (inline in chat):
- Clickable card with: colored icon + title + type badge + language + version badge
- Click → opens ArtifactView in right panel

**ArtifactView Component** (in computer panel):
- See [Feature 15: Computer Panel — Artifact View](#15-computer-panel--artifact-view)

**Version Tracking:**
- Multiple `artifact` events with same `id` but different `version` → versions array grows
- ArtifactCard updates in-place (replaces existing card in chat)
- ArtifactView shows version selector dropdown

---

## 12. Computer Panel — Terminal View

The right-side panel's default view shows a live terminal log of agent activity.

### Frontend Components

**Data Model:**
```typescript
ComputerLog {
  time: string      // "HH:MM:SS"
  text: string      // log line
  type: "info" | "error" | "success" | "command" | "pending"
}
```

**TerminalView Component:**
- Dark background (#0d0d0d) with monospace font
- Color-coded lines:
  - `success` → emerald-400
  - `error` → red-400
  - `command` → blue-400
  - `pending` → yellow-400
  - `info` → zinc-400
- Timestamp prefix (HH:MM:SS) in dimmed text
- Live indicator dot when `isLive=true` (green pulsing)
- "Execution complete" marker when done
- Auto-scrolls to bottom on new entries

**Log Sources:**
- `stream_start` → "LLM stream started"
- `tool_start` → tool description from TOOL_META
- `tool_result` → "{name} completed ({duration}ms)" with success/error color
- `sub_agent_start/update/done` → sub-agent progress
- `bandit_action` → "Auto-loaded: {action}"
- `context_update` → "Context: {pct}% used"
- `reflect` → observation summary
- `error` → "ERROR: {message}"
- `info` → message text
- `turn_summary` → stats line
- `done` → "Done"

---

## 13. Computer Panel — File View

Displays file contents when the agent reads or writes files.

### Frontend Components

**Activation:** Triggered by `tool_result` for file tools (read_file, write_file, code_edit, list_files)

**FileView Component:**
- Header: filename + language badge (e.g., "TypeScript")
- Dark code display (#0d0d0d background)
- Monospace font with syntax-appropriate formatting
- Copy button → copies code to clipboard (check icon feedback)
- Download button → triggers browser download

**Content Extraction:**
- `read_file` result → display file content directly
- `write_file` result → extract filename from output ("Written to {path}")
- `code_edit` result → extract filename from output
- Language detection from file extension

---

## 14. Computer Panel — Browser View

Displays browser screenshots and page content from web-related tools.

### Frontend Components

**Activation:** Triggered by `tool_result` for web tools, or `browser_screenshot` events

**BrowserView Component:**
- Chrome-style window frame with red/yellow/green dots
- URL bar showing current page URL
- Page title bar below URL
- Content rendering priority:
  1. Screenshot image (if path available)
  2. Text content (extracted from tool output)
  3. Raw markdown rendering
  4. Loading skeleton fallback

**parseBrowserOutput(content) Helper:**
Parses tool output text to extract structured fields:
- `pageTitle` from "Page: ..." line
- `pageUrl` from "URL: ..." line
- `screenshot` from "Screenshot: ..." line
- `textContent` from "--- Content ---" section or remaining lines

**Screenshot Tracking:**
- `lastScreenshotRef` persists the most recent screenshot path
- Subsequent text-only tool results inherit the last screenshot
- `browser_screenshot` events update the screenshot without full tool result

**Panel Auto-open:**
- Browser tools auto-open the right panel (unless user manually closed it during this run)
- `panelClosedManuallyRef` tracks manual close to prevent re-opening

---

## 15. Computer Panel — Artifact View

Rich preview of agent-produced artifacts with type-specific rendering and version history.

### Frontend Components

**ArtifactView Component:**
- Header: title + version selector (if multiple versions)
- Copy + Download buttons

**Type-Specific Rendering:**

| Type | Rendering |
|------|-----------|
| `html` | Live preview in sandboxed iframe + source code toggle |
| `svg` | Visual preview via data URL + source code toggle |
| `document` | Markdown rendering with prose styling + source toggle |
| `code` | Syntax-highlighted code editor with line numbers |
| `diagram` | Source code display (mermaid syntax) |

**Version Selector:**
- Dropdown showing "v1", "v2", etc.
- Switching version updates displayed content
- "v2" badge shown on ArtifactCard if version > 1

---

## 16. Sub-Agent Execution

The agent can spawn parallel sub-agents for independent tasks. Sub-agents are isolated workers with their own context.

### SSE Events

| Event | Payload |
|-------|---------|
| `sub_agent_start` | `{ tasks: string[] }` |
| `sub_agent_update` | `{ index: number, status: string }` |
| `sub_agent_done` | — |

### Backend Components

**Sub-Agent Constraints:**
- Cannot use `ask_user` or `spawn_agent` (no recursion, no user interaction)
- Max 15 turns per sub-agent
- Generic system prompt (not specialist)
- Same tool access minus interactive tools
- Output buffered and returned as tool result to parent

**SubAgentStatus Enum:**
- `Running` — executing
- `Done { tool_uses, tokens, duration_ms }` — completed with stats
- `Error(String)` — failed

### Frontend Components

**Display:** Terminal log entries only (no dedicated UI component)
- `sub_agent_start` → "Spawning N sub-agent(s)" + task list
- `sub_agent_update` → "Sub-agent [N]: {status}"
- `sub_agent_done` → "All sub-agents completed"

---

## 17. Browser Automation

The agent can control a headless Chrome browser for web navigation, form filling, and screenshots.

### Backend Components (`src/tools/browser.rs`)

**Technology:** Chrome DevTools Protocol via `chromiumoxide`

**Two Tools:**

**`browser_open(url, wait_secs)`**
- Auto-detects Chrome/Chromium binary path
- Lazy-initializes global browser singleton (persists across conversations)
- Spawns CDP handler on dedicated OS thread
- Navigates to URL, waits for load
- Viewport: 1680×1050
- Extracts: page title, URL, visible text (truncated 10KB), interactive elements (first 50, indexed)
- Takes screenshot → saves to `output/screenshots/{timestamp}.png`

**`browser_action(action, ...)`**
Actions:
- **click** — CSS selector or element index, highlight with red outline + screenshot
- **type** — text into input, highlight with blue outline
- **scroll** — up/down by pixel amount, visual indicator
- **extract** — get innerText from element
- **screenshot** — manual capture with optional label
- **wait** — sleep N seconds (max 10)
- **back/forward** — history navigation

**Screenshot Storage:** PNG files in `output/screenshots/`, served via `GET /files/output/screenshots/{name}`

### Frontend Integration

- Tool results from browser tools route to BrowserView in computer panel
- Screenshots display as images in BrowserView
- `browser_screenshot` SSE events update the view between tool calls (live streaming)

---

## 18. Browser Handoff (Login/CAPTCHA)

When the browser encounters a login form or CAPTCHA, it hands off to the user for manual credential entry.

### SSE Event

| Event | Payload |
|-------|---------|
| `browser_handoff` | `{ screenshot_path: string, url: string, fields: FormField[], confirm_id: string }` |

**FormField:** `{ name: string, field_type: string, label: string }`

### Backend Flow

1. Browser detects login/CAPTCHA page (heuristic: password fields, CAPTCHA iframes)
2. Emits `UiEvent::BrowserHandoff { screenshot_path, url, fields, response_tx }`
3. Worker publishes to Redis, blocks on `BLPOP` (600s timeout — longer than normal)
4. Client submits form values → worker receives JSON response
5. Agent types credentials into browser page and continues

### Frontend Components

**State:**
- `pendingConfirm: PendingConfirm | null` — `{ type: "browser_handoff", confirmId, screenshotPath, url, fields }`
- `handoffValues: Record<string, string>` — form field values (local state in dialog)

**BrowserHandoff Dialog:**
- Blue-themed box (distinct from amber bash confirm)
- Globe icon + "Login or CAPTCHA required"
- URL display
- Screenshot preview (if available)
- Dynamic form fields based on `fields` array:
  - Text inputs for regular fields
  - Password inputs for `field_type === "password"`
- Submit button → `JSON.stringify(handoffValues)` sent as response
- Skip button → sends "(skipped)"

**Computer Panel:** Simultaneously shows the screenshot in BrowserView with title "Login required — {url}"

---

## 19. Docker Sandbox

Isolated code execution in Docker containers for safe script running.

### SSE Event

| Event | Payload |
|-------|---------|
| `sandbox_output` | `{ files: SandboxFile[], stdout: string, stderr: string, exit_code: number }` |

**SandboxFile:** `{ path: string, file_type: string, size_bytes: number }`

### Backend Components (`src/tools/sandbox.rs`)

**Configuration:**
| Env Var | Default | Purpose |
|---------|---------|---------|
| `SANDBOX_ENABLED` | false | Gate — must be "true" or "1" |
| `SANDBOX_IMAGE` | "maven-sandbox" | Docker image name |
| `SANDBOX_TIMEOUT` | 30 | Max execution seconds |

**DockerSandbox:**
- Workspace: `output/sandbox/{conversation_id}/`
- Writes script to workspace, mounts as volume
- Docker flags: `--rm --network=none --memory=512m --cpus=1`
- Detects output files by diffing directory before/after execution
- Cleans up script file after execution

**Language Detection:**
| Input | Runner | Filename |
|-------|--------|----------|
| python, py | python3 | script.py |
| javascript, js, node | node | script.js |
| typescript, ts | npx tsx | script.ts |
| bash, sh, shell | bash | script.sh |
| ruby, rb | ruby | script.rb |

**Tool Registration:** Registered as `code_execute` in tool dispatch

### Frontend Components

**Display:** Terminal log entries for sandbox output
- Exit code 0 → success styling, non-zero → error styling
- Stdout lines shown (up to 8)
- Stderr lines shown (up to 4)
- File count reported

---

## 20. File Library

Tracks files created by the agent during conversations, accessible as a cross-conversation library.

### Backend Components

**Database Table: `files`**

| Column | Type | Notes |
|--------|------|-------|
| `id` | VARCHAR(36) | UUID |
| `conversation_id` | VARCHAR(36) | FK → conversations |
| `filename` | VARCHAR(255) | Basename |
| `path` | VARCHAR(512) | Full absolute path |
| `file_type` | VARCHAR(20) | code/document/data/image/other |
| `size_bytes` | BIGINT | File size |
| `created_at` | TIMESTAMP | CURRENT_TIMESTAMP |

**File Tracking** (in worker forwarder):
- On `write_file` tool result → extract path from output ("Written to {path}")
- Look up file metadata (size, extension)
- Classify type from extension
- Insert file record into DB

**File Serving:**

| Method | Path | Response |
|--------|------|----------|
| GET | `/files/{*path}` | Binary file data with Content-Type |

Security: path traversal protection, only serves files under known directories.

### API Endpoints

| Method | Path | Response |
|--------|------|----------|
| GET | `/conversations/{id}/files` | `FileRecord[]` |
| GET | `/library` | `FileRecord[]` (all conversations, paginated) |

### Frontend Components

**Sidebar Files Section:**
- Shown when current conversation has files
- File icon based on type (FileCode, FileText, FileSpreadsheet, Image, File)
- File name + size (formatted: KB/MB)
- Click → opens file in computer panel

**API Client:**
- `listConversationFiles(conversationId)` → `Promise<FileRecord[]>`
- `listLibrary(limit, offset)` → `Promise<FileRecord[]>`

---

## 21. Semantic Memory

Persistent knowledge store that the agent can write to and query from. Stores facts, entities, and relationships.

### Backend Components (`src/memory/mod.rs`)

**Storage:** SQLite at `{runtime_dir}/memory.db` (WAL mode)

**Fact Storage:**
```
Fact { id, content, category, confidence, source, access_count, created_at, access_at }
```

**Capabilities:**
1. **Store** — save fact with TF-IDF embedding, deduplicate (cosine sim ≥ 0.92)
2. **Search** — semantic vector search + keyword fallback, boost by confidence and access frequency
3. **Entity Graph** — store entities (person/company/project/place/event) and typed relationships

**Embeddings:** Local TF-IDF hash (384 dimensions, FNV-1a, bigrams with 0.5 weight). No external API needed.

**Maintenance:** Auto-decay confidence for old agent-inferred facts, prune low-confidence unused facts.

### API Endpoints

| Method | Path | Body | Response |
|--------|------|------|----------|
| GET | `/memory` | Query: limit, offset | `MemoryFact[]` |
| POST | `/memory` | `{ content, category? }` | `{ message }` |
| PUT | `/memory/{id}` | `{ content }` | — |
| DELETE | `/memory/{id}` | — | — |

### Frontend Components

**Settings Modal → Memory Tab:**
- Search bar with real-time filtering
- "Add Memory" button → inline input with category selector
- Memory list with:
  - Content text (truncated)
  - Category badge
  - Source badge: "You" (blue, user_stated) / "Agent" (gray, agent_inferred)
  - Edit button → inline text editing with save/cancel
  - Delete button with confirmation

**API Client:**
- `listMemory(limit, offset)` → `Promise<MemoryFact[]>`
- `createMemory(content, category)` → `Promise<{ message }>`
- `updateMemory(id, content)` → `Promise<void>`
- `deleteMemory(id)` → `Promise<void>`

---

## 22. Session Replay

Replay past conversations step-by-step with a visual timeline and auto-play.

### Frontend Components (no backend dependency — reconstructs from loaded messages)

**State:**
- `replayMode: boolean` — replay UI active
- `replaySegments: ReplaySegment[]` — timeline data
- `replayIndex: number` — current position (-1 = none)
- `replayPlaying: boolean` — auto-advancing
- `replaySpeed: number` — 1, 2, or 5x

**ReplaySegment:**
```typescript
{
  type: "user" | "assistant" | "tool" | "thinking"
  label: string       // first 60 chars of content
  messageId: string   // links to ChatMessage.id
  timestamp: number
}
```

**ReplayTimeline Component:**
- Compact horizontal bar at top of chat area (only when `replayMode=true`)
- Play/pause button (left)
- Colored segment bars (proportional width by type):
  - User → blue (#3b82f6), width 8px
  - Assistant → green (#22c55e), width 10px
  - Tool → purple (#a855f7), width 6px
  - Thinking → gray (#9ca3af), width varies
- Active segment: taller (16px vs 10px), full opacity
- Past segments: full opacity; future segments: 35% opacity
- Speed toggle button (right): cycles 1x → 2x → 5x
- Hover on segment → tooltip with type + label

**Replay Button:**
- In conversation header, right side
- Only shown when `!isStreaming && messages.length > 0`
- Toggle: "Replay" / "Exit Replay"

**Playback Logic:**
- `toggleReplay()` → build segments from messages, activate mode
- `scrollToSegment(index)` → scroll message into view (`scrollIntoView smooth`), update index
- `toggleReplayPlay()` → start/stop interval timer
- Timer interval: `2000 / replaySpeed` ms between advances
- Auto-stops at end of segments

**Message IDs:** Each rendered message div has `id={`msg-${msg.id}`}` for scroll targeting.

---

## 23. Sidebar & Navigation

Persistent sidebar with conversation list, navigation, and settings access.

### Frontend Components

**Sidebar Component** (`ui/src/components/sidebar/sidebar.tsx`):

**Layout:**
- Fixed width 260px, dark background (#171717)
- Three sections: header, scrollable content, footer

**Header:**
- Close button (collapse sidebar)
- New conversation button

**Content:**
- "Dashboard" link → navigates to `/overview`
- "Recent Chats" section:
  - Conversation list ordered by `updated_at` DESC
  - Each item: title (truncated), hover → trash icon
  - Active conversation highlighted
  - Click → navigate to `/conversation/{id}`
- "Files" section (conditional — shown when current conversation has files):
  - File icons by type
  - Filename + formatted size
  - Click → `onFileClick(file)` callback

**Footer:**
- User avatar + name
- Settings button → opens SettingsModal

**Props:**
```typescript
{
  isOpen: boolean
  onClose: () => void
  conversations: Conversation[]
  currentId?: string
  activePage?: "dashboard"
  onNewChat: () => void
  onSelectChat: (id: string) => void
  onDeleteChat?: (id: string) => void
  onFileClick?: (file: FileRecord) => void
}
```

**Responsive:** Sidebar toggles via PanelLeft button in the conversation header when closed.

---

## 24. Settings Modal

User settings with profile, password, and memory management tabs.

### Frontend Components

**SettingsModal** (inside sidebar component):

**3 Tabs:**

**Profile Tab:**
- Avatar (placeholder circle)
- Name input
- Email input
- Role input
- Save button (currently UI-only, no backend persistence)

**Password Tab:**
- Current password input
- New password input
- Confirm password input
- Save button (currently UI-only)

**Memory Tab:**
- Search bar → filters displayed memories by content match
- "Add Memory" button:
  - Expands inline input
  - Category dropdown (general, technical, preference, workflow)
  - Content textarea
  - Save → `createMemory(content, category)`
- Memory list:
  - Each fact: content text, category badge, source badge
  - Edit button → inline text editing → `updateMemory(id, content)`
  - Delete button → `deleteMemory(id)`

**Modal Behavior:**
- Overlay with backdrop click to close
- Slide-in animation
- Tab switching preserves state within session

---

## 25. Reinforcement Learning — Bandits

Adaptive decision-making system that learns which strategies work best for different request types.

### Backend Components (`src/learning/bandit.rs`)

**Three Binary Decisions (per request_type):**

| Decision | Question | Effect |
|----------|----------|--------|
| `load_skill` | Should we auto-load a skill? | Injects skill methodology into prompt |
| `spawn_agents` | Should we use sub-agents? | Enables parallel task delegation |
| `probe_first` | Should we probe before executing? | Runs lightweight validation first |

**Two Algorithm Layers:**

**Thompson Sampling (≥5 observations):**
- Beta-distributed arms: `yes` and `no`
- Sample from Beta(alpha, beta) for each arm
- Act on higher sample if confidence ≥ 60%

**LinUCB Contextual (≥10 observations):**
- 8-feature context vector per request:
  - word_count, code_terms, error_terms, data_terms, research_terms, file_paths, is_question, complexity
- UCB score = θᵀx + α√(xᵀA⁻¹x)
- Ridge regression update: A += xxᵀ, b += reward·x

**Update Flow:**
1. Agent run completes → trajectory reward computed
2. For each decision made during the run → update corresponding arm
3. Save bandit state to `memory/learned/bandits.json`

### SSE Event

| Event | Payload |
|-------|---------|
| `bandit_action` | `{ action: string, confidence: number }` |

### Frontend Display

Terminal log: "Auto-loaded: {action} ({confidence}% confidence)"

---

## 26. Reinforcement Learning — Trajectories

Execution logging and reward computation for learning from past performance.

### Backend Components (`src/learning/trajectory.rs`)

**Trajectory Record:**
- Request text + classified type (19 categories)
- Tool call log: each call with name, duration, success, output length
- Token usage + cost
- Outcome: completed / error / cancelled / max_turns
- Composite reward (0.0–1.0)

**Reward Signals (weighted):**

| Signal | Weight | Scoring |
|--------|--------|---------|
| completion | 0.20 | 1.0 if finished without error |
| no_retry | 0.20 | 0.0 if user used /undo or /retry |
| no_errors | 0.10 | ratio of successful tool calls |
| efficiency | 0.15 | expected vs actual tool count |
| self_score | 0.15 | from agent's reflect tool |
| implicit | 0.10 | detected from user's next message |
| base | 0.10 | awarded for attempting |

**Request Classification (19 categories):**
code_debug, code_build, code_review, code_test, ops_deploy, ops_automate, ops_incident, research, investigation, report, kpi, comparison, trend, cohort, forecast, segment, funnel, schema, explain, general

**Implicit Signal Detection:**
- Correction: "wrong", "fix", "actually" → negative
- Satisfaction: "perfect", "thanks", "exactly" → positive
- Follow-up: related question → neutral-positive
- Abandonment: topic change without acknowledgment → negative

**Storage:** JSON files in `memory/trajectories/`

**Aggregation (every 20 trajectories):**
- Generates `memory/learned/patterns.json`
- Contains: tool preferences, skill rankings, spawn recommendations, common mistakes
- Injected into system prompt at startup

---

## 27. Task Queue & Workers

Redis-backed distributed task processing for horizontally scalable agent execution.

### Backend Components

**Queue** (`src/server/queue.rs`):

**Redis Key Patterns:**

| Key | Type | TTL | Purpose |
|-----|------|-----|---------|
| `maven:tasks` | LIST | — | Global FIFO task queue |
| `maven:lock:{conv_id}` | STRING (NX) | 600s | Conversation execution lock |
| `maven:pending:{conv_id}` | LIST | — | Per-conversation overflow |
| `maven:events:{conv_id}` | PUBSUB | — | SSE event channel |
| `maven:resp:{conv_id}:{confirm_id}` | LIST | 300s | Interactive response buffer |

**Worker** (`src/server/worker.rs`):
- N concurrent worker threads (configurable, default 4)
- Each thread: own single-threaded Tokio runtime
- Task loop: BRPOP from `maven:tasks` (5s timeout)
- Lock acquisition: SET NX with 600s TTL
- If locked → enqueue to pending
- If acquired → run task → drain pending → unlock

**Forwarder Thread:**
- Separate thread per task execution
- Own Tokio runtime (prevents event publishing from blocking agent)
- Converts UiEvents → SsePayloads → Redis PUBSUB
- Handles interactive events via BLPOP

**Key Properties:**
- No "agent already running" errors (messages queue)
- Horizontally scalable (multiple API + worker processes)
- Per-conversation ordering (lock ensures sequential execution)
- Stateless API servers (all coordination via Redis)

### Binary Entry Points

| Binary | Purpose | Args |
|--------|---------|------|
| `maven-server` | API server (HTTP/SSE) | `--port N`, `--with-workers` |
| `maven-worker` | Standalone worker process | `--concurrency N` |

---

## 28. Run State Tracking

Tracks the real-time status of each agent execution for UI polling and history.

### Backend Components

**Database Table: `runs`**

| Column | Type | Notes |
|--------|------|-------|
| `id` | VARCHAR(36) | UUID |
| `conversation_id` | VARCHAR(36) | FK → conversations |
| `status` | VARCHAR(20) | queued/thinking/tool_running/awaiting_user/completed/failed |
| `current_tool` | VARCHAR(100) | Currently executing tool name |
| `tool_args` | TEXT | Current tool arguments summary |
| `screenshot_path` | VARCHAR(500) | Latest browser screenshot |
| `tokens_sent` | INT | Cumulative input tokens |
| `tokens_recv` | INT | Cumulative output tokens |
| `tool_count` | INT | Number of tool calls |
| `error_message` | TEXT | Failure reason |
| `created_at` | TIMESTAMP | — |
| `updated_at` | TIMESTAMP | ON UPDATE |
| `completed_at` | TIMESTAMP | NULL until finished |

**State Transitions (updated by worker forwarder):**
- `stream_start` → status: "thinking"
- `tool_start` → status: "tool_running", current_tool, tool_args
- `bash_confirm/ask_user/checkpoint/browser_handoff` → status: "awaiting_user"
- `turn_summary` → tokens_sent, tokens_recv updated
- `tool_result` for write_file → file record inserted
- `tool_result` for browser → screenshot_path updated
- Agent completes → status: "completed", completed_at set
- Agent fails → status: "failed", error_message set

### API Endpoint

| Method | Path | Response |
|--------|------|----------|
| GET | `/conversations/{id}/run` | `Run` object or 404 |

### Frontend Components

**Run Interface:**
```typescript
Run {
  id: string
  conversation_id: string
  status: "queued" | "thinking" | "tool_running" | "awaiting_user" | "completed" | "failed"
  current_tool: string | null
  tool_args: string | null
  screenshot_path: string | null
  tokens_sent: number
  tokens_recv: number
  tool_count: number
  error_message: string | null
  created_at: string
  updated_at: string
  completed_at: string | null
}
```

**Usage:** On conversation load, `getActiveRun(convId)` checks if an agent is currently running. If status is not completed/failed, the UI connects SSE to resume receiving events.

---

## 29. Safety & Limits

Multi-layer safety system preventing dangerous operations, overspending, and abuse.

### Backend Components

**SQL Safety** (`src/safety/`):
- Blocks DDL/DML: INSERT, UPDATE, DELETE, DROP, ALTER, TRUNCATE, CREATE, GRANT, REVOKE
- Auto-injects LIMIT clause on SELECT queries
- Query timeout: 30s

**Git Safety** (`src/tools/git.rs`):
- Blocks: push --force, reset --hard, clean -f, branch -D
- All other git commands allowed

**Spending Limits** (`src/safety/limits.rs`):
- `LimitsConfig` loaded from `limits.json`
- Daily USD spend cap (tracked per UTC day, auto-resets)
- Per-tool hourly rate limits (e.g., email_send: 10/hour)
- Both checked before tool execution

**Tool Categories:**
- ReadOnly → safe to parallelize (grep, search, read)
- StateMutating → sequential only (bash, write, git)
- Interactive → blocking, one at a time (ask_user)

**Bash Confirmation:** Every bash command requires user approval (Y/n) — see Feature 6.

**Secret Hygiene:** API keys, passwords, tokens never in output or logs.

---

## 30. Approval Queue

Queues high-stakes actions for user review before execution.

### Backend Components (`src/approval.rs`)

**Proposal:**
```rust
Proposal {
  id: String,
  tool: String,
  arguments: String,
  summary: String,
  reason: String,
  status: "pending" | "approved" | "rejected",
  created_at: String,
  resolved_at: Option<String>,
}
```

**Storage:** JSON files in `{runtime_dir}/pending/{id}.json`

**Operations:**
- `propose(arguments)` — creates pending proposal
- `list_pending(base)` — lists all unresolved proposals
- `approve(base, id)` — executes the queued tool call
- `reject(base, id, reason)` — marks rejected
- `approve_all(base)` — batch approve
- `cleanup(base)` — removes resolved proposals older than 7 days

**Tool:** `propose_action` — agent can queue an action instead of executing directly

---

## 31. Scheduler & Webhooks

Background automation for recurring tasks and event-driven agent triggers.

### Backend Components (`src/scheduler.rs`, `src/ingest.rs`)

**Scheduler:**
- Cron-based recurring tasks
- `ScheduleEntry { id, name, cron, command, enabled, last_run }`
- Checks every 60 seconds for due tasks
- Runs as headless agent (no UI, output to log files)
- Skill resolution: commands starting with `/` load the corresponding skill

**Webhook Server:**
- Listens on port 9123 (configurable via `WEBHOOK_PORT`)
- `POST /webhook/{channel_name}` → validates auth → runs headless agent
- Returns 202 Accepted (async execution)
- Template variable: `{{payload}}` replaced with request body

**File Watcher:**
- Polls configured directories for changes
- `WatcherConfig { id, directory, glob, command, debounce_secs }`
- Template variable: `{{file}}` replaced with changed file path

**Storage:** `schedule.json`, `webhooks.json`, `watchers.json` in runtime dir

**Logging:** All daemon outputs go to `logs/` directory with timestamped filenames

---

## 32. Context Management

Intelligent context window management to stay within LLM token limits.

### Backend Components

**Auto-compaction** (in agent loop):
- Triggered when context exceeds 80% of `CONTEXT_WINDOW` (default 200,000)
- Trims oldest messages, keeps system prompt + last 4-6 messages
- Emits `UiEvent::ContextUpdate { context_pct }` with current usage percentage

**Context Trimming** (in `src/llm/mod.rs`):
- Large tool results (>4000 chars) truncated to 2000 chars
- Messages dropped from oldest when total exceeds context window
- Prompt caching: system message and last user message marked with `cache_control: ephemeral`

**Checkpoint Pauses:**
- Every N turns (default 25, configurable via `CHECKPOINT_INTERVAL`, 0 = never)
- Agent pauses and emits checkpoint event
- Web UI auto-continues (CLI REPL requires user input)

### SSE Event

| Event | Payload |
|-------|---------|
| `context_update` | `{ context_pct: number }` |

### Frontend Display

Terminal log: "Context: {pct}% used"

### Models Endpoint

| Method | Path | Response |
|--------|------|----------|
| GET | `/models` | `{ default_model: string, utility_model: string }` |

Utility model is used for classification, distillation, and reflection (cheaper than default).
