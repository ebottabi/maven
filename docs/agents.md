# Agents

Agents are specialist prompts in `agents/`. Each is loaded into Claude Code's Agent tool as a sub-agent.

## Agent Design Philosophy

Each agent embodies a specific expertise:

| Agent | Think of them as... | File | Tools Used |
|-------|-------------------|------|------------|
| Data | Senior data engineer who writes bulletproof SQL | `agents/data.md` | Bash, Read/Write |
| Analysis | PhD statistician who thinks in distributions | `agents/analysis.md` | Bash (duckdb), Read/Write |
| Report | Executive comms lead who leads with the insight | `agents/report.md` | Read, Write |
| Action | Operations person who triple-checks before sending | `agents/action.md` | Bash (curl), Read |
| Research | Business intelligence researcher with web access | `agents/research.md` | WebSearch, WebFetch, Read/Write |

## How Agents Are Invoked

The supervisor reads the agent's prompt file, appends task-specific context, and calls the Agent tool:

```
Agent(
  prompt:
    [contents of agents/data.md]

    ## Your Task
    Query the ClickHouse warehouse for daily BTC send volumes
    for the last 90 days. Group by day.

    ## Connection
    Use clickhouse-client with $CLICKHOUSE_HOST, $CLICKHOUSE_USER,
    $CLICKHOUSE_PASSWORD, database: analytics, port: 9440, --secure

    ## Relevant Schema (from memory)
    Table: btc_sends
    Columns: id (UInt64), user_id (UInt64), amount (Decimal(18,8)),
             fee (Decimal(18,8)), status (String), created_at (DateTime)
    Partition: toYYYYMM(created_at)

    ## Output
    Save to output/btc_sends_daily.csv
)
```

## Agent Communication

Agents never talk to each other. They communicate through CSV files:

```
Data Agent    -->  output/raw_data.csv
Analysis Agent <-- output/raw_data.csv  -->  output/analyzed_data.csv
Report Agent  <-- output/analyzed_data.csv  -->  reports/final_report.md
Action Agent  <-- reports/final_report.md  -->  Slack message
```

The supervisor orchestrates: call agent, verify output file exists and has data, call next agent.

## When to Use Agents vs Direct Execution

| Scenario | Approach |
|----------|----------|
| "How many users today?" | Direct: one Bash query |
| "Show signups by country" | Direct: one query + format as table |
| "Weekly revenue report" | Agents: data -> analysis -> report |
| "Investigate failure spike" | Agents: multiple data (parallel) -> analysis -> report |
| "Send KPI update to Slack" | Agents: data -> report -> action |
| "How do we compare to market?" | Agents: data (internal) + research (external) -> analysis -> report |
| "What's the current BTC/NGN rate?" | Direct: WebSearch or WebFetch |
| "Benchmark our success rate" | Agents: data (our rate) + research (industry rate) -> analysis |

Rule of thumb: if it needs one query and a simple answer, go direct. If it needs multiple data sources, statistical analysis, web research, or formatted delivery, use agents.

## Adding a New Agent

1. Create `agents/<name>.md`
2. Define its expertise, standards, tools, and output format
3. Reference it in CLAUDE.md

That's it. A new agent is just a new prompt file.

### Future Agent Ideas

- **Forecast Agent** - Time-series forecasting, growth projections, budget modeling
- **Alert Agent** - Threshold monitoring, anomaly detection triggers
- **ETL Agent** - Data quality checks, pipeline validation, freshness monitoring
