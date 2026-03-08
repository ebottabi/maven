# Maven Runtime

An autonomous agent runtime built in Rust. Combines LLM-powered reasoning with tool use, sub-agent delegation, and a multi-layer reinforcement learning system.

Domain-agnostic execution — data analysis, code engineering, research, browser automation, and operations.

## Features

- **Streaming LLM** — Real-time token streaming via OpenRouter with prompt caching
- **Streaming Tool Dispatch** — Tools start executing while the LLM is still generating
- **18 Tools** — File ops, shell, git, HTTP, ClickHouse, web search/fetch, browser automation, email, calendar, maps, weather, code sandbox, and more
- **49 Skills** — Reusable methodologies across 8 categories (data, ML, stats, engineering, code, research, ops, cross-domain)
- **Sub-Agent Delegation** — Parallel sub-agents for complex multi-part tasks
- **Reinforcement Learning** — 4-layer system: trajectory logging, experience retrieval, learned patterns, contextual bandits (Thompson Sampling + LinUCB)
- **Browser Automation** — Headless Chrome via CDP with full-page screenshots and visual action indicators
- **Safety** — SQL DDL/DML blocking, bash confirmation prompts, git destructive op blocking, spending limits, action audit log

## Requirements

- Rust 1.85+ (edition 2024)
- [OpenRouter API key](https://openrouter.ai/)
- Chrome or Chromium (for browser tools, optional)
- Python 3 (for code sandbox, optional)

## Quick Start

```bash
# Clone and build
cd runtime
cargo build --release

# Configure
cp .env.example .env
# Edit .env with your OPENROUTER_API_KEY and DEFAULT_MODEL

# Run
cargo run
```

Or use the install script:

```bash
./install.sh
maven-runtime
```

## Configuration

All configuration via environment variables (`.env` file):

| Variable | Required | Default | Description |
|----------|----------|---------|-------------|
| `OPENROUTER_API_KEY` | Yes | — | OpenRouter API key |
| `DEFAULT_MODEL` | Yes | — | Primary LLM model ID |
| `UTILITY_MODEL` | No | `DEFAULT_MODEL` | Cheap model for classification/distillation |
| `MAX_TOKENS` | No | 32768 | Max output tokens per response |
| `CONTEXT_WINDOW` | No | 200000 | Context window size |
| `CHECKPOINT_INTERVAL` | No | 25 | Pause every N turns (0 = never) |
| `CLICKHOUSE_HOST` | No | — | ClickHouse server (for DB tools) |
| `TAVILY_API_KEY` | No | — | Tavily API key (for web search/fetch) |

## Architecture

```
User Input
  -> main.rs: REPL, skill detection, experience context injection
    -> agent/mod.rs: streaming select! loop
      -> llm/mod.rs: OpenRouter API (SSE streaming + prompt caching)
      -> tools/: execute tool calls (parallel, with safety checks)
      -> agent/mod.rs: sub-agent orchestration (concurrent)
    -> learning/trajectory.rs: log trajectory with composite rewards
    -> learning/bandit.rs: update Thompson Sampling + LinUCB
    -> learning/distill.rs: GRPO insights + Reflexion (background)
```

### Source Layout

```
src/
  main.rs                 Entry point, REPL, system prompt assembly
  config.rs               Config from environment variables
  error.rs                Error types
  types.rs                Message, ToolCall, TokenUsage, ToolDef
  render.rs               Terminal UI, markdown-to-ANSI, spinners

  agent/
    mod.rs                Agent loop, streaming dispatch, sub-agents

  llm/
    mod.rs                OpenRouter client, SSE streaming, prompt caching

  learning/
    trajectory.rs         Trajectory recording + classification
    experience.rs         Experience retrieval + context injection
    distill.rs            GRPO distillation + Reflexion
    learned.rs            Aggregated pattern generation
    bandit.rs             Thompson Sampling + LinUCB bandits
    synthesis.rs          Tool + skill synthesis

  safety/
    mod.rs                SQL safety, command safety
    limits.rs             Spending + rate limits
    action_log.rs         Immutable action audit trail

  tools/
    mod.rs                Tool registry + dispatch
    bash.rs               Shell execution
    files.rs              Read, write, list files
    code_edit.rs          Find-and-replace editing
    clickhouse.rs         ClickHouse queries + schema discovery
    web.rs                Web search + fetch (Tavily)
    grep.rs               Recursive regex search
    glob_tool.rs          File pattern matching
    git.rs                Safe git operations
    http.rs               HTTP client
    browser.rs            Headless Chrome (CDP)
    email.rs              Gmail / Microsoft Graph
    calendar.rs           Calendar read/write
    contacts.rs           Contact lookup
    tasks.rs              Task create/list
    document.rs           Document reading
    maps.rs               Place search + directions
    weather.rs            Weather forecast
    currency.rs           FX conversion
    notification.rs       Push notifications
    sandbox.rs            Code execution sandbox
    file_gen.rs           PDF generation
    memory.rs             Memory store/search/entities
    skill.rs              Skill loading + resolution
    reasoning.rs          Think + reflect (no side effects)
    probe.rs              Pre-execution validation

  memory/
    mod.rs                SQLite semantic memory

  auth/
    mod.rs                OAuth 2.0 flows
    vault.rs              Encrypted credential storage

  goals.rs                Persistent goal tracking
  approval.rs             Async approval queue
  scheduler.rs            Daemon mode + cron triggers
  ingest.rs               Webhook listener + file watcher
```

### Skills

49 skills organized in `prompts/skills/` across 8 subdirectories:

| Category | Skills |
|----------|--------|
| **Data** | analyze, report, investigate, schema, compare, kpi, trend, cohort, funnel, segment, sql, explain, research |
| **ML** | forecast, anomaly-detect, feature-eng, classify, model-eval, recommend, embed, drift, explain-model |
| **Stats** | hypothesis, experiment, causal, distribution, regression, simulate, survival, bayesian, sensitivity |
| **Engineering** | data-quality, lineage, optimize, reconcile, profile, monitor, blueprint, contract |
| **Code** | implement, debug, refactor, review |
| **Research** | deep-research, competitive |
| **Operations** | incident, automate, briefing, email-digest, plan-week, travel-plan, schedule |
| **Cross-Domain** | reduce, graph |

Invoke with `/skill-name` (e.g., `/analyze`, `/forecast`).

### Reinforcement Learning

The runtime learns from every execution through 5 layers:

1. **Trajectory Logging** — Composite reward from 6 signals (completion, no-retry, no-errors, efficiency, self-score, base)
2. **Experience Retrieval** — Finds similar past trajectories, extracts successful patterns
3. **Learned Patterns** — Aggregates tool preferences, skill rankings, common mistakes into system prompt
4. **Thompson Sampling** — Binary bandits for spawn/skill/probe decisions per request type
5. **LinUCB Contextual Bandits** — 8-feature contextual bandits, activates after 10 observations
6. **GRPO + Reflexion** — Distills verbal strategies from trajectory groups; reflects on failures

## CLI Commands

| Command | Action |
|---------|--------|
| `/help` | Show available commands |
| `/clear` | Reset conversation |
| `/compact` | Trim older messages |
| `/undo` | Remove last exchange |
| `/retry` | Re-send last message |
| `/model` | Show current model |
| `/usage` | Session token/cost stats |
| `/save` | Save conversation to JSON |
| `/quit` | Exit |

Multiline input: end a line with `\` or leave delimiters unclosed.

## Project Structure

```
runtime/
  src/                Source code
  prompts/
    system.md         Base system prompt
    skills/           49 skill definitions (8 subdirs)
    context/          Business context, schema injection templates
  memory/             Persistent state (schemas, trajectories, learned patterns)
  config/             Connection configs
  agents/             Sub-agent prompt files
  docs/               Architecture documentation
  output/             Intermediate results (ephemeral)
  reports/            Generated reports (persistent)
```

## License

Proprietary. All rights reserved.
