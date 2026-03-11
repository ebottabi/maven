# Maven Runtime — Complete End-to-End System Design

## 1. High-Level Architecture

```
┌─────────────────────────────────────────────────────────────────────┐
│                        MAVEN RUNTIME                                │
│                                                                     │
│  ┌──────────┐   ┌──────────┐   ┌──────────┐   ┌────────────────┐  │
│  │ TUI Mode │   │ Server   │   │ Daemon   │   │ Standalone     │  │
│  │ (REPL)   │   │ Mode     │   │ Mode     │   │ Binaries       │  │
│  │ main.rs  │   │ --serve  │   │ --daemon │   │ server/worker  │  │
│  └────┬─────┘   └────┬─────┘   └────┬─────┘   └───────┬────────┘  │
│       │              │              │                   │           │
│       └──────────────┴──────────────┴───────────────────┘           │
│                              │                                      │
│                    ┌─────────▼──────────┐                          │
│                    │   AGENT LOOP       │                          │
│                    │   agent/mod.rs     │                          │
│                    └─────────┬──────────┘                          │
│                              │                                      │
│         ┌────────────────────┼────────────────────┐                │
│         ▼                    ▼                    ▼                │
│  ┌──────────┐    ┌───────────────┐    ┌────────────────┐          │
│  │ LLM      │    │ TOOLS (27)    │    │ LEARNING (5    │          │
│  │ llm/     │    │ tools/        │    │  layers)       │          │
│  │ OpenRouter│    │ bash,browser, │    │ trajectory,    │          │
│  │ streaming │    │ files,web,db, │    │ experience,    │          │
│  │          │    │ git,memory... │    │ patterns,      │          │
│  └──────────┘    └───────────────┘    │ bandits,GRPO   │          │
│                                       └────────────────┘          │
│                                                                     │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │ PERSISTENCE                                                   │  │
│  │ memory/ (JSON+SQLite) │ MySQL (server) │ Redis (queue+SSE)  │  │
│  └──────────────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────────────┘
         │
         │ HTTP + SSE
         ▼
┌─────────────────────────────────────────────────────────────────────┐
│                     FRONTEND (React + Vite)                         │
│  Overview → Conversation → Sidebar                                 │
│  SSE streaming ← agent events                                      │
│  Computer Panel (terminal / file / browser)                        │
└─────────────────────────────────────────────────────────────────────┘
```

The Maven Runtime is a single Rust binary that combines LLM-powered reasoning with tool use, sub-agent delegation, and a 5-layer reinforcement learning system. It's domain-agnostic — data analysis, code engineering, research, operations, browser automation, and more.

---

## 2. Source Layout

### Rust Backend (`src/`)

| File/Module | Lines | Purpose |
|-------------|-------|---------|
| `main.rs` | 811 | Entry point, REPL loop, 3-mode startup, system prompt assembly, command dispatch |
| `lib.rs` | ~30 | Public module exports for all subsystems |
| `agent/mod.rs` | 650+ | Core agent loop — streaming, tool dispatch, sub-agent orchestration, trajectory tracking, bandit decisions, checkpoints, auto-compaction |
| `llm/mod.rs` | 761 | OpenRouter streaming client, SSE parsing, payload construction, context trimming, prompt caching, cost estimation |
| `types.rs` | 81 | Message types (System/User/Assistant/Tool), ToolCall, ToolDef, TokenUsage |
| `config.rs` | 236 | Config from env vars, Profile, AuthState, runtime_dir() resolution |
| `error.rs` | 32 | AgentError enum: Provider, Tool, Safety, Config, Aborted, Cancelled, Io, Json |
| `tools/mod.rs` | 54KB | Tool registry — maps tool names to implementations, tool definitions for LLM |
| `tools/bash.rs` | — | Shell execution with user confirmation via oneshot channel |
| `tools/browser.rs` | 25KB | Chromiumoxide headless Chrome — navigate, click, type, screenshot, evaluate_js |
| `tools/files.rs` | — | read_file, write_file, list_files |
| `tools/code_edit.rs` | — | Find-and-replace editing with uniqueness validation |
| `tools/clickhouse.rs` | 8KB | Native ClickHouse HTTP queries with SQL safety, auto-LIMIT |
| `tools/web.rs` | — | Tavily API search + extract, direct HTTP fallback |
| `tools/grep.rs` | — | Recursive regex search, skips .git/node_modules/target |
| `tools/glob_tool.rs` | — | File pattern matching via glob crate |
| `tools/git.rs` | — | Safe git commands — blocks destructive ops |
| `tools/http.rs` | — | General HTTP requests, 30s timeout, 10KB body truncation |
| `tools/skill.rs` | — | Skill loading — resolves names across flat + 8 subdirectories |
| `tools/probe.rs` | 17KB | Pre-execution validation for 7 tools |
| `tools/reasoning.rs` | — | think (scratchpad) and reflect (self-assessment) |
| `tools/memory.rs` | — | Semantic memory store/search (SQLite) |
| `tools/email.rs` | 11KB | Gmail integration (send, search, read, mark) |
| `tools/calendar.rs` | 12KB | Google Calendar CRUD |
| `tools/document.rs` | 11KB | Google Docs/Sheets integration |
| `tools/contacts.rs` | — | Google Contacts CRUD |
| `tools/tasks.rs` | — | Google Tasks integration |
| `tools/notification.rs` | — | Desktop notifications |
| `tools/weather.rs` | — | Weather API |
| `tools/maps.rs` | — | Google Maps |
| `tools/currency.rs` | — | Currency conversion |
| `tools/file_gen.rs` | 10KB | Generate structured outputs (CSV, JSON, HTML) |
| `tools/sandbox.rs` | — | Isolated Python code execution |
| `tui/events.rs` | 168 | UiEvent enum (20 variants), UserAction, UiChannels |
| `tui/mod.rs` | 200+ | Ratatui TUI — App struct, event loop, chat rendering |
| `tui/layout.rs` | — | Ratatui layout constraints |
| `safety/limits.rs` | 150+ | SpendingTracker, RateLimiter, LimitsConfig |
| `memory/mod.rs` | 200+ | SQLite semantic memory — facts, entities, embeddings |
| `learning/trajectory.rs` | 200+ | Trajectory logging, composite reward scoring, request classification |
| `learning/bandit.rs` | 150+ | Thompson Sampling + LinUCB contextual bandits |
| `learning/experience.rs` | — | Experience retrieval from high-scoring past trajectories |
| `learning/learned.rs` | 100+ | Aggregated pattern generation (every 20 trajectories) |
| `learning/distill.rs` | 100+ | GRPO insight distillation + Reflexion from failures |
| `learning/synthesis.rs` | — | Skill synthesis from successful trajectory patterns |
| `approval.rs` | 100+ | Proposal queue for side-effect tools, approve/reject workflow |
| `auth/vault.rs` | 100+ | AES-256-GCM encrypted credential storage, machine-bound keys |
| `scheduler.rs` | 100+ | Cron scheduler, de-duplicated per minute |
| `ingest.rs` | 100+ | Webhook server + file watchers → trigger agent runs |
| `server/mod.rs` | 145 | Axum HTTP server setup, routes, CORS, AppState |
| `server/routes.rs` | 150+ | API endpoint handlers |
| `server/db.rs` | 20KB | MySQL schema, migrations, CRUD for conversations/messages/runs |
| `server/queue.rs` | 100+ | Redis task queue, locks, pending queues, response bus |
| `server/sse.rs` | — | UiEvent → SsePayload conversion, Redis PUBSUB publishing |
| `server/worker.rs` | 467 | Background workers — dequeue, lock, run agent, forward events |
| `bin/server.rs` | 4.5KB | Standalone HTTP server binary |
| `bin/worker.rs` | 3.9KB | Standalone worker binary |

### Frontend (`ui/src/`)

| File | Purpose |
|------|---------|
| `main.tsx` | React entry point, imports global CSS |
| `App.tsx` | Root component with BrowserRouter |
| `routes/routes.tsx` | Route definitions (/, /overview, /conversation/:id) |
| `api/client.ts` | HTTP API client (fetch-based) |
| `api/sse.ts` | EventSource SSE client |
| `api/types.ts` | TypeScript interfaces for backend data + SSE events |
| `pages/overview/overview.tsx` | Landing page with suggestion cards |
| `pages/conversation/conversation.tsx` | Main chat interface (2071 lines) |
| `components/sidebar/sidebar.tsx` | Collapsible sidebar with conversation list + settings |
| `components/markdown/markdown.tsx` | Markdown renderer with GFM + syntax highlighting |
| `lib/utils.ts` | classNames utility |
| `assets/styles/base.css` | Tailwind directives |
| `assets/styles/global.css` | Custom global styles + animations |

