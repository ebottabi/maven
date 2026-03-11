# Maven Runtime — Next Phase Work Plan

**Platform:** Web-only. Server mode (`--serve`) with React frontend. No terminal/TUI. All interaction through browser via HTTP API + SSE.

**How to read this plan:** Each sprint is ~1 week. Each step within a sprint is a single working session (half-day to full day). Every step ends with something you can see or test — no invisible backend-only work without a way to verify it.

---

## Sprint 1: Clean Slate (Week 1)

Strip out TUI, make server mode the default, and tighten the backend foundation.

### Step 1: Remove TUI code, server mode default
**Do:**
- Delete `src/tui/mod.rs` and `src/tui/layout.rs`
- Move `src/tui/events.rs` → `src/events.rs` (rename module everywhere it's imported)
- Remove `ratatui`, `crossterm`, `rustyline` from `Cargo.toml`
- In `main.rs`: make server mode the default (no `--serve` flag needed). Keep `--daemon` flag. Remove REPL loop, `handle_command()`, rustyline setup, multiline input parsing
- Update `src/lib.rs` module exports

**Test:** `cargo build` succeeds. `cargo run` starts the HTTP server on port 3001. Frontend at localhost:5173 still works — send a message, get a response.

**Files:** `src/main.rs`, `src/tui/` (delete mod.rs, layout.rs, move events.rs), `src/lib.rs`, `Cargo.toml`

---

### Step 2: Migrate useful CLI commands to API endpoints
**Do:**
- Add `POST /conversations/{id}/compact` — triggers context compaction for the conversation
- Add `GET /usage` — returns aggregate token/cost stats across all runs
- Add `POST /conversations/{id}/export` — returns conversation as JSON download
- Wire routes in `src/server/mod.rs`

**Test:** `curl -X POST localhost:3001/conversations/{id}/compact` returns 200. `curl localhost:3001/usage` returns JSON with token counts. Export endpoint returns downloadable JSON.

**Files:** `src/server/routes.rs`, `src/server/mod.rs`, `src/server/db.rs`

---

### Step 3: Tool concurrency classification
**Do:**
- Add `ToolCategory` enum in `src/tools/mod.rs`: `ReadOnly`, `StateMutating`, `Interactive`
- Tag every tool with its category
- Update dispatch in `agent/mod.rs`: partition tool calls by category, run ReadOnly in parallel, StateMutating sequentially, Interactive blocking

**Test:** Send a message that triggers multiple read_file calls — observe in logs they execute concurrently. Send a message triggering write_file + code_edit — observe they execute sequentially.

**Files:** `src/tools/mod.rs`, `src/agent/mod.rs`

---

### Step 4: KV-cache prefix stability
**Do:**
- Audit `load_system_prompt()` — identify where dynamic content is injected
- Restructure: static system.md content first (cache-stable prefix), all dynamic content (dates, schemas, patterns, goals) appended at the end
- Pin date/time to session-start values, not per-turn
- Add comment block documenting the cache-stability contract

**Test:** Add temporary logging in `llm/mod.rs` to print first 200 chars of system prompt across 3 turns — confirm they're identical. Check `cache_read_tokens` in TurnSummary increases on turn 2+.

**Files:** `src/main.rs`, `src/llm/mod.rs`

---

**Sprint 1 checkpoint:** The codebase is leaner (no TUI deps), server starts by default, tools dispatch correctly by category, and cache hits are maximized. Frontend works exactly as before — no user-facing changes yet.

---

## Sprint 2: Thinking Visibility (Week 2)

Make the agent's reasoning visible to the user, step by step.

### Step 5: Backend thinking events
**Do:**
- Add to `src/events.rs`:
  ```rust
  UiEvent::ThinkingDelta(String),
  UiEvent::ThinkingEnd { duration_ms: u64, summary: Option<String> },
  ```
- In `agent/mod.rs`: when `think` tool is called, emit `ThinkingDelta` chunks instead of single `Thought` event. Track duration with `Instant::now()`, emit `ThinkingEnd` on completion.
- Add `SsePayload::ThinkingDelta` and `SsePayload::ThinkingEnd` in `src/server/sse.rs`
- Map in forwarder (`worker.rs`)

**Test:** Send a message that triggers the think tool. Open browser devtools Network → EventSource — see `thinking_delta` and `thinking_end` events arriving with correct data.

**Files:** `src/events.rs`, `src/agent/mod.rs`, `src/server/sse.rs`, `src/server/worker.rs`

---

### Step 6: Frontend ThinkingBlock component
**Do:**
- Add SSE handlers for `thinking_delta` and `thinking_end` in conversation.tsx
- Accumulate thinking text in a `thinkingTextRef` (same RAF pattern as streaming text)
- New `ThinkingBlock` component:
  - While streaming: brain icon + "Thinking..." + elapsed timer + first line of text
  - After complete: collapsed to one-line summary, click to expand full text
  - Visual: light gray bg, left border accent, smaller font than chat text
- Render above the assistant message it precedes
- Multiple thinking blocks per turn supported (interleaved between tool calls)

**Test:** Send a complex message. See "Thinking... 2s" appear with live timer. After agent responds, click the thinking block — it expands to show full reasoning. Collapse it again.

**Files:** `ui/src/pages/conversation/conversation.tsx`

---

### Step 7: Upgrade thinking indicator with context
**Do:**
- Replace the current 3-dot ThinkingIndicator with a context-aware version:
  - Show elapsed timer: "Thinking... 3s"
  - When tool_start arrives, show tool context: "Reading auth.rs..." / "Running tests..."
  - Smooth fade transition between states (no flash)
- Keep it compact — single line, no avatar

**Test:** Send a message. See "Thinking... 1s" → "Reading auth.rs... 3s" → text appears (indicator gone) → "Thinking... 1s" (between tool calls) → more text.

**Files:** `ui/src/pages/conversation/conversation.tsx`

---

**Sprint 2 checkpoint:** Users can see when and what the agent is thinking. Reasoning is no longer a black box. Every thinking block is collapsible and timestamped.

---

## Sprint 3: Task Planning (Week 3)

Give the agent a visible execution plan that updates in real time.

### Step 8: Backend plan events + system prompt update
**Do:**
- Add to `src/events.rs`:
  ```rust
  UiEvent::PlanStart { steps: Vec<PlanStep> },
  UiEvent::PlanStepUpdate { step_id: String, status: PlanStepStatus, detail: Option<String> },
  UiEvent::PlanComplete,
  ```
- Add corresponding `SsePayload` variants and SSE mapping
- In `agent/mod.rs`: after first LLM response, detect `<plan>` XML block. Parse numbered steps, emit `PlanStart`. As tools execute, match against plan steps and emit `PlanStepUpdate`.
- Update `prompts/system.md`: instruct agent to output a `<plan>` block for multi-step tasks (>2 tools expected)

**Test:** Send "debug the auth module and fix the failing tests". In devtools EventSource, see `plan_start` with 3-4 steps, then `plan_step_update` events as each step progresses.

**Files:** `src/events.rs`, `src/agent/mod.rs`, `src/server/sse.rs`, `src/server/worker.rs`, `prompts/system.md`

---

### Step 9: Frontend PlanChecklist component
**Do:**
- New `PlanChecklist` component rendered in the chat area:
  - Each step: status icon + title text
    - `pending`: gray circle
    - `in_progress`: blue spinning loader
    - `completed`: green checkmark
    - `failed`: red X
    - `skipped`: gray dash
  - Active step has accent color highlight
  - Updates in-place (same component re-renders, not new messages)
- SSE handlers: `plan_start` → create plan state, render checklist. `plan_step_update` → update step. `plan_complete` → auto-collapse.
- Store in `planRef` + `planState` for efficient updates
- After completion: checklist collapses to a summary line "Completed 4/4 steps", expandable

**Test:** Send a multi-step request. Watch the checklist appear, steps light up one by one, checkmarks appear as each completes. After done, it collapses. Click to expand and review.

**Files:** `ui/src/pages/conversation/conversation.tsx`

---

### Step 10: Context offloading in system prompt
**Do:**
- Add to `prompts/system.md`:
  ```
  For long-running tasks (>10 tool calls), externalize intermediate state:
  - Write findings to output/scratch_{topic}.md as you work
  - Reference files by path instead of keeping large outputs in context
  - If context was compacted, read back your scratch file to recover state
  ```
- In `agent/mod.rs`: after auto-compaction, if `output/scratch_*.md` files exist for the conversation, inject a system message: "Context was compacted. Your scratch files are available at: {paths}"

**Test:** Trigger a long conversation (>20 turns). Observe agent writing to scratch files. After compaction, agent reads them back and continues coherently.

**Files:** `prompts/system.md`, `src/agent/mod.rs`

---

**Sprint 3 checkpoint:** Users see a live checklist for complex tasks. The agent plans before it acts. Long tasks survive context compaction via file-based memory.

---

## Sprint 4: Artifacts (Week 4)

Transform the right panel from a debug tool into a content workspace.

### Step 11: Backend artifact detection + events
**Do:**
- Add `UiEvent::Artifact { id, artifact_type, title, content, language, version }` to events
- Add `ArtifactType` enum: `Code`, `Document`, `Html`, `Svg`, `Diagram`
- In `agent/mod.rs` or `worker.rs`: after `write_file` / `file_gen` tool results, check if output qualifies:
  - File extension mapping: `.html` → Html, `.md` → Document, `.svg` → Svg, `.py/.rs/.ts/.js` → Code
  - Content length > 15 lines
  - Self-contained (not a patch/diff)
- Track versions per file path (same path = version increment)
- Add `SsePayload::Artifact` and SSE mapping

**Test:** Send "create a simple HTML page with a form". In devtools, see `artifact` SSE event with type=html, content containing the HTML, version=1. Ask "add a submit button" — see version=2.

**Files:** `src/events.rs`, `src/agent/mod.rs`, `src/server/sse.rs`, `src/server/worker.rs`

---

### Step 12: Frontend artifact card in chat
**Do:**
- When `artifact` SSE event arrives, render a clickable card in the chat (not inline content):
  - Icon based on type (code/document/globe/image)
  - Title + type badge + version number
  - Click opens the artifact in the right panel
- Store artifacts in `artifactsRef` map (keyed by id)
- Don't render the raw file content in the assistant's chat text — replace with the card

**Test:** Agent writes a Python file. Chat shows a compact card "main.py — Code v1" instead of dumping 50 lines of code. Card is clickable.

**Files:** `ui/src/pages/conversation/conversation.tsx`

---

### Step 13: Artifact panel renderers
**Do:**
- Add `type: "artifact"` to `ComputerContent`
- Renderers for each artifact type:
  - **Code**: syntax-highlighted with language label, line numbers, copy button, download button
  - **Document**: rendered markdown with proper typography (reuse `<Markdown>` component)
  - **HTML**: sandboxed `<iframe srcDoc={content}>` with "View Source" toggle
  - **SVG**: rendered `<img>` with "View Source" toggle
  - **Diagram**: detect Mermaid syntax → render with mermaid.js; fallback to code view
- Version selector: if artifact has multiple versions, show dropdown "v1 / v2 / v3" — click to switch

**Test:** Create an HTML file — see live preview in right panel. Toggle "View Source" — see raw HTML. Ask agent to modify it — version selector shows v1/v2, switch between them. Create a Python file — see syntax-highlighted code. Create a markdown doc — see rendered prose.

**Files:** `ui/src/pages/conversation/conversation.tsx` (or extract to `ui/src/components/artifact/`)

---

**Sprint 4 checkpoint:** Code and documents render beautifully in the right panel. HTML gets a live preview. Users can switch between artifact versions. Chat stays clean — no walls of code.

---

## Sprint 5: File Library + Memory (Week 5)

Give users control over what the agent remembers and produces.

### Step 14: File tracking database + API
**Do:**
- Add `files` table to MySQL:
  ```sql
  CREATE TABLE files (
      id VARCHAR(36) PRIMARY KEY,
      conversation_id VARCHAR(36) NOT NULL,
      filename VARCHAR(255), path VARCHAR(512),
      file_type ENUM('code','document','data','image','report','other'),
      size_bytes BIGINT, created_at DATETIME DEFAULT NOW(),
      FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
  );
  ```
- In worker: after `write_file`, `file_gen`, sandbox output — insert row into `files`
- New endpoints:
  - `GET /conversations/{id}/files` → list files for conversation
  - `GET /library` → list all files across conversations (paginated)

**Test:** Send a message that creates a file. `curl localhost:3001/conversations/{id}/files` returns the file entry with correct metadata.

**Files:** `src/server/db.rs`, `src/server/routes.rs`, `src/server/mod.rs`, `src/server/worker.rs`

---

### Step 15: File library in sidebar
**Do:**
- Add "Files" section to sidebar below "Recent Chats"
- Fetch from `GET /conversations/{id}/files` when viewing a conversation
- Each file: type icon + filename + size + relative time
- Click → opens in right panel (uses existing artifact/file panel)
- Download button per file (links to `/files/{path}`)
- On conversation list: show file count badge if conversation has files

**Test:** Open a conversation that generated files. Sidebar shows "Files (3)" section. Click a file — it opens in the right panel. Click download — browser downloads it.

**Files:** `ui/src/components/sidebar/sidebar.tsx`, `ui/src/api/client.ts`, `ui/src/api/types.ts`, `ui/src/pages/conversation/conversation.tsx`

---

### Step 16: Memory API endpoints
**Do:**
- New endpoints:
  - `GET /memory?limit=50&offset=0` → list stored facts (paginated)
  - `POST /memory` → manually add a fact `{ content, scope }`
  - `PUT /memory/{id}` → edit a fact `{ content }`
  - `DELETE /memory/{id}` → delete a fact
- Add `source` column to facts table: `user` | `agent`
- Add `scope` column: `global` | `conversation`
- User-sourced facts: no decay. Agent-sourced facts: existing decay logic.

**Test:** `curl localhost:3001/memory` returns facts list. `curl -X POST localhost:3001/memory -d '{"content":"I prefer Python","scope":"global"}'` creates a persistent fact. `curl -X DELETE localhost:3001/memory/{id}` removes it.

**Files:** `src/memory/mod.rs`, `src/server/routes.rs`, `src/server/mod.rs`

---

### Step 17: Memory management UI
**Do:**
- New "Memory" section accessible from sidebar settings gear icon (modal or slide-out panel)
- List all facts with:
  - Content text (click to edit inline)
  - Source badge: "You" (blue) or "Agent" (gray)
  - Scope badge: "Global" or conversation name
  - Timestamp
  - Delete button (trash icon, confirm on click)
- Search bar at top (filters client-side)
- "Add memory" button → text input + scope selector → POST to API
- In conversation: when agent calls the memory tool to store something, show a subtle toast: "Remembered: {content}"

**Test:** Open memory panel from settings. See existing facts. Add a new one — it appears in the list. Edit one — change persists. Delete one — it's gone. Send a message where agent stores a memory — see the toast notification.

**Files:** `ui/src/components/sidebar/sidebar.tsx` (or new modal component), `ui/src/api/client.ts`, `ui/src/pages/conversation/conversation.tsx` (toast)

---

**Sprint 5 checkpoint:** Users can browse all files the agent created, manage what the agent remembers, and manually add/remove memories. Full control over persistence.

---

## Sprint 6: Sandbox + Confirmation Polish (Week 6)

Safe code execution and polished interaction dialogs.

### Step 18: Docker sandbox — trait + basic implementation [done]
**Do:**
- Define `Sandbox` trait in `src/tools/sandbox.rs`:
  ```rust
  #[async_trait]
  trait Sandbox: Send + Sync {
      async fn exec(&self, lang: &str, code: &str, timeout: Duration) -> SandboxResult;
      async fn read_file(&self, path: &str) -> Result<Vec<u8>>;
      async fn list_files(&self, dir: &str) -> Result<Vec<String>>;
  }
  ```
- Implement `DockerSandbox`: spin up container from `maven-sandbox` image, mount volume at `runtime_dir()/output/sandbox/{conv_id}/`, capture stdout+stderr, enforce timeout
- Config: `SANDBOX_ENABLED`, `SANDBOX_IMAGE`, `SANDBOX_TIMEOUT`
- Build `Dockerfile.sandbox`: Ubuntu 24.04, Python 3.12, Node 20, pandas/numpy/matplotlib

**Test:** With Docker running, `SANDBOX_ENABLED=true cargo run`. Send "write a Python script that generates a bar chart of [1,2,3,4,5] and save it as chart.png". Agent uses sandbox → chart.png appears in `output/sandbox/{conv_id}/`. Accessible via `/files/sandbox/{conv_id}/chart.png`.

**Files:** `src/tools/sandbox.rs`, `src/config.rs`, `Dockerfile.sandbox`

---

### Step 19: Sandbox output display in frontend [done]
**Do:**
- When sandbox execution produces files (images, CSVs), emit them as artifact events or tool results with file paths
- Images (`.png`, `.jpg`, `.svg`): render in the right panel as an image viewer
- Data files (`.csv`, `.json`): render as a table preview (first 20 rows)
- Code output (stdout/stderr): render in terminal view

**Test:** Ask agent to "analyze this data and make a chart". Right panel shows the generated chart image. Ask for a CSV export — right panel shows a table preview. Download button works.

**Files:** `src/server/worker.rs`, `ui/src/pages/conversation/conversation.tsx`

---

### Step 20: Confirmation dialog polish [done]
**Do:**
- `BashConfirmDialog`: syntax-highlight the command (use `<code>` with mono font + color), show working directory, add warning badge if command contains `rm`, `force`, `sudo`, `drop`
- `AskUserDialog`: render options as styled pill buttons (click to select), support markdown in question text, free-text fallback with input field
- `CheckpointDialog`: show turn count, tokens used, estimated cost so far — "Continue?" / "Stop" buttons
- All dialogs: keyboard shortcuts — `y`/`n` for bash, number keys for option selection, `Enter` for continue

**Test:** Trigger bash confirm — see highlighted command with directory context. Trigger ask_user with options — see styled buttons. Hit keyboard shortcut — response sends without clicking.

**Files:** `ui/src/pages/conversation/conversation.tsx`

---

**Sprint 6 checkpoint:** Code runs in isolated Docker containers. Sandbox outputs (charts, data) display beautifully. Confirmation dialogs are polished with syntax highlighting and keyboard shortcuts.

---

## Sprint 7: Browser + Session Replay (Week 7)

Live browser feedback and ability to review past agent work.

### Step 21: Live browser screenshot streaming [done]
**Do:**
- In `browser.rs`: during `browser_action` sequences, capture a screenshot every 2 seconds (or after each action) and emit as `UiEvent::ToolResult` with the screenshot path
- Emit a new `UiEvent::BrowserScreenshot { path }` for intermediate screenshots (not tied to a tool result)
- Add `SsePayload::BrowserScreenshot` and SSE mapping
- Frontend: update `BrowserView` to handle rapid screenshot updates (replace image src, no flicker — use `onLoad` before swapping)

**Test:** Ask agent to "go to github.com and search for rust projects". Watch the right panel browser view update every few seconds with new screenshots showing the agent navigating. No flicker between frames.

**Files:** `src/tools/browser.rs`, `src/events.rs`, `src/server/sse.rs`, `ui/src/pages/conversation/conversation.tsx`

---

### Step 22: Browser handoff for login/CAPTCHA [done]
**Do:**
- Add `UiEvent::BrowserHandoff { screenshot_path, fields: Vec<FormField> }` where `FormField { name, field_type, label }`
- When browser encounters a login form or CAPTCHA (detect by page content heuristic: presence of password fields, CAPTCHA iframes), emit handoff event
- Frontend: show a special dialog in the browser panel with the screenshot + input fields for each form field. User fills in values → POST to tool-response → agent types them into the page.
- Agent resumes after handoff completes

**Test:** Ask agent to "log into my GitHub account". Agent navigates to login page, detects form, shows handoff dialog with username + password fields. User fills them in. Agent types credentials and continues.

**Files:** `src/tools/browser.rs`, `src/events.rs`, `src/server/sse.rs`, `ui/src/pages/conversation/conversation.tsx`

---

### Step 23: Session replay timeline [done]
**Do:**
- New "Replay" button in conversation header (only shown for completed conversations where `isStreaming=false` and messages exist)
- `ReplayTimeline` component:
  - Compact horizontal bar at the top of the chat area
  - Dots/segments for each event: user message (blue), tool call (purple), assistant text (green), thinking (gray)
  - Hover on segment → tooltip with timestamp + tool name
  - Click segment → scroll to that message in chat + restore right panel state (re-derive file/browser/terminal from tool result data)
  - Play button: auto-advance through segments at 2x speed (configurable: 1x/2x/5x)
- Timeline data reconstructed from message timestamps and tool metadata (already in DB)

**Test:** Open a past conversation. Click "Replay". See timeline bar appear. Click a tool segment — chat scrolls to that tool, right panel shows its output. Hit Play — watch the conversation replay step by step.

**Files:** `ui/src/pages/conversation/conversation.tsx` (or new `ui/src/components/replay/`)

---

**Sprint 7 checkpoint:** Users watch the browser in near-real-time. Login pages get a smooth handoff flow. Past conversations can be replayed step-by-step.

---

## Sprint 8: Deep Research + Multi-Agent (Week 8)

Advanced agent capabilities that build on everything before.

### Step 24: Enhanced deep research skill
**Do:**
- Update `prompts/skills/research/deep-research.md`:
  - Phase 1: Generate 3-5 initial search queries from different angles
  - Phase 2: Fetch top results, extract key content, write to scratch file
  - Phase 3: Analyze gaps — what questions aren't answered?
  - Phase 4: Generate follow-up queries targeting gaps
  - Phase 5: Repeat phases 2-4 until saturation or budget hit
  - Phase 6: Synthesize into structured report with citations
- Add research budget config: max_queries (default 20), max_cost ($2)
- Agent emits plan events (Sprint 3) showing research phases as checklist steps
- Final report written as artifact (Sprint 4) — rendered as document in right panel

**Test:** Send "research the current state of WebAssembly adoption in 2026". See plan checklist with phases. Watch queries execute. See scratch files accumulating. Final report appears as a document artifact in the right panel with citations.

**Files:** `prompts/skills/research/deep-research.md`, `prompts/system.md` (research budget instructions)

---

### Step 25: Specialized sub-agent prompt selection
**Do:**
- In `agent/mod.rs` or `tools/mod.rs` (spawn_agent handler): when spawning a sub-agent, match task description to specialist prompt:
  - Keywords "query"/"data"/"SQL" → load `agents/data.md`
  - Keywords "analyze"/"statistics"/"distribution" → load `agents/analysis.md`
  - Keywords "research"/"search"/"find" → load `agents/research.md`
  - Keywords "report"/"summarize"/"present" → load `agents/report.md`
  - Default → generic prompt (current behavior)
- Sub-agent receives the specialist prompt as its system message instead of the generic one
- Log which specialist was selected in the sub-agent events

**Test:** Send a complex task that triggers sub-agents. Check logs — sub-agents receive specialized prompts matching their task type. Output quality improves (data agent writes better SQL, research agent does better web searches).

**Files:** `src/agent/mod.rs`, `src/tools/mod.rs`

---

### Step 26: Sub-agent progress in plan checklist
**Do:**
- When main agent spawns sub-agents as part of a plan, map each sub-agent to a plan step
- Sub-agent start/update/done events update the corresponding plan step status
- In the `PlanChecklist` component: steps that are sub-agent tasks show a nested indicator (e.g., "Data Agent: querying..." under the step title)

**Test:** Send a task that needs multiple sub-agents (e.g., "compare revenue from ClickHouse with industry benchmarks from web research"). Plan shows steps, sub-agent steps show which specialist is working and their progress.

**Files:** `src/agent/mod.rs`, `src/server/worker.rs`, `ui/src/pages/conversation/conversation.tsx`

---

**Sprint 8 checkpoint:** Deep research produces comprehensive cited reports. Sub-agents use specialist prompts. The plan checklist shows sub-agent progress. The full agent system works end-to-end with visible planning, thinking, tool use, and artifact generation.

---

## Progress Tracker

Use this checklist to track completion. Each step is independently verifiable.

| Sprint | Step | Description | Status |
|--------|------|-------------|--------|
| 1 | 1 | Remove TUI, server default | [x] |
| 1 | 2 | CLI commands → API endpoints | [skip] |
| 1 | 3 | Tool concurrency classification | [x] |
| 1 | 4 | KV-cache prefix stability | [x] |
| 2 | 5 | Backend thinking events | [x] |
| 2 | 6 | Frontend ThinkingBlock component | [x] |
| 2 | 7 | Context-aware thinking indicator | [x] |
| 3 | 8 | Backend plan events + system prompt | [x] |
| 3 | 9 | Frontend PlanChecklist component | [x] |
| 3 | 10 | Context offloading in system prompt | [x] |
| 4 | 11 | Backend artifact detection + events | [x] |
| 4 | 12 | Frontend artifact card in chat | [x] |
| 4 | 13 | Artifact panel renderers (code/html/md/svg) | [x] |
| 5 | 14 | File tracking database + API | [x] |
| 5 | 15 | File library in sidebar | [x] |
| 5 | 16 | Memory API endpoints | [x] |
| 5 | 17 | Memory management UI | [x] |
| 6 | 18 | Docker sandbox implementation | [ ] |
| 6 | 19 | Sandbox output display | [ ] |
| 6 | 20 | Confirmation dialog polish | [ ] |
| 7 | 21 | Live browser screenshot streaming | [ ] |
| 7 | 22 | Browser handoff for login/CAPTCHA | [ ] |
| 7 | 23 | Session replay timeline | [ ] |
| 8 | 24 | Enhanced deep research skill | [ ] |
| 8 | 25 | Specialized sub-agent prompts | [ ] |
| 8 | 26 | Sub-agent progress in plan checklist | [ ] |

---

## Sprint Dependencies

```
Sprint 1 (foundation) ─────────────────────────────────────────────
  │
  ├── Sprint 2 (thinking) ── Sprint 3 (planning) ── Sprint 8 (agents)
  │
  ├── Sprint 4 (artifacts) ── Sprint 5 (files + memory)
  │
  ├── Sprint 6 (sandbox + polish) — can start after Sprint 1
  │
  └── Sprint 7 (browser + replay) — can start after Sprint 1
```

**Parallel tracks:**
- Sprints 2→3→8 are sequential (planning builds on thinking, agents build on planning)
- Sprints 4→5 are sequential (file library needs artifacts)
- Sprints 6 and 7 are independent — can run in parallel with anything after Sprint 1

---

## Success Criteria

After all 8 sprints, a user sending a complex request should see:

1. **Thinking block** appears with timer — "Thinking... 3s" — collapses when done
2. **Plan checklist** appears — 4 steps, first one lights up
3. **Tool pills** appear as agent works — "Reading auth.rs", "Running tests"
4. **Right panel** shows file content, browser screenshots, or artifacts as appropriate
5. **Artifact card** in chat for generated code/docs — clean, not a code dump
6. **Plan steps** complete with green checkmarks, one by one
7. **Sub-agents** show progress nested under their plan step
8. **Final response** with text + artifact references
9. **After completion**: plan collapses, thinking blocks collapse, artifact stays in right panel
10. **Page refresh**: everything recovers — streaming state, plan progress, artifacts

---

## What's Out of Scope

- **Terminal/TUI interface** — removed in Step 1
- **User-editable artifacts** (ChatGPT Canvas) — users ask agent to edit
- **Full noVNC live browser** — screenshot-based is sufficient
- **Agent marketplace / multi-tenant** — single-tenant runtime
- **Mobile app** — responsive web is enough
- **Firecracker microVM** — Docker first, optimize later
