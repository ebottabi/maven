# Agentic — General-Purpose Autonomous Runtime

An autonomous agent runtime built in Rust. Combines LLM-powered reasoning with tool use, sub-agent delegation, and a 4-layer reinforcement learning system. Domain-agnostic execution — data analysis, code engineering, research, operations.

## Restrictions

- **Never run build commands** — Do not run `cargo build`, `cargo check`, `npm run build`, `vite build`, `tsc`, or any other build/compile commands unless the user explicitly asks for it.
- **No `/api/` prefix in routes** — HTTP endpoints must never use an `/api/` prefix. Use root-level paths directly (e.g., `/conversations`, `/models`, not `/api/conversations`).

## Architecture Overview

The runtime is a single Rust binary (`src/main.rs`) that runs an interactive REPL. It streams LLM responses via OpenRouter, dispatches tool calls, manages sub-agents, tracks trajectories, and learns from past executions.

### Source Layout (`src/`)

| File | Purpose |
|------|---------|
| `main.rs` | Entry point, REPL loop, system prompt assembly, skill/context loading, multiline input, session management |
| `agent.rs` | Core agent loop — streaming, tool dispatch, sub-agent orchestration, trajectory tracking, bandit decisions, checkpoints, auto-compaction |
| `config.rs` | Config from env: `OPENROUTER_API_KEY`, `DEFAULT_MODEL`, `UTILITY_MODEL`, `MAX_TOKENS`, `CHECKPOINT_INTERVAL`, `CONTEXT_WINDOW`, `SYSTEM_PROMPT` |
| `llm.rs` | OpenRouter streaming client, SSE parsing, payload construction, context trimming, prompt caching (`cache_control`), cost estimation |
| `types.rs` | Message types (`System`, `User`, `Assistant`, `Tool`), `ToolCall`, `ToolDef`, `TokenUsage` |
| `error.rs` | Error enum: `Provider`, `Tool`, `Safety`, `Config`, `Aborted`, `Cancelled`, `Io`, `Json` |
| `render.rs` | Terminal UI — banner, spinners, streaming markdown-to-ANSI, tool result boxes, bash confirmation, sub-agent progress tree, SQL highlighting, table rendering |
| `safety.rs` | SQL safety — blocks DDL/DML (`INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, `TRUNCATE`, `CREATE`, `GRANT`, `REVOKE`), auto-injects `LIMIT` |
| `tools/mod.rs` | Tool registry — maps tool names to implementations, tool definitions for LLM, skill resolution |
| `tools/bash.rs` | Shell command execution via `Command::new("bash")` |
| `tools/files.rs` | `read_file`, `write_file`, `list_files` |
| `tools/code_edit.rs` | Targeted find-and-replace editing (unique match or `replace_all`) |
| `tools/clickhouse.rs` | Native ClickHouse HTTP queries with safety checks, schema discovery with disk caching, test queries for probing |
| `tools/web.rs` | Web search (Tavily API) and web fetch (Tavily extract + direct HTTP fallback), HTML stripping |
| `tools/grep.rs` | Recursive regex search with binary file detection, glob filtering, skips `.git`/`node_modules`/`target` |
| `tools/glob_tool.rs` | File pattern matching via `glob` crate |
| `tools/git.rs` | Safe git commands — blocks destructive ops (`push --force`, `reset --hard`, `clean -f`, `branch -D`) |
| `tools/http.rs` | General HTTP requests (GET/POST/PUT/DELETE/PATCH/HEAD) with 30s timeout, 10KB body truncation |
| `tools/skill.rs` | Skill loading — resolves names across flat + 8 subdirectories, path sanitization |
| `tools/probe.rs` | Pre-execution validation for 7 tools: test queries (LIMIT 10), file existence, code_edit match checks, git ref verification, HTTP HEAD probes |
| `tools/reasoning.rs` | `think` (scratchpad) and `reflect` (self-assessment) — no side effects |
| `trajectory.rs` | Trajectory logging, composite reward scoring (completion/retry/errors/efficiency/self-score), LLM-based request classification (20 categories), keyword fallback |
| `distill.rs` | Phase A: Training-Free GRPO — distills trajectory groups into verbal strategies. Phase B: Reflexion — verbal RL from failures (score < 0.5), stores what went wrong + fix |
| `bandit.rs` | Phase 4: Thompson Sampling for binary decisions. Phase C: LinUCB contextual bandits (8 features) — spawn/skill/probe decisions per request_type |
| `experience.rs` | Phase 2: Experience retrieval — finds similar past trajectories, extracts tool patterns, query patterns, skill effectiveness, spawn insights, bandit recommendations |
| `learned.rs` | Phase 3: Aggregated learned patterns — tool preferences, skill rankings, spawn recommendations, common mistakes, query tips. Injected into system prompt |

### Execution Flow

```
User Input
  → main.rs: REPL, skill detection, experience context injection
    → agent.rs: streaming loop
      → llm.rs: OpenRouter API (SSE streaming with prompt caching)
      → tools/: execute tool calls (with safety checks + optional probing)
      → agent.rs: sub-agent orchestration (concurrent, buffered output)
    → trajectory.rs: log trajectory with rewards
    → bandit.rs: update Thompson Sampling + LinUCB
    → distill.rs: maybe distill insights (every 5 trajectories) or reflect on failure
    → learned.rs: maybe reaggregate patterns (every 20 trajectories)
```

### Key Behaviors

- **Streaming**: Real-time token streaming with markdown-to-ANSI rendering and cursor animation
- **Ctrl+C**: Sets cancellation flag (doesn't kill process), aborts streaming gracefully
- **Checkpoints**: Pauses every N turns (default 25) to let user decide whether to continue
- **Auto-compaction**: Trims old messages when context exceeds 80% of window
- **Context trimming**: Truncates large tool results (>4000 chars → 2000), drops older messages to fit context window
- **Prompt caching**: System message and last user message marked with `cache_control: ephemeral`
- **Bash confirmation**: Every bash command shown to user for Y/n approval
- **Sub-agents**: Run concurrently with live progress tree, max 15 turns each, no access to `ask_user`/`spawn_agent`

## Reinforcement Learning System (4 Layers)

### Layer 1: Trajectory Logging (`trajectory.rs`)
Every agent run produces a `Trajectory` with composite reward (0–1):
- `completion` (0.20): 1.0 if finished without error
- `no_retry` (0.20): 1.0 unless user invoked `/undo` or `/retry`
- `no_errors` (0.10): ratio of successful tool calls
- `efficiency` (0.15): expected vs actual tool count
- `self_score` (0.15): from agent's `reflect` assessment
- `base` (0.20): awarded for attempting

Request classification via LLM (20 categories: `code_debug`, `code_build`, `investigation`, `report`, `kpi`, `forecast`, etc.) with keyword fallback for short inputs.

### Layer 2: Experience Retrieval (`experience.rs`)
Finds high-scoring (≥0.7) trajectories of the same request_type. Extracts and injects:
- Tool-use patterns (sequences that scored well)
- Successful query patterns
- Skill effectiveness rankings
- Sub-agent spawn insights
- Bandit-driven recommendations

### Layer 3: Learned Patterns (`learned.rs`)
Every 20 trajectories, aggregates all history into `memory/learned/patterns.json`:
- Tool preferences by task type
- Skill rankings (avg score, use count)
- Spawn recommendations (with/without comparison)
- Common mistakes (high-failure tools, frequently retried task types)
- Query tips from successful patterns

Injected into the system prompt on startup.

### Layer 4a: Thompson Sampling (`bandit.rs`)
Binary bandits (Beta distributions) keyed by request_type for three decisions:
- Should we auto-load a skill?
- Should we spawn sub-agents?
- Should we probe before executing?

Activates after 5 observations. Requires 60% confidence to act.

### Layer 4b: LinUCB Contextual Bandits (`bandit.rs`)
8-feature contextual bandits for the same three decisions:
- Features: word count, code/error/data/research term density, file path mentions, is_question, complexity
- UCB score = θᵀx + α√(xᵀA⁻¹x) with ridge regression
- Activates after 10 observations, falls back to Thompson Sampling before that

### Layer 5: GRPO + Reflexion (`distill.rs`)
- **GRPO**: Every 5 new trajectories per request_type, sends trajectory summaries to utility LLM to extract 3-7 actionable rules. Stored in `memory/learned/insights_{type}.json`
- **Reflexion**: When score < 0.5, asks LLM "what went wrong?" and "what to do instead?". Stores max 5 reflections per type in `memory/learned/reflections_{type}.json`

## Tools (18 total)

| Tool | Description |
|------|-------------|
| `clickhouse_query` | Read-only SQL against ClickHouse (HTTP API). Auto-LIMIT, safety checks, CSV/Pretty/JSON output |
| `schema_discover` | ClickHouse schema discovery with 1-hour disk cache. Columns, types, row count, 3-row sample |
| `bash` | Shell execution with user confirmation prompt. SQL safety checked |
| `read_file` | Read file contents |
| `write_file` | Write file (creates parent dirs). Use `output/` for data, `reports/` for deliverables |
| `code_edit` | Find-and-replace edit. Fails on non-unique match unless `replace_all=true` |
| `grep_search` | Recursive regex search. Skips binary, hidden dirs, `node_modules`, `target` |
| `glob_search` | File pattern matching. Up to 100 results |
| `git` | Safe git commands. Blocks `push --force`, `reset --hard`, `clean -f`, `branch -D` |
| `http_request` | HTTP client (GET/POST/PUT/DELETE/PATCH/HEAD). 30s timeout, 10KB truncation |
| `web_search` | Tavily search API. Returns answer + up to 10 results with titles/URLs/snippets |
| `web_fetch` | Fetch URL content. Tavily extract preferred, direct HTTP fallback. HTML → text stripping |
| `load_skill` | Load skill methodology by name. Searches flat + 8 subdirectories |
| `think` | Internal reasoning scratchpad. No side effects |
| `reflect` | Self-assessment checkpoint. `continue`/`adjust`/`escalate` |
| `ask_user` | Ask clarifying question with optional multiple-choice options |
| `spawn_agent` | Delegate task to concurrent sub-agent with its own context. Returns text result |

### Probe System (`tools/probe.rs`)
Lightweight pre-execution validation (bandit-controlled):
- `clickhouse_query`: Runs query with LIMIT 10 to validate syntax/schema
- `bash`: Checks file targets exist for rm/mv/cp
- `write_file`: Checks if file exists (overwrite warning)
- `code_edit`: Verifies `old_text` exists and is unique
- `git`: Validates refs/branches with `rev-parse`
- `http_request`: HEAD request before mutating methods
- `web_fetch`: HEAD request to check reachability

## Skills (49 total)

Organized in `prompts/skills/` with 8 subdirectories. Invoked via `/<name>` or auto-loaded by bandits.

### Data & Analytics (`data/`)
`analyze`, `report`, `investigate`, `schema`, `compare`, `kpi`, `trend`, `cohort`, `funnel`, `segment`, `sql`, `explain`, `research`

### Machine Learning (`ml/`)
`forecast`, `anomaly-detect`, `feature-eng`, `classify`, `model-eval`, `recommend`, `embed`, `drift`, `explain-model`

### Statistical Analysis (`stats/`)
`hypothesis`, `experiment`, `causal`, `distribution`, `regression`, `simulate`, `survival`, `bayesian`, `sensitivity`

### Data Engineering (`engineering/`)
`data-quality`, `lineage`, `optimize`, `reconcile`, `profile`, `monitor`, `blueprint`, `contract`

### Cross-Domain (`shared/`)
`reduce`, `graph`

### Code Engineering (`code/`)
`implement`, `debug`, `refactor`, `review`

### Research (`research/`)
`deep-research`, `competitive`

### Operations (`ops/`)
`incident`, `automate`

## CLI Commands

| Command | Action |
|---------|--------|
| `/help` | Show available commands |
| `/clear` | Reset conversation |
| `/compact` | Trim older messages (keep system + last 4) |
| `/undo` | Remove last exchange, mark trajectory as retried |
| `/retry` | Re-send last user message with fresh context |
| `/model` | Show current model |
| `/usage` | Session token/cost stats |
| `/save` | Save conversation to `conversations/` as JSON |
| `/quit` | Exit |

Multiline input: backslash continuation (`\`) or unclosed delimiters (backticks, brackets, parens, braces).

## Configuration

All from environment variables (`.env` file in runtime directory):

| Variable | Required | Default | Purpose |
|----------|----------|---------|---------|
| `OPENROUTER_API_KEY` | Yes | — | OpenRouter API key |
| `DEFAULT_MODEL` | Yes | — | Primary LLM model ID |
| `UTILITY_MODEL` | No | `DEFAULT_MODEL` | Cheap model for classification/distillation/reflection |
| `MAX_TOKENS` | No | 32768 | Max output tokens per response |
| `CHECKPOINT_INTERVAL` | No | 25 | Pause every N turns for user confirmation (0 = never) |
| `CONTEXT_WINDOW` | No | 200000 | Context window size for auto-compaction |
| `SYSTEM_PROMPT` | No | `prompts/system.md` | Path to system prompt |
| `CLICKHOUSE_HOST` | For DB | — | ClickHouse server host |
| `CLICKHOUSE_PORT` | No | 8123 | ClickHouse HTTP port |
| `CLICKHOUSE_DATABASE` | No | default | ClickHouse database name |
| `CLICKHOUSE_USER` | No | default | ClickHouse username |
| `CLICKHOUSE_PASSWORD` | No | — | ClickHouse password |
| `TAVILY_API_KEY` | For web | — | Tavily search/extract API key |
| `REDIS_URL` | For serve | `redis://127.0.0.1:6379` | Redis connection URL for task queue and event bus |
| `WORKER_CONCURRENCY` | No | 4 | Number of concurrent worker threads per process |

**Rules**: No hardcoded model names anywhere. All LLM calls go through OpenRouter.

## Dependencies (Cargo.toml)

`tokio` (async), `reqwest` (HTTP/streaming), `serde`/`serde_json` (serialization), `chrono` (dates), `thiserror` (errors), `tracing` (logging), `rustyline` (REPL), `uuid` (trajectory IDs), `dotenvy` (.env), `terminal_size`, `glob`, `regex`, `redis` (task queue + event bus)

## Task Queue Architecture (Server Mode)

When running in `--serve` mode, the runtime uses a Redis-backed task queue instead of direct thread spawning:

### Components
- **API Server** (Axum) — accepts HTTP requests, enqueues tasks, subscribes to Redis events for SSE
- **Redis** — task queue (LIST), event bus (PUBSUB), conversation locks (SET NX), response bus (LIST + BLPOP)
- **Workers** — background threads that dequeue tasks and run agents

### Flow
1. `POST /conversations/:id/messages` → persists message to DB, enqueues task to `maven:tasks`
2. Worker dequeues task, acquires lock (`maven:lock:{conv_id}`), runs `agent::run()`
3. Agent events published to `maven:events:{conv_id}` via Redis PUBSUB
4. `GET /conversations/:id/stream` subscribes to Redis PUBSUB, relays as SSE
5. Interactive events (bash_confirm, ask_user, checkpoint) block worker on `BLPOP maven:resp:{conv_id}:{confirm_id}`
6. `POST /conversations/:id/tool-response` pushes response to that Redis LIST
7. On completion, worker drains `maven:pending:{conv_id}` for queued follow-up messages

### Key Properties
- **No "agent already running" errors** — messages queue instead of being rejected
- **Horizontally scalable** — multiple API servers and workers can share Redis
- **Stateless API servers** — no in-memory state, all coordination via Redis
- **Per-conversation ordering** — tasks for the same conversation execute sequentially

### Redis Key Patterns
| Key | Type | Purpose |
|-----|------|---------|
| `maven:tasks` | LIST | Global FIFO task queue |
| `maven:lock:{conv_id}` | STRING (NX, 600s TTL) | Conversation execution lock |
| `maven:pending:{conv_id}` | LIST | Per-conversation overflow queue |
| `maven:events:{conv_id}` | PUBSUB channel | SSE events from worker to API |
| `maven:resp:{conv_id}:{confirm_id}` | LIST | Interactive response from API to worker |

## System Prompt Assembly (`main.rs`)

At startup, the system prompt is assembled from:
1. `prompts/system.md` — base system prompt
2. `prompts/context/business_context.md` — with date template variables (`{{current_date}}`, `{{yesterday}}`, `{{week_start}}`, etc.)
3. `prompts/context/schema_injection.md` — cached schemas from `memory/schemas/` (JSON files)
4. `prompts/context/query_history.md` — cached queries from `memory/queries/`
5. Learned patterns from `memory/learned/patterns.json` (Phase 3)

## Memory Layout

```
memory/
  schemas/            # Table schemas (JSON, auto-cached by schema_discover, 1h TTL)
  trajectories/       # Execution trajectories (JSON, timestamped)
  learned/            # RL outputs
    patterns.json     # Aggregated learned patterns (Phase 3)
    bandits.json      # Thompson Sampling + LinUCB state (Phase 4/C)
    insights_*.json   # GRPO-distilled strategies per type (Phase A)
    reflections_*.json # Failure reflections per type (Phase B)
  queries/            # Cached successful queries
```

## Sub-Agent Architecture

The runtime supports parallel sub-agent delegation for complex, multi-part tasks. Sub-agents are isolated workers — they receive a task, execute autonomously, and return results to the parent.

**Design principles:**
- Sub-agents must never interact with the user — they work autonomously
- Sub-agents cannot spawn further sub-agents (no recursion)
- Multiple sub-agents run concurrently when their tasks are independent
- All sub-agent output is buffered — only surfaces through the parent agent
- Sub-agents share the same safety constraints as the parent (read-only DB, SQL blocking)
- Keep sub-agent tasks focused — one clear objective per agent

**When to use sub-agents vs direct execution:**
- Single query or simple task → execute directly
- Multiple independent data fetches → parallel sub-agents
- Complex analysis requiring different data → chain through files in `output/`
- Never use sub-agents for tasks that need user input mid-execution

**Current limitation:** Sub-agents use a generic system prompt, not the specialist prompts from `agents/*.md`. The agent prompt files exist for future integration.

## Data Sources

Data source configuration lives in `config/` and credentials are loaded from environment variables.

**Rules:**
- All database access is **read-only**. No DDL/DML.
- Queries must always have a `LIMIT` clause and a timeout
- Schema discovery results are cached to disk (1-hour TTL) — don't re-discover unnecessarily
- Use the native `clickhouse_query` tool for ClickHouse, not `bash` + `curl`
- Use DuckDB (via `bash`) for local CSV analysis — joins, window functions, pivots
- Never expose connection credentials in output, logs, or reports

## Project Organization

- **`runtime/src/`** — Rust source. The execution engine — tools, agent loop, RL, rendering.
- **`runtime/prompts/`** — LLM-facing content. System prompt, skills (49 across 8 subdirs), context templates.
- **`runtime/memory/`** — Persistent state. Schema caches, trajectories, learned patterns, bandits. All JSON.
- **`runtime/docs/`** — Architecture documentation.
- **`agents/`** — Sub-agent prompt files defining specialist personas.
- **`config/`** — Connection configs and env var templates. Never commit secrets.
- **`output/`** — Intermediate results (CSV). Ephemeral.
- **`reports/`** — Generated reports (Markdown). Persistent deliverables.

**Conventions:**
- New tools → `src/tools/` as a module, register in `mod.rs` dispatch + `definitions()`
- New skills → `prompts/skills/<category>/` as `.md` — auto-discovered at runtime
- New agents → `agents/` as `.md`
- Intermediate data → `output/`, final reports → `reports/`

## Safety Rules

1. **Read-only databases** — `INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, `TRUNCATE`, `CREATE`, `GRANT`, `REVOKE` are blocked at the SQL parsing layer. Never bypass.
2. **Query limits** — Every query gets a `LIMIT` (auto-injected) and a 30s timeout. Don't remove these.
3. **Shell approval** — Every bash command requires user confirmation. Don't bypass this gate.
4. **Git safety** — Destructive ops (`push --force`, `reset --hard`, `clean -f`, `branch -D`) are blocked. Use `bash` with confirmation if truly needed.
5. **Secret hygiene** — API keys, passwords, tokens never appear in output, reports, or logs. They come from `.env` and stay there.
6. **External side-effects** — Slack, webhooks, API calls, deployments require explicit user approval.
7. **Input validation** — Skill names are sanitized (alphanumeric + hyphens only) to prevent path traversal.

## Engineering Standards

### Code
- **No hardcoded model names** — All model IDs come from `.env` (`DEFAULT_MODEL`, `UTILITY_MODEL`)
- **All LLM calls through OpenRouter** — Never call provider APIs directly. `llm.rs` is the single LLM interface.
- **Error handling** — Use `Result<T, AgentError>` everywhere. No `unwrap()` on user-facing paths.
- **Show before modifying** — When changing files, show proposed changes and impact before applying.

### Data Quality
- **Precision** — Financial: currency codes + decimals. Code: exact syntax. Research: citations.
- **Date ranges** — Explicit inclusive/exclusive boundaries (`>=` and `<`). Default UTC.
- **Nulls** — Handle explicitly. Document what missing values mean.
- **Percentages** — Always show numerator and denominator.
- **Comparisons** — State baseline period. Show absolute AND relative change.
- **Statistics** — Note sample sizes. Don't claim significance without testing.

### Adding Capabilities
- **New tool**: Module in `src/tools/`, add to `mod.rs` dispatch + `definitions()`, consider probe support
- **New skill**: `.md` in `prompts/skills/<category>/` — auto-discovered, no code changes needed
- **New agent**: `.md` in `agents/`
- **New RL signal**: Extend `TrajectoryBuilder` and `Rewards` in `trajectory.rs`, update weights


<claude-mem-context>
# Recent Activity

<!-- This section is auto-generated by claude-mem. Edit content outside the tags. -->

*No recent activity*
</claude-mem-context>