### Prompts & Config

| Path | Purpose |
|------|---------|
| `prompts/system.md` | Main system prompt (256 lines) |
| `prompts/context/business_context.md` | Date/timezone template variables |
| `prompts/context/schema_injection.md` | Cached table schemas for LLM |
| `prompts/context/query_history.md` | Past successful queries |
| `prompts/skills/` | 49 skill files across 8 subdirectories |
| `agents/` | 8 sub-agent specialist prompts |
| `Cargo.toml` | Rust dependencies (tokio, axum, reqwest, sqlx, redis, ratatui, chromiumoxide, aes-gcm) |
| `.env` | Runtime configuration (API keys, model IDs, database URLs) |

---

## 3. Three Execution Modes

The single Rust binary (`main.rs`) supports three modes:

### Mode 1: Interactive TUI (default)
```
cargo run
```
- Ratatui-based terminal UI with chat viewport, input area, toolbar, status bar
- `UiChannels` bidirectional mpsc channels: agent→UI events, UI→agent user actions
- Crossterm non-blocking input, history persistence (~/.agentic_history, 500 entries)
- Modals for bash confirm, ask_user, checkpoint, help
- CLI commands: `/clear`, `/compact`, `/undo`, `/retry`, `/model`, `/usage`, `/save`, `/auth`, `/schedule`, `/goals`, `/pending`, `/approve`, `/reject`, `/synth`, `/webhook`, `/watcher`

### Mode 2: HTTP Server (`--serve`)
```
cargo run -- --serve --port 3001
```
- Axum HTTP server + Redis task queue + MySQL persistence
- Workers dequeue from Redis, run agents, publish SSE events
- Frontend connects via HTTP API + EventSource
- Horizontally scalable — multiple API servers and workers share Redis

### Mode 3: Daemon (`--daemon`)
```
cargo run -- --daemon
```
- Cron scheduler (5-field expressions, de-duplicated per minute)
- Webhook server (`POST /webhook/{channel}`) triggers headless agent runs
- File watchers (directory + glob, debounced) trigger agent runs
- All runs logged to `~/.maven-runtime/logs/`

### Standalone Binaries
- `maven-server` (`src/bin/server.rs`) — HTTP API only
- `maven-worker` (`src/bin/worker.rs`) — Worker process only (connects to Redis, processes queue)

---

## 4. The Agent Loop — Core Engine

**File:** `src/agent/mod.rs` (~650 lines)

This is the heart of the system. Every execution mode — TUI, server worker, daemon — calls `agent::run()`.

### RunStats Output
```rust
pub struct RunStats {
    pub tokens_sent: u32,
    pub tokens_received: u32,
    pub cache_read: u32,
    pub tool_uses: u32,
    pub duration_secs: f64,
    pub cost: f64,
}
```

### Execution Flow

```
agent::run(config, messages, ui_tx, user_input) -> Result<RunStats>
    │
    ├─ 1. TRAJECTORY SETUP
    │     TrajectoryBuilder::new() — starts recording execution
    │
    ├─ 2. EXPERIENCE INJECTION
    │     Find high-scoring (≥0.7) past trajectories of same request_type
    │     Extract: tool patterns, query patterns, skill rankings, spawn insights
    │     Inject as context into the message array
    │
    ├─ 3. BANDIT DECISIONS (before first turn)
    │     Thompson Sampling + LinUCB decide:
    │     • should_load_skill? → auto-load matching skill .md
    │     • should_spawn_agents? → hint for agent to use sub-agents
    │     • should_probe_first? → enable pre-validation on tool calls
    │
    ├─ 4. TURN LOOP ─────────────────────────────────────────
    │     │
    │     ├─ Checkpoint pause (every N turns, default 25)
    │     │   Sends UiEvent::Checkpoint, blocks on response
    │     │
    │     ├─ Spending limit check (daily_spend_usd cap)
    │     │
    │     ├─ Auto-compaction if >80% context window used
    │     │   Trims older messages, keeps system + last N
    │     │
    │     ├─ STREAMING TOOL DISPATCH ──────────────────────
    │     │   │
    │     │   │  1. Start HTTP SSE stream to OpenRouter
    │     │   │  2. Create FuturesUnordered for parallel tools
    │     │   │
    │     │   │  3. tokio::select! loop {
    │     │   │       byte_chunk = stream.next() => {
    │     │   │         feed to StreamProcessor
    │     │   │         emit UiEvent::TextDelta for each text chunk
    │     │   │         check processor.take_ready_tools()
    │     │   │         → dispatch non-interactive tools immediately
    │     │   │       }
    │     │   │
    │     │   │       tool_result = futures.next() => {
    │     │   │         collect completed tool results
    │     │   │       }
    │     │   │     }
    │     │   │
    │     │   ├─ NON-INTERACTIVE tools → FuturesUnordered
    │     │   │   (file ops, grep, glob, web, http, schema, skill)
    │     │   │   Execute in parallel WHILE LLM still streaming
    │     │   │
    │     │   ├─ INTERACTIVE tools → oneshot channel (blocks agent)
    │     │   │   bash       → BashConfirm event, waits for bool
    │     │   │   ask_user   → AskUser event, waits for String
    │     │   │   think      → Thought event (no side effects)
    │     │   │   reflect    → Reflect event (self-assessment)
    │     │   │   spawn_agent→ runs sub-agent (max 15 turns, no recursion)
    │     │   │
    │     │   └─ Collect all results → push Tool messages to history
    │     │
    │     ├─ If no tool_calls and has text → conversation turn done, exit loop
    │     ├─ If tool_calls → loop back for next turn
    │     │
    │     └─ BANDIT UPDATES per turn (update α/β or ridge regression)
    │
    ├─ 5. TRAJECTORY RECORDING
    │     Composite reward scoring (6 dimensions, weighted to 0–1):
    │     • completion (0.20): 1.0 if finished without error
    │     • no_retry (0.20): 1.0 unless user invoked /undo or /retry
    │     • no_errors (0.10): ratio of successful tool calls
    │     • efficiency (0.15): expected vs actual tool count
    │     • self_score (0.15): from agent's reflect assessment
    │     • implicit (0.20): user behavior signals (correction, satisfaction, follow_up, abandonment)
    │     Save to memory/trajectories/ as JSON
    │
    └─ 6. BACKGROUND LEARNING (spawns separate thread with own tokio runtime)
          • GRPO distillation: every 5 trajectories per type → 3-7 actionable rules
          • Reflexion: score < 0.5 → LLM asks "what went wrong?" + stores fix
          • Pattern aggregation: every 20 trajectories → tool preferences, skill rankings
```

### Streaming Tool Dispatch — The Key Innovation

Rather than wait for the LLM to finish generating before executing tools, the agent starts executing non-interactive tools **while tokens are still streaming**. The `StreamProcessor` detects when a tool call's JSON is complete mid-stream and returns it via `take_ready_tools()`:

```rust
// Simplified from agent/mod.rs
let mut stream = llm::prepare_stream(config, &messages).await?;
let mut processor = StreamProcessor::new();
let mut early_futures = FuturesUnordered::new();

loop {
    tokio::select! {
        chunk = stream.next() => {
            processor.feed(chunk);
            // Emit text deltas to UI
            if let Some(text) = processor.take_text() {
                ui_tx.send(UiEvent::TextDelta(text));
            }
            // Check if any tool calls are complete mid-stream
            for tool in processor.take_ready_tools() {
                ui_tx.send(UiEvent::ToolStart { name: tool.name.clone(), .. });
                early_futures.push(execute_tool(tool));
            }
        }
        result = early_futures.next() => {
            // Collect early results while stream continues
            completed_results.push(result);
        }
    }
    if processor.is_done() { break; }
}
```

This means a tool like `read_file` can finish executing before the LLM finishes its response text, saving significant wall-clock time.

### Sub-Agent Architecture
- Spawned via `spawn_agent` tool call with a task description
- Isolated context: own messages array, own system prompt (generic)
- Max 15 turns, no access to `ask_user` or `spawn_agent` (no recursion)
- Multiple sub-agents run concurrently via `FuturesUnordered`
- Communicate via files in `output/` directory
- All output buffered — only surfaces through the parent agent
- Share same safety constraints (read-only DB, SQL blocking)

---

## 5. LLM Integration

**File:** `src/llm/mod.rs` (761 lines)

### OpenRouter Streaming

All LLM calls go through OpenRouter — never direct provider APIs. Models configured via environment variables (`DEFAULT_MODEL`, `UTILITY_MODEL`).

```
┌──────────┐   SSE stream (reqwest)   ┌──────────────┐
│ Agent    │ ─────────────────────────► │ OpenRouter   │
│ Loop     │ ◄───────────────────────── │ (any model)  │
└──────────┘   text chunks + tools     └──────────────┘
```

### StreamProcessor

Incremental SSE parser that detects tool calls mid-stream:
- `feed(bytes)` — parses SSE data chunks, emits text via callback, tracks tool call JSON
- `take_ready_tools()` — returns tool calls whose JSON arguments are complete
- `is_done()` — checks `[DONE]` signal
- `finish()` — returns final `AssistantMsg` with token usage stats

### Prompt Caching

```json
{ "cache_control": { "type": "ephemeral" } }
```

Applied to:
1. **System message** — saves re-processing the ~5KB prompt every turn
2. **Last user message** — benefits follow-up turns in same conversation

### Context Management

```
Context Budget: CONTEXT_WINDOW (default 200,000 tokens)

If estimated input > 80% of window:
  Step 1: Truncate tool results > 4000 chars → first 1000 + last 1000 chars
  Step 2: If still over → drop oldest messages (keep system + last N)
  Step 3: Insert "[context trimmed — earlier messages removed]" marker
```

### Auto-Compaction (agent loop)
When context pressure > 80%, the agent loop calls compact:
- Keeps system message + last 4 messages
- Inserts summary marker so agent knows context was trimmed

### Cost Estimation
Per-model pricing table covering: Claude Sonnet, Claude Opus, Claude Haiku, GPT-4o, o3, Gemini. Used for real-time cost tracking in TurnSummary events and spending limit enforcement.

---

## 6. Tools System (27 tools)

**File:** `src/tools/mod.rs` (54KB) + individual tool files

### Tool Registry

The `execute()` function dispatches by tool name. The `definitions()` function returns `ToolDef[]` (JSON Schema) for the LLM to know what tools are available.

### Complete Tool List

| # | Tool | File | Category | Behavior |
|---|------|------|----------|----------|
| 1 | `bash` | bash.rs | Shell | User confirmation required via oneshot channel |
| 2 | `read_file` | files.rs | Files | Read file contents |
| 3 | `write_file` | files.rs | Files | Write file, creates parent dirs |
| 4 | `list_files` | files.rs | Files | List directory contents |
| 5 | `code_edit` | code_edit.rs | Files | Find-and-replace, fails on non-unique match unless `replace_all` |
| 6 | `grep_search` | grep.rs | Search | Recursive regex, skips .git/node_modules/target |
| 7 | `glob_search` | glob_tool.rs | Search | File pattern matching, up to 100 results |
| 8 | `git` | git.rs | VCS | Blocks push --force, reset --hard, clean -f, branch -D |
| 9 | `http_request` | http.rs | HTTP | GET/POST/PUT/DELETE/PATCH/HEAD, 30s timeout, 10KB truncation |
| 10 | `clickhouse_query` | clickhouse.rs | Database | Read-only SQL, auto-LIMIT, blocks DDL/DML, CSV/Pretty/JSON |
| 11 | `schema_discover` | clickhouse.rs | Database | Schema discovery with 1-hour disk cache |
| 12 | `web_search` | web.rs | Web | Tavily API, returns answer + up to 10 results |
| 13 | `web_fetch` | web.rs | Web | Tavily extract preferred, direct HTTP fallback, HTML→text |
| 14 | `browser_open` | browser.rs | Browser | Chromiumoxide headless Chrome, navigates to URL |
| 15 | `browser_action` | browser.rs | Browser | click, type, screenshot, scroll, wait, evaluate_js, get_content |
| 16 | `browser_close` | browser.rs | Browser | Close browser session |
| 17 | `load_skill` | skill.rs | Agent | Load skill .md from prompts/skills/ (8 subdirectories) |
| 18 | `think` | reasoning.rs | Agent | Internal reasoning scratchpad, no side effects |
| 19 | `reflect` | reasoning.rs | Agent | Self-assessment: continue/adjust/escalate |
| 20 | `ask_user` | (inline) | Agent | Blocks on user response via oneshot channel |
| 21 | `spawn_agent` | (inline) | Agent | Delegate to concurrent sub-agent |
| 22 | `email` | email.rs | Google | Gmail: send, search, read, mark_read |
| 23 | `calendar` | calendar.rs | Google | Google Calendar: create, list, delete, get events |
| 24 | `document` | document.rs | Google | Google Docs/Sheets: create, append, read |
| 25 | `contacts` | contacts.rs | Google | Google Contacts CRUD |
| 26 | `tasks` | tasks.rs | Google | Google Tasks integration |
| 27 | `notification` | notification.rs | Utility | Desktop notifications |
| 28 | `weather` | weather.rs | Utility | Weather API |
| 29 | `maps` | maps.rs | Utility | Google Maps |
| 30 | `currency` | currency.rs | Utility | Currency conversion |
| 31 | `memory` | memory.rs | Utility | Semantic memory store/search (SQLite) |
| 32 | `file_gen` | file_gen.rs | Utility | Generate CSV, JSON, HTML, Markdown |
| 33 | `sandbox` | sandbox.rs | Utility | Isolated Python code execution |

### Probe System (Pre-Execution Validation)

**File:** `src/tools/probe.rs` (17KB)

Lightweight validation before expensive operations. Controlled by bandits (should_probe_first decision):

| Tool | Probe Action |
|------|-------------|
| `clickhouse_query` | Run query with LIMIT 10 to validate syntax/schema |
| `bash` | Check file targets exist for rm/mv/cp |
| `write_file` | Check if file exists (overwrite warning) |
| `code_edit` | Verify `old_text` exists and is unique in file |
| `git` | Validate refs/branches with `rev-parse` |
| `http_request` | HEAD request before mutating methods (POST/PUT/DELETE) |
| `web_fetch` | HEAD request to check URL reachability |

### Browser Tool Details (`src/tools/browser.rs`, 25KB)

Uses chromiumoxide (Rust CDP bindings) for headless Chrome automation:

**Actions:**
- `navigate(url)` — navigate to URL, wait for load
- `click(selector|text)` — click element by CSS selector or text content
- `type(selector, text)` — type text into input field
- `screenshot(label)` — capture full-page PNG screenshot
- `scroll(direction, amount)` — scroll page
- `wait(selector|timeout)` — wait for element or duration
- `evaluate_js(code)` — execute JavaScript in page context
- `get_content()` — extract page text content

**Screenshot Storage:**
- Saves to `runtime_dir()/output/screenshots/{timestamp}_{label}.png`
- Returns relative path `output/screenshots/{filename}` for `/files/` endpoint
- The `/files/*` Axum route resolves from `runtime_dir()` to serve images

---

## 7. UiEvent System — The Universal Bridge

**File:** `src/tui/events.rs` (168 lines)

The `UiEvent` enum is the communication protocol between the agent loop and any frontend (TUI terminal or server SSE). The agent loop writes events to `ui_tx`, and the consumer (TUI renderer or server forwarder) reads from `ui_rx`.

```rust
pub enum UiEvent {
    // ── Streaming ───────────────────────────────────
    StreamStart,                              // LLM started generating
    StreamEnd { had_text: bool },             // LLM finished (had_text=false means tool-only turn)
    TextDelta(String),                        // Streaming text chunk

    // ── Tools ───────────────────────────────────────
    ToolStart { name: String, args_summary: String },   // Tool execution beginning
    ToolResult {                                         // Tool execution complete
        name: String,
        output: String,
        duration_ms: u64,
        is_error: bool,
    },
    ToolBlocked { name: String, reason: String },       // Tool blocked by safety

    // ── Interactive (carry oneshot response channels) ─
    BashConfirm {                             // Bash command needs user approval
        command: String,
        response_tx: oneshot::Sender<bool>,   // true=approve, false=deny
    },
    AskUser {                                 // Agent asking clarifying question
        question: String,
        options: Vec<String>,                 // Empty = free text input
        response_tx: oneshot::Sender<String>,
    },
    Checkpoint {                              // Pause point (every N turns)
        turns: usize,
        summary: String,
        response_tx: oneshot::Sender<bool>,   // true=continue, false=stop
    },

    // ── Sub-agents ──────────────────────────────────
    SubAgentStart { tasks: Vec<String> },
    SubAgentUpdate { agent_id: usize, status: String },
    SubAgentDone { results: Vec<String> },

    // ── Reasoning ───────────────────────────────────
    Thought(String),                          // Internal reasoning text
    Reflect {                                 // Self-assessment
        observation: String,
        assessment: String,                   // continue/adjust/escalate
    },

    // ── Metrics ─────────────────────────────────────
    TurnSummary {
        tokens_sent: u32,
        tokens_recv: u32,
        cost: f64,
        duration_ms: u64,
        tool_count: u32,
    },
    BanditAction {                            // Learned behavior action
        decision: String,
        action: String,
        confidence: f64,
    },
    ContextUpdate { used_pct: f64 },          // Context window usage

    // ── Status ──────────────────────────────────────
    Error(String),
    Info(String),
}
```

### How Interactive Events Work

Interactive events (BashConfirm, AskUser, Checkpoint) carry a `oneshot::Sender` channel. The agent loop blocks after sending the event, waiting for a response:

**In TUI mode:**
```
Agent → ui_tx.send(BashConfirm { command, response_tx })
  → Agent blocks on response_tx
TUI renders modal → User presses Y/N
  → TUI sends response via response_tx
  → Agent resumes
```

**In Server mode:**
```
Agent → ui_tx.send(BashConfirm { command, response_tx })
  → Forwarder receives event
  → Forwarder publishes SsePayload::BashConfirm to Redis PUBSUB
  → Forwarder blocks on BLPOP maven:resp:{conv_id}:{confirm_id} (5min timeout)

Browser receives SSE bash_confirm event → shows dialog
User clicks Approve → POST /conversations/{id}/tool-response { confirm_id, response: "yes" }
  → API handler LPUSH "yes" to maven:resp:{conv_id}:{confirm_id}
  → Forwarder's BLPOP returns "yes"
  → Forwarder sends true via response_tx
  → Agent resumes
```

---

## 8. Server Mode — Full Stack Architecture

### Components

```
┌─────────────┐       ┌──────────┐       ┌──────────────────┐
│ React UI    │──HTTP──│ Axum     │──SQL──│ MySQL            │
│ (Vite)      │──SSE───│ Server   │       │ conversations    │
│ port 5173   │       │ port 3001│       │ messages, runs   │
└─────────────┘       └────┬─────┘       └──────────────────┘
                           │
                    ┌──────▼──────┐
                    │ Redis       │
                    │ Queue+PubSub│
                    └──────┬──────┘
                           │
              ┌────────────┼────────────┐
              ▼            ▼            ▼
        ┌──────────┐ ┌──────────┐ ┌──────────┐
        │ Worker 0 │ │ Worker 1 │ │ Worker N │
        │ (agent)  │ │ (agent)  │ │ (agent)  │
        └──────────┘ └──────────┘ └──────────┘
```

### Redis Key Patterns

| Key | Type | TTL | Purpose |
|-----|------|-----|---------|
| `maven:tasks` | LIST | — | Global FIFO task queue (LPUSH/BRPOP) |
| `maven:lock:{conv_id}` | STRING (SET NX) | 600s | Conversation execution lock |
| `maven:pending:{conv_id}` | LIST | — | Per-conversation overflow queue |
| `maven:events:{conv_id}` | PUBSUB channel | — | SSE events from worker → API server |
| `maven:resp:{conv_id}:{confirm_id}` | LIST | — | Interactive response from API → worker (BLPOP) |

### MySQL Schema

```sql
-- Conversations table
CREATE TABLE IF NOT EXISTS conversations (
    id VARCHAR(36) PRIMARY KEY,          -- UUID
    title VARCHAR(255) DEFAULT 'New conversation',
    model VARCHAR(255),                   -- LLM model used
    created_at DATETIME DEFAULT NOW(),
    updated_at DATETIME DEFAULT NOW()
);

-- Messages table (full conversation history)
CREATE TABLE IF NOT EXISTS messages (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    conversation_id VARCHAR(36) NOT NULL,
    role ENUM('system', 'user', 'assistant', 'tool') NOT NULL,
    content MEDIUMTEXT,                   -- Message text
    tool_calls JSON,                      -- For assistant: [{id, name, arguments}]
    tool_call_id VARCHAR(255),            -- For tool: links to the tool_call that produced this
    usage JSON,                           -- Token usage stats
    created_at DATETIME DEFAULT NOW(),
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
);

-- Runs table (agent execution state tracking)
CREATE TABLE IF NOT EXISTS runs (
    id VARCHAR(36) PRIMARY KEY,           -- UUID
    conversation_id VARCHAR(36) NOT NULL,
    status ENUM('queued', 'thinking', 'tool_running', 'awaiting_user', 'completed', 'failed'),
    current_tool VARCHAR(255),            -- Name of currently executing tool
    tool_args TEXT,                        -- Summary of tool arguments
    screenshot_path VARCHAR(512),         -- Latest browser screenshot path
    tokens_sent INT DEFAULT 0,
    tokens_recv INT DEFAULT 0,
    tool_count INT DEFAULT 0,
    error_message TEXT,
    created_at DATETIME DEFAULT NOW(),
    updated_at DATETIME DEFAULT NOW(),
    completed_at DATETIME,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
);
```

### API Endpoints

| Method | Path | Handler | Returns |
|--------|------|---------|---------|
| GET | `/conversations` | `list_conversations` | `Conversation[]` |
| POST | `/conversations` | `create_conversation` | `Conversation` |
| GET | `/conversations/{id}` | `get_conversation` | `{ conversation, messages }` |
| DELETE | `/conversations/{id}` | `delete_conversation` | 204 |
| POST | `/conversations/{id}/messages` | `send_message` | 202 `{ run_id, status }` |
| GET | `/conversations/{id}/stream` | `stream_conversation` | SSE event stream |
| POST | `/conversations/{id}/tool-response` | `tool_response` | 204 |
| GET | `/conversations/{id}/run` | `get_run` | `Run` |
| GET | `/models` | `get_models` | `{ default_model, utility_model }` |
| GET | `/files/*` | `serve_file` | File bytes (screenshots, etc.) |

**Important:** No `/api/` prefix on routes. All endpoints are at root level.

### Worker Architecture (`server/worker.rs`)

Each worker is a dedicated OS thread with its own single-threaded tokio runtime:

```rust
pub fn start(db, config, system_prompt, queue, concurrency) {
    for i in 0..concurrency {
        std::thread::Builder::new()
            .name(format!("worker-{i}"))
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("worker runtime");
                rt.block_on(worker_loop(db, config, system_prompt, queue, i));
            });
    }
}
```

**Worker loop:**
1. `BRPOP maven:tasks` (5s timeout, then re-loop)
2. Try to lock: `SET NX maven:lock:{conv_id}` (600s TTL)
   - If locked by another worker → `LPUSH maven:pending:{conv_id}`
   - If acquired → proceed
3. Load conversation history from MySQL
4. Assemble system prompt (base + context + learned patterns)
5. Spawn forwarder thread (reads UiEvents, publishes to Redis PUBSUB)
6. Call `agent::run(config, messages, ui_tx, content)`
7. Persist new messages to MySQL
8. Update run status: `complete_run(status=completed|failed)`
9. Publish `SsePayload::Done`
10. Drain `maven:pending:{conv_id}` for queued follow-up messages
11. Release lock: `DEL maven:lock:{conv_id}`

**Forwarder thread** (separate OS thread + tokio runtime):
Reads from `ui_rx` channel, maps UiEvents to both:
- **Database updates:** StreamStart→status=thinking, ToolStart→status=tool_running, ToolResult→extract screenshot, BashConfirm→status=awaiting_user, TurnSummary→update tokens
- **SSE publishing:** Convert to SsePayload, PUBLISH to `maven:events:{conv_id}`

For interactive events (BashConfirm, AskUser, Checkpoint):
- Publish the prompt to SSE
- Block on `BLPOP maven:resp:{conv_id}:{confirm_id}` (5min timeout)
- Send response back via oneshot channel to agent

### Run State Machine

```
           ┌──────────────────────────────────────┐
           │                                      │
queued ──► thinking ──► tool_running ──┬──► thinking (next turn)
                                      │
                                      ├──► awaiting_user ──► thinking
                                      │
                                      ├──► completed
                                      │
                                      └──► failed
```

The frontend polls `GET /conversations/{id}/run` on page refresh to recover state. If a run is active (status not completed/failed), the UI restores streaming indicators and reconnects SSE.

---

## 9. SSE Event Protocol

Events published to `maven:events:{conv_id}` and relayed as Server-Sent Events:

| SSE Event | Payload | Purpose |
|-----------|---------|---------|
| `stream_start` | `{}` | LLM started generating |
| `text_delta` | `{ text: string }` | Streaming text chunk |
| `stream_end` | `{ had_text: bool }` | LLM finished |
| `tool_start` | `{ name, args }` | Tool execution starting |
| `tool_result` | `{ name, output, duration_ms, is_error }` | Tool finished |
| `tool_blocked` | `{ name, reason }` | Tool blocked by safety |
| `bash_confirm` | `{ command, confirm_id }` | Needs user approval |
| `ask_user` | `{ question, options, confirm_id }` | Agent asking question |
| `checkpoint` | `{ turns, summary, confirm_id }` | Pause point |
| `sub_agent_start` | `{ tasks: string[] }` | Sub-agents spawning |
| `sub_agent_update` | `{ agent_id, status }` | Sub-agent progress |
| `sub_agent_done` | `{ results: string[] }` | Sub-agents complete |
| `thought` | `{ text }` | Internal reasoning |
| `reflect` | `{ observation, assessment }` | Self-assessment |
| `turn_summary` | `{ tokens_sent, tokens_recv, cost, duration_ms, tool_count }` | Turn metrics |
| `bandit_action` | `{ decision, action, confidence }` | RL decision |
| `context_update` | `{ used_pct }` | Context window usage |
| `error` | `{ message }` | Error occurred |
| `info` | `{ message }` | Informational |
| `done` | `{}` | Run complete |

---

## 10. Reinforcement Learning System (5 Layers)

```
┌─────────────────────────────────────────────────────────────────┐
│ LAYER 5: GRPO + Reflexion (learning/distill.rs)                │
│   GRPO: Every 5 trajectories per type → 3-7 actionable rules  │
│     Sends trajectory summaries to utility LLM for distillation │
│     Stored in memory/learned/insights_{type}.json              │
│   Reflexion: Score < 0.5 → asks LLM "what went wrong?"        │
│     Stores max 5 reflections per type                          │
│     Stored in memory/learned/reflections_{type}.json           │
│     Injected into future similar tasks                         │
├─────────────────────────────────────────────────────────────────┤
│ LAYER 4: Bandits (learning/bandit.rs)                          │
│   4a: Thompson Sampling (Beta distributions)                   │
│     BinaryBandit per decision per request_type                 │
│     Activates after 5 observations, requires 60% confidence    │
│   4b: LinUCB Contextual Bandits (8 features)                  │
│     UCB = θᵀx + α√(xᵀA⁻¹x) with ridge regression            │
│     Activates after 10 observations, overrides Thompson        │
│   3 Decisions: auto-skill? spawn? probe?                       │
│   Stored in memory/learned/bandits.json                        │
├─────────────────────────────────────────────────────────────────┤
│ LAYER 3: Learned Patterns (learning/learned.rs)                │
│   Aggregated every 20 trajectories → patterns.json             │
│   Contents: tool_preferences, skill_rankings, spawn_recs,     │
│     common_mistakes, query_tips                                │
│   Injected into system prompt at startup                       │
├─────────────────────────────────────────────────────────────────┤
│ LAYER 2: Experience Retrieval (learning/experience.rs)         │
│   Finds high-scoring (≥0.7) trajectories of same request_type │
│   Extracts: tool patterns, query patterns, skill effectiveness,│
│     spawn insights, bandit recommendations                     │
│   Injected as context before agent run                         │
├─────────────────────────────────────────────────────────────────┤
│ LAYER 1: Trajectory Logging (learning/trajectory.rs)           │
│   Every run → UUID, tools[], tokens, cost, duration, rewards  │
│   Request classification: 20 categories via LLM + keyword fb  │
│     (code_debug, code_build, investigation, report, kpi,       │
│      forecast, research, etc.)                                 │
│   Composite reward: weighted sum of 6 dimensions               │
│   Saved to memory/trajectories/ as JSON                        │
└─────────────────────────────────────────────────────────────────┘
```

### LinUCB Feature Vector (8 dimensions)

```
Feature 0: word_count (normalized)
Feature 1: code_term_density (code/function/class/import/etc.)
Feature 2: error_term_density (error/bug/fix/crash/etc.)
Feature 3: data_term_density (data/query/table/column/etc.)
Feature 4: research_term_density (research/find/search/analyze/etc.)
Feature 5: file_path_mentions (count of / or . in words)
Feature 6: is_question (ends with ?)
Feature 7: complexity (estimated from length + term diversity)
```

### Request Classification (20 Categories)

```
code_debug, code_build, code_review, code_refactor,
investigation, report, kpi, forecast,
data_quality, schema, pipeline, migration,
research, competitive, planning, communication,
automation, monitoring, incident, general
```

Classified via LLM call to utility model. Falls back to keyword matching for short inputs.

### Learning Data Flow

```
agent::run() completes
    │
    ├─ TrajectoryBuilder.finish() → Trajectory with rewards
    │   └─ Saved to memory/trajectories/{timestamp}_{type}.json
    │
    ├─ bandit.update(request_type, decisions, outcome)
    │   └─ Updates α/β or ridge regression in memory/learned/bandits.json
    │
    └─ spawn background thread:
        ├─ if trajectories_for_type % 5 == 0:
        │   └─ GRPO distill → memory/learned/insights_{type}.json
        │
        ├─ if reward.total < 0.5:
        │   └─ Reflexion → memory/learned/reflections_{type}.json
        │
        └─ if total_trajectories % 20 == 0:
            └─ Aggregate patterns → memory/learned/patterns.json
```

---

## 11. Frontend Architecture

### Tech Stack
- React 18 + TypeScript 5.5 + Vite 5
- Tailwind CSS 3 (utility-first styling)
- react-markdown + remark-gfm (GFM rendering)
- react-syntax-highlighter (code blocks)
- lucide-react (icons)

### Route Structure

```
/ → redirect to /overview
/overview → Overview page (landing + suggestions)
/conversation/:id → Conversation page (main chat interface)
  :id = "new" → creates new conversation on first send
```

### Component Tree

```
<BrowserRouter>
  <Routes>
    <Route path="/overview" element={<Overview />} />
    <Route path="/conversation/:id" element={<ConversationPage />} />
  </Routes>
</BrowserRouter>
```

### Overview Page (`pages/overview/overview.tsx`)

Landing page with:
- 6 suggestion cards (Debug, Research, Data Analysis, Build Feature, Code Review, Web Search)
- `LandingComposer` text input for starting conversations
- Sidebar with recent conversations
- On submit: creates conversation → sends message → navigates to `/conversation/{id}`

### Conversation Page (`pages/conversation/conversation.tsx`, 2071 lines)

The main interface. Contains all chat, streaming, tool visualization, and computer panel logic.

#### Internal Type Definitions

```typescript
// Chat message displayed in the conversation
interface ChatMessage {
  id: string;
  role: "user" | "assistant" | "tool" | "thought" | "info" | "error";
  content: string;
  toolName?: string;        // For tool role: which tool
  toolArgs?: string;        // For tool role: JSON arguments
  toolDuration?: number;    // For tool role: execution time in ms
  isError?: boolean;        // For tool role: did it fail?
  isStreaming?: boolean;    // For assistant: still receiving text
  toolsUsed?: string[];    // For assistant: tools used in this turn
}

// Pending confirmation dialog
interface PendingConfirm {
  type: "bash" | "ask_user" | "checkpoint";
  confirmId: string;
  command?: string;         // For bash
  question?: string;        // For ask_user
  options?: string[];       // For ask_user (empty = free text)
  summary?: string;         // For checkpoint
  turns?: number;           // For checkpoint
}

// Right-side computer panel content
interface ComputerContent {
  type: "terminal" | "file" | "browser";
  title: string;
  data: {
    logs?: ComputerLog[];       // For terminal
    filename?: string;          // For file
    language?: string;          // For file (detected from extension)
    code?: string;              // For file
    url?: string;               // For browser
    content?: string;           // For browser (screenshot path or text)
  };
}

interface ComputerLog {
  time: string;
  text: string;
  type: "info" | "error" | "success" | "command" | "pending";
}
```

#### Tool Metadata Registry

Every tool has display metadata for consistent UI rendering:

```typescript
const TOOL_META: Record<string, {
  label: string;           // Display name
  icon: string;            // Icon type (globe, terminal, file, search, code, brain, git, database)
  color: string;           // Hex color for text/border
  bg: string;              // Hex background color
  description: (args?: string) => string;  // Human-readable description
}> = {
  web_search:       { label: "Web Search",   icon: "globe",    color: "#2563eb", ... },
  browser_open:     { label: "Browser",      icon: "globe",    color: "#2563eb", ... },
  browser_action:   { label: "Browser Action", icon: "globe",  color: "#2563eb", ... },
  bash:             { label: "Terminal",     icon: "terminal",  color: "#16a34a", ... },
  read_file:        { label: "Read File",    icon: "file",     color: "#9333ea", ... },
  write_file:       { label: "Write File",   icon: "file",     color: "#9333ea", ... },
  code_edit:        { label: "Edit Code",    icon: "code",     color: "#9333ea", ... },
  grep_search:      { label: "Search Code",  icon: "search",   color: "#0891b2", ... },
  git:              { label: "Git",          icon: "git",      color: "#ea580c", ... },
  clickhouse_query: { label: "Database",     icon: "database", color: "#d97706", ... },
  think:            { label: "Thinking",     icon: "brain",    color: "#6b7280", ... },
  spawn_agent:      { label: "Sub-Agent",    icon: "brain",    color: "#6b7280", ... },
  // ... 20+ tools total
};
```

#### State Management

```
┌─────────────────────────────────────────────────────────────┐
│ Primary React State                                         │
│                                                             │
│  convId           — current conversation ID (or "new")     │
│  messages[]       — ChatMessage array (rendered in chat)   │
│  input            — textarea content                       │
│  isStreaming       — agent actively processing             │
│  agentPhase       — "Thinking" | null                      │
│  pendingConfirm   — bash/ask_user/checkpoint dialog        │
│  conversations[]  — sidebar list                           │
│  sidebarOpen      — left panel visibility                  │
│  rightPanelOpen   — right panel visibility                 │
│  computerContent  — current panel view (terminal/file/browser)│
├─────────────────────────────────────────────────────────────┤
│ Performance Refs (avoid re-renders on hot path)            │
│                                                             │
│  messagesRef         — mirror of messages[] for RAF reads  │
│  streamingTextRef    — accumulates text_delta chunks       │
│  toolsUsedRef        — tools used in current turn          │
│  computerLogsRef     — terminal log entries                │
│  lastScreenshotRef   — latest browser screenshot path      │
│  hasStreamingMsgRef  — prevents duplicate assistant msgs   │
│  rafRef              — RAF ID for text batching (~60Hz)    │
│  computerRafRef      — RAF ID for terminal log batching    │
│  panelClosedManuallyRef — user closed panel flag           │
│  disconnectRef       — SSE disconnect function             │
│  messagesEndRef      — scroll anchor element               │
└─────────────────────────────────────────────────────────────┘
```

#### SSE Event → UI State Mapping

```
SSE Event        → UI Update
───────────────────────────────────────────────────────────────
stream_start     → setIsStreaming(true)
                   create new assistant ChatMessage (isStreaming=true)
                   sync messagesRef immediately

text_delta       → accumulate text in streamingTextRef
                   clear agentPhase (null) — hide thinking indicator
                   RAF batch: find last streaming assistant, update content
                   sync messagesRef in RAF callback

stream_end       → mark assistant message complete (isStreaming=false)
                   attach toolsUsed[] to assistant message
                   reset hasStreamingMsgRef
                   sync messagesRef

tool_start       → set agentPhase("Thinking")
                   create/reuse tool ChatMessage with toolName
                   log to computerLogsRef
                   for web tools: show browser panel (preserve existing screenshot)
                   for file tools: show file panel
                   sync messagesRef

tool_result      → update tool message with output, duration, isError
                   route to appropriate panel:
                     file tools → FileView (detect language, show code)
                     web tools → BrowserView (extract screenshot path)
                     others → TerminalView (log output)
                   sync messagesRef

bash_confirm     → setPendingConfirm({ type: "bash", command, confirmId })
                   shows approval dialog in chat area

ask_user         → setPendingConfirm({ type: "ask_user", question, options, confirmId })
                   shows question dialog with options or text input

checkpoint       → auto-continue (sends "yes" response immediately)

sub_agent_*      → log to computerLogsRef (terminal only)
thought/reflect  → log to computerLogsRef (terminal only)
turn_summary     → log to computerLogsRef (terminal only)
bandit_action    → log to computerLogsRef (terminal only)

done             → setIsStreaming(false), setAgentPhase(null)
                   refresh conversation list
                   finalize last assistant message content
```

#### Message Rendering Pipeline

```
messages[] array
    │
    ├─ Step 1: Reorder orphaned tool pills
    │   Tool results that appear before their assistant text
    │   get moved to appear after the associated assistant message
    │
    ├─ Step 2: Collapse consecutive same-tool results
    │   e.g. browser_action x10 → only show latest result
    │   Earlier pills get _hidden=true
    │
    ├─ Step 3: Mark agent activity
    │   While isStreaming, the last completed tool pill gets
    │   _agentActive=true (shows spinner on pill)
    │
    └─ Step 4: Render each message
        │
        ├─ role="user"      → right-aligned bubble, User icon
        ├─ role="assistant"  → left-aligned, Sparkles icon, <Markdown> component
        │   (empty content → returns null, ThinkingIndicator handles that state)
        ├─ role="tool"       → ToolActionPill (clickable, colored by tool type)
        │   Click → routes to appropriate panel view
        ├─ role="thought"    → dimmed italic text, Brain icon
        ├─ role="info"       → small inline badge (blue)
        └─ role="error"      → small inline badge (red)
```

#### ThinkingIndicator

Shown when `isStreaming && agentPhase !== null`:

```tsx
const ThinkingIndicator = () => (
  <div className="flex items-center gap-2 mb-4 ml-12">
    <div className="flex gap-0.5">
      <span className="w-1.5 h-1.5 rounded-full animate-bounce" style={{ animationDelay: "0ms" }} />
      <span className="w-1.5 h-1.5 rounded-full animate-bounce" style={{ animationDelay: "150ms" }} />
      <span className="w-1.5 h-1.5 rounded-full animate-bounce" style={{ animationDelay: "300ms" }} />
    </div>
    <span className="text-xs text-zinc-400">Thinking</span>
  </div>
);
```

- Appears immediately on message send (before SSE stream_start)
- Disappears when first text_delta arrives
- Reappears on tool_start
- Disappears again when text_delta resumes

#### Computer Panel (Right Side, 840px)

Three view modes, shown in the right panel:

**TerminalView** — Agent execution logs
- Auto-scrolls to bottom on new entries
- Color-coded by type: green (success), red (error), blue (command), yellow (pending), gray (info)
- "Live execution" badge when streaming
- Does NOT auto-open (logs accumulate in background)

**FileView** — Code file viewer
- Language detection from file extension
- Syntax highlighting via react-syntax-highlighter
- Copy button (clipboard API, shows checkmark for 2s)
- Download button
- Auto-opens panel when file tool result arrives

**BrowserView** — Browser automation output
- URL bar with macOS-style traffic light buttons
- Page title display
- Primary: renders screenshot image via `<img src="/files/{path}" />`
- Fallback: markdown text content (only when no screenshot or image fails to load)
- `lastScreenshotRef` persists screenshot across consecutive browser_action calls
- Auto-opens panel when browser tool result arrives

**Panel auto-open logic:**
- `panelClosedManuallyRef` tracks if user manually closed panel during a run
- File and browser tools auto-open panel unless flag is set
- Terminal/other tools never auto-open (keep logs in background)
- Flag resets on new message send

#### Run State Recovery (Page Refresh)

When the conversation page loads, it checks for in-progress runs:

```typescript
// Inside conversation data loading useEffect
const run = await getActiveRun(convId);
if (run && run.status !== "completed" && run.status !== "failed") {
  // Agent is still working — restore streaming UI state
  setIsStreaming(true);
  hasStreamingMsgRef.current = true;

  // Map run status to thinking phase
  if (run.status === "awaiting_user") {
    setAgentPhase(null); // confirm dialog will arrive via SSE
  } else {
    setAgentPhase("Thinking"); // thinking, tool_running, queued
  }

  // Restore browser screenshot if available
  if (run.screenshot_path) {
    showBrowser("browser", run.current_tool ?? "Browser",
      `Screenshot: ${run.screenshot_path}`);
  }

  // SSE reconnects via the dedicated SSE useEffect
}
```

#### Key Performance Patterns

1. **RAF Batching**: Text deltas arrive at ~100Hz from SSE. Instead of calling `setMessages()` per delta, text accumulates in `streamingTextRef` and flushes via `requestAnimationFrame()` (~60Hz max). This batches ~2 deltas per frame.

2. **Ref-State Sync**: Every `setMessages(prev => { ... })` updater function immediately syncs `messagesRef.current = updated` inside the updater. This ensures RAF callbacks always see the latest data, even before React re-renders.

3. **Tool Pill Deduplication**: Consecutive same-tool results collapse to show only the latest. Earlier pills are hidden via `_hidden` flag. The last completed tool gets `_agentActive` flag while the agent is still streaming.

### API Layer

**`api/client.ts`** — Fetch-based HTTP client:
```typescript
// Base URL: VITE_API_URL env var or empty string (uses Vite proxy in dev)
const BASE = import.meta.env.VITE_API_URL ?? "";

// All requests go through this wrapper
async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${BASE}${path}`, {
    headers: { "Content-Type": "application/json" },
    ...init,
  });
  if (!res.ok) throw new Error(`${res.status}: ${await res.text()}`);
  if (res.status === 204) return undefined as T;
  if (res.status === 202) return res.json(); // run_id from send_message
  return res.json();
}
```

Functions: `listConversations()`, `createConversation()`, `getConversation()`, `deleteConversation()`, `sendMessage()`, `getActiveRun()`, `sendToolResponse()`, `getModels()`

**`api/sse.ts`** — EventSource SSE client:
```typescript
function connectStream(
  conversationId: string,
  onEvent: (event: SseEvent) => void,
  options?: { wait?: boolean }
): () => void {
  // Returns disconnect function
  const url = `${BASE}/conversations/${conversationId}/stream${options?.wait ? '?wait=true' : ''}`;
  const source = new EventSource(url);
  // Handles all 20 event types, parses JSON from event.data
  // Returns () => source.close() for cleanup
}
```

**`api/types.ts`** — TypeScript interfaces:
- `Conversation` — { id, title, model, created_at, updated_at }
- `MessageRow` — { id, conversation_id, role, content, tool_calls, tool_call_id, usage, created_at }
- `SseEvent` — Discriminated union of all 20 SSE event types

### Vite Dev Proxy

```typescript
// vite.config.ts
server: {
  port: 5173,
  proxy: {
    "/conversations": "http://localhost:3001",
    "/models": "http://localhost:3001",
    "/files": "http://localhost:3001",
  },
}
```

### Sidebar Component (`components/sidebar/sidebar.tsx`)

- Dark sidebar (#171717, 260px wide, collapsible)
- Header: close button + new chat button
- "Recent Chats" section with conversation list
- Each conversation shows title + relative time ("2h ago", "yesterday")
- Hover reveals delete button
- Footer: user profile + settings modal
- Settings modal with Profile and Password tabs

### Markdown Component (`components/markdown/markdown.tsx`)

- Renders agent responses with GitHub Flavored Markdown
- Custom renderers for: code blocks (syntax highlighting + copy button), tables (bordered), blockquotes (left border), links (new tab)
- Uses `remark-gfm` for tables, strikethrough, task lists

---

## 12. Safety & Security

### SQL Safety
- Blocks all DDL/DML at the SQL parsing layer: INSERT, UPDATE, DELETE, DROP, ALTER, TRUNCATE, CREATE, GRANT, REVOKE
- Auto-injects LIMIT clause on SELECT queries
- 30s query timeout enforced

### Spending Limits (`safety/limits.rs`)
- `SpendingTracker`: daily USD cap with UTC midnight rollover
- `RateLimiter`: per-tool hourly call counters
- Config loaded from `limits.json` at `runtime_dir()`

### Credential Vault (`auth/vault.rs`)
- AES-256-GCM encrypted storage
- Machine-bound key derivation: SHA-256(hostname + username + salt)
- Stored at `~/.maven-runtime/credentials/{provider}.enc` (nonce || ciphertext || tag)
- Prevents portable credential files — can't copy `.enc` to another machine

### Git Safety
Blocked commands: `push --force`, `reset --hard`, `clean -f`, `branch -D`

### Approval System (`approval.rs`)
- Side-effect tools (email, notification, webhook) can be queued as `Proposal`
- User reviews via `/pending`, `/approve {id}`, `/reject {id}` commands
- Proposals stored as JSON in `~/.maven-runtime/pending/`

### Bash Confirmation
Every bash command requires explicit user approval:
- TUI: modal dialog with Y/N prompt
- Server: SSE `bash_confirm` event → client shows dialog → POST tool-response

---

## 13. Memory & Persistence

### File-Based Memory (All modes)

```
~/.maven-runtime/memory/
├── schemas/             # Table schemas (JSON, 1-hour TTL cache)
│   └── {table}.json     # { connection, table, columns[], row_count, discovered_at }
├── queries/             # Successful queries indexed by intent
│   └── {intent}.json    # { intent, description, query, output_columns, used_count, last_used }
├── trajectories/        # Execution logs for RL (one per run)
│   └── {timestamp}_{type}.json  # Full Trajectory with tools, tokens, rewards
├── learned/
│   ├── patterns.json    # Aggregated patterns (Phase 3, every 20 trajectories)
│   ├── bandits.json     # Thompson Sampling + LinUCB state (Phase 4)
│   ├── insights_*.json  # GRPO-distilled rules per type (Phase A, every 5)
│   └── reflections_*.json # Failure reflections per type (Phase B, score < 0.5)
└── executions/          # Past analysis plans (30-day TTL)
```

### SQLite Semantic Memory (`memory/mod.rs`)

Database at `~/.maven-runtime/memory.db`:

| Table | Purpose |
|-------|---------|
| `facts` | Stored observations with TF-IDF embeddings (384 dimensions) |
| `entities` | Named entities (person, company, project, place) |
| `relationships` | Entity relationships |
| `world_state` | Key-value state tracking |

- Duplicate detection via cosine similarity (threshold 0.92)
- Memory decay for agent-inferred facts; user-stated facts don't decay
- Access tracking: facts boosted on repeated retrieval
- No external embedding API — uses local TF-IDF

### MySQL (Server mode only)
- Tables: `conversations`, `messages`, `runs`
- Connection pool via sqlx
- Migrations run automatically on startup

### Redis (Server mode only)
- Task queue (LIST), conversation locks (SET NX), SSE event bus (PUBSUB), interactive response bus (LIST + BLPOP)

---

## 14. System Prompt Assembly

At startup, the system prompt is composed from multiple sources:

```
┌─────────────────────────────────────────────────┐
│ 1. prompts/system.md (base prompt, 256 lines)   │
│    Capabilities, execution model, tool usage,    │
│    safety rules, output standards                │
├─────────────────────────────────────────────────┤
│ 2. prompts/context/business_context.md           │
│    Date templates: {{current_date}}, {{yesterday}},│
│    {{week_start}}, {{month_start}}, etc.         │
├─────────────────────────────────────────────────┤
│ 3. prompts/context/schema_injection.md           │
│    Cached table schemas from memory/schemas/     │
│    Column names, types, row counts               │
├─────────────────────────────────────────────────┤
│ 4. prompts/context/query_history.md              │
│    Past successful queries indexed by intent     │
├─────────────────────────────────────────────────┤
│ 5. memory/learned/patterns.json (Phase 3)        │
│    Tool preferences, skill rankings, common      │
│    mistakes, query tips                          │
├─────────────────────────────────────────────────┤
│ 6. User profile (if configured)                  │
│    Name, timezone, locale, preferences           │
├─────────────────────────────────────────────────┤
│ 7. Active goals (goals.json)                     │
│    User-set objectives                           │
└─────────────────────────────────────────────────┘
```

### Skills (49 total, 8 categories)

```
prompts/skills/
├── data/         # analyze, report, investigate, kpi, trend, cohort, funnel,
│                 # segment, schema, sql, explain, research, compare
├── ml/           # forecast, anomaly-detect, classify, recommend, embed,
│                 # drift, explain-model, feature-eng, model-eval
├── stats/        # hypothesis, experiment, causal, distribution, regression,
│                 # simulate, survival, bayesian, sensitivity
├── engineering/  # data-quality, lineage, optimize, reconcile, profile,
│                 # monitor, blueprint, contract
├── code/         # implement, debug, refactor, review
├── research/     # deep-research, competitive
├── ops/          # incident, automate, briefing, email-digest, plan-week,
│                 # travel-plan, schedule
└── shared/       # reduce, graph
```

Each skill is a standalone `.md` file loaded via `load_skill` tool (or auto-loaded by bandits). Contains methodology, validation criteria, output format.

### Sub-Agent Specialist Prompts (8 agents)

Located in `agents/` directory:
- `data.md` — Senior data engineer (ClickHouse queries, schema discovery)
- `analysis.md` — PhD statistician (DuckDB analytics, statistical rigor)
- `report.md` — Executive comms lead (formatting, insights-first)
- `action.md` — Operations person (Slack/webhook with approval gates)
- `research.md` — Business intelligence researcher (web search/synthesis)
- `data_engineer.md` — Data pipeline specialist
- `data_scientist.md` — ML/statistical expert
- `ml_engineer.md` — ML systems specialist

---

## 15. Configuration

All configuration via environment variables (`.env` file):

| Variable | Required | Default | Purpose |
|----------|----------|---------|---------|
| `OPENROUTER_API_KEY` | Yes | — | OpenRouter API key |
| `DEFAULT_MODEL` | Yes | — | Primary LLM model ID |
| `UTILITY_MODEL` | No | DEFAULT_MODEL | Cheap model for classification/distillation |
| `MAX_TOKENS` | No | 32768 | Max output tokens per response |
| `CHECKPOINT_INTERVAL` | No | 25 | Pause every N turns (0 = never) |
| `CONTEXT_WINDOW` | No | 200000 | Context window for auto-compaction |
| `SYSTEM_PROMPT` | No | prompts/system.md | System prompt path |
| `REDIS_URL` | For serve | redis://127.0.0.1:6379 | Redis connection |
| `MYSQL_URL` | For serve | mysql://root@127.0.0.1:3306/maven | MySQL connection |
| `WORKER_CONCURRENCY` | No | 4 | Worker threads per process |
| `CLICKHOUSE_HOST` | For DB | — | ClickHouse server |
| `CLICKHOUSE_PORT` | No | 8123 | ClickHouse HTTP port |
| `CLICKHOUSE_DATABASE` | No | default | ClickHouse database |
| `CLICKHOUSE_USER` | No | default | ClickHouse username |
| `CLICKHOUSE_PASSWORD` | No | — | ClickHouse password |
| `TAVILY_API_KEY` | For web | — | Tavily search/extract API |
| `SANDBOX_DOCKER` | No | false | Enable Docker sandbox |
| `MAVEN_RUNTIME_DIR` | No | ~/.maven-runtime | Runtime data directory |

### Cargo Dependencies

```toml
# Async runtime
tokio = { version = "1", features = ["full"] }
tokio-util = "0.7"
futures = "0.3"

# HTTP client (streaming SSE from OpenRouter)
reqwest = { version = "0.12", features = ["stream", "json", "rustls-tls"] }

# HTTP server
axum = "0.8"
tower-http = { version = "0.6", features = ["cors"] }

# Databases
sqlx = { version = "0.8", features = ["runtime-tokio", "mysql"] }
rusqlite = { version = "0.32", features = ["bundled"] }
redis = { version = "0.27", features = ["tokio-comp"] }

# Terminal UI
ratatui = "0.29"
crossterm = "0.28"
rustyline = "14"

# Browser automation
chromiumoxide = { version = "0.7", features = ["tokio-runtime"] }

# Serialization
serde = { version = "1", features = ["derive"] }
serde_json = "1"

# Security
aes-gcm = "0.10"
sha2 = "0.10"
base64 = "0.22"

# Scheduling
cron = "0.15"

# Misc
uuid = { version = "1", features = ["v4"] }
chrono = { version = "0.4", features = ["serde"] }
tracing = "0.1"
tracing-subscriber = "0.3"
regex = "1"
glob = "0.3"
dotenvy = "0.15"
thiserror = "2"
terminal_size = "0.4"
```

---

## 16. End-to-End Request Lifecycle (Server Mode)

Complete trace of a user message from browser keystroke to completion:

```
BROWSER                    AXUM SERVER              REDIS                WORKER
────────                   ───────────              ─────                ──────
1. User types "debug
   my auth code"
   clicks Send
       │
       │ handleSend()
       │ setIsStreaming(true)
       │ setAgentPhase("Thinking")
       │ connectStream(id, handler, {wait:true})
       │
2. POST /conversations/
   {id}/messages
   body: {content:"..."}
       │
       ├──────────────────►3. Insert message row
       │                     (role=user, MySQL)
       │                   4. Create run row
       │                     (status=queued, MySQL)
       │                   5. LPUSH task to
       │                     maven:tasks ──────────►6. Task in queue
       │
       ◄──────────────────  7. Return 202
       │                     {run_id, status:"queued"}
       │
8. EventSource opens
   GET /conversations/     9. SUBSCRIBE ───────────►
   {id}/stream               maven:events:{id}
       │                                             10. Worker BRPOP
       │                                                 maven:tasks
       │                                             11. SET NX maven:lock:{id}
       │                                             12. Load conversation
       │                                                 history from MySQL
       │                                             13. Assemble system prompt
       │                                             14. Spawn forwarder thread
       │                                             15. agent::run() begins
       │                                                  │
       │                   ◄─────────PUBLISH──────── 16. UiEvent::StreamStart
       ◄───SSE: stream_start                             DB: status→thinking
       │ hasStreamingMsgRef=true                          │
       │ create assistant msg                             │
       │                                                  │
       │                   ◄─────────PUBLISH──────── 17. UiEvent::TextDelta("I'll")
       ◄───SSE: text_delta                                │
       │ streamingTextRef += "I'll"                       │
       │ setAgentPhase(null)                              │
       │ RAF: update assistant content                    │
       │                                                  │
       │                   ◄─────────PUBLISH──────── 18. UiEvent::TextDelta(" look...")
       ◄───SSE: text_delta                                │
       │ (batched in next RAF frame)                      │
       │                                                  │
       │                   ◄─────────PUBLISH──────── 19. UiEvent::ToolStart
       ◄───SSE: tool_start                               {name:"read_file"}
       │ setAgentPhase("Thinking")                        DB: status→tool_running
       │ create tool ChatMessage                          │
       │ log to computerLogsRef                      20. Execute read_file
       │                                                 (parallel with stream)
       │                                                  │
       │                   ◄─────────PUBLISH──────── 21. UiEvent::ToolResult
       ◄───SSE: tool_result                              {output:"fn auth()..."}
       │ update tool message                              │
       │ showFile("auth.rs", code)                        │
       │ setRightPanelOpen(true)                          │
       │                                                  │
       │                   ◄─────────PUBLISH──────── 22. UiEvent::StreamStart (turn 2)
       ◄───SSE: stream_start                              │
       │                                                  │
       │                   ◄─────────PUBLISH──────── 23. UiEvent::TextDelta("The bug...")
       ◄───SSE: text_delta                                │
       │                                                  │
       │                   ◄─────────PUBLISH──────── 24. UiEvent::ToolStart
       ◄───SSE: tool_start                               {name:"bash"}
       │ setAgentPhase("Thinking")                        DB: status→tool_running
       │                                                  │
       │                   ◄─────────PUBLISH──────── 25. BashConfirm
       ◄───SSE: bash_confirm                             {command:"cargo test"}
       │ setPendingConfirm(...)                           DB: status→awaiting_user
       │ Show approval dialog                             │
       │                                                  │ BLPOP maven:resp:{id}:1
26. User clicks "Approve"                                 │ (blocking, 5min timeout)
       │                                                  │
27. POST /tool-response    28. LPUSH to ────────────► 29. BLPOP returns "yes"
   {confirm_id:"1",          maven:resp:{id}:1           │
    response:"yes"}                                       │
       │                                             30. Execute bash
       │ setPendingConfirm(null)                         "cargo test"
       │                                                  │
       │                   ◄─────────PUBLISH──────── 31. UiEvent::ToolResult
       ◄───SSE: tool_result                              {output:"test result: ok"}
       │                                                  │
       │                   ◄─────────PUBLISH──────── 32. More streaming text...
       ◄───SSE: text_delta                                │
       │                                                  │
       │                   ◄─────────PUBLISH──────── 33. UiEvent::StreamEnd
       ◄───SSE: stream_end                               │
       │ Mark assistant complete                          │
       │                                             34. Persist messages to MySQL
       │                                             35. complete_run("completed")
       │                                                  │
       │                   ◄─────────PUBLISH──────── 36. SsePayload::Done
       ◄───SSE: done                                      │
       │ setIsStreaming(false)                        37. Drain pending queue
       │ setAgentPhase(null)                         38. DEL maven:lock:{id}
       │ Refresh conversation list
       │
39. Page refresh scenario:
       │ Load conversation messages
       │ getActiveRun() → null (completed)
       │ Show full conversation history
```

---

## 17. Key Architectural Properties

### Horizontal Scalability
- Multiple API servers can share Redis (stateless, all coordination via Redis)
- Multiple workers can share Redis (each dequeues independently)
- Per-conversation locks ensure sequential execution within a conversation
- Overflow queue prevents "agent already running" errors — messages queue instead

### Fault Tolerance
- Lock TTL (600s) prevents permanent deadlocks if worker crashes
- Failed tasks re-enqueued on lock acquisition errors
- Worker BRPOP timeout (5s) allows clean shutdown
- Forwarder thread runs on separate OS thread — never blocked by agent work

### Performance
- Streaming tool dispatch: tools execute while LLM still generates
- RAF batching on frontend: ~60Hz UI updates vs ~100Hz SSE events
- Prompt caching: system message cached across turns
- Schema caching: 1-hour TTL avoids repeated discovery
- Context auto-compaction: prevents context window overflow

### Learning & Improvement
- Every run contributes to the RL system
- Bandits learn which tools/skills/strategies work for which request types
- GRPO distills explicit rules from successful patterns
- Reflexion captures failure recovery strategies
- Experience retrieval injects relevant past context into new runs
