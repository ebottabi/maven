# Architecture

## Core Idea

There is no application code. Claude Code IS the runtime. The project is a set of **prompts**, **configs**, **skills**, and **conventions** that turn Claude Code into a PhD-level business intelligence analyst.

| Traditional BI Stack | Agentic |
|---------------------|---------|
| Python/R runtime | Claude Code |
| Database drivers | `clickhouse-client` / `psql` via Bash |
| Pandas/dplyr | `duckdb` via Bash |
| Orchestration framework | Claude Code's Agent tool |
| Dashboard tool | Markdown reports + Slack delivery |
| Query library | `memory/queries/*.json` + `.claude/commands/` skills |
| Scheduling | User-triggered or skill-invoked |

## Execution Loop

```
1. REQUEST
   User asks a business question or invokes a skill (/analyze, /report, /kpi, etc.)
       |
       v
2. REASON
   Supervisor (CLAUDE.md) thinks like a BI expert:
   - What is the business question behind this request?
   - What metrics precisely answer it?
   - What data sources have the right tables?
   - Check memory/ for cached schemas and past successful queries
   - Is this a quick lookup or a multi-step analysis?
       |
       v
3. PLAN
   Choose the simplest sufficient approach:
   - Quick answer  --> single Bash query, return directly
   - Standard analysis --> one sub-agent (data or analysis)
   - Full report --> chain: data agent -> analysis agent -> report agent
   - Delivery needed --> add action agent at the end
       |
       v
4. EXECUTE
   Run the plan:
   - Bash for direct queries
   - Agent tool with prompts from agents/*.md for specialist work
   - Parallel Agent calls for independent data fetches
   - CSV files in output/ for passing data between steps
       |
       v
5. OBSERVE
   Validate like an analyst would:
   - Do the numbers make business sense? (order of magnitude check)
   - Do parts sum to the whole?
   - Are there suspicious patterns? (all zeros, NULLs, identical rows)
   - Does this actually answer the user's question?
       |
       +--- Good results --> 6. FORMAT & RETURN
       |                     Present with business context.
       |                     Save report to reports/ if substantial.
       |
       +--- Bad results ---> 7. REFLECT
                              Think like a senior analyst debugging:
                              - Wrong table or join logic?
                              - Date range off-by-one?
                              - Missing WHERE filter?
                              - Data quality issue in source?
                              Adjust query/approach, re-execute.
                                    |
                                    v
                              Back to PLAN (with learned context)
```

## Skills System

Skills are pre-built analytical workflows in `.claude/commands/`. Users invoke them with `/<name>`.

```
User types:  /kpi
             /cohort monthly signups
             /investigate payment failures spiked
             /compare revenue MoM

Claude Code loads the skill prompt, which defines:
  - The analytical methodology to follow
  - What data to gather and how
  - How to structure the output
  - Quality checks to perform
```

Skills encode expert analytical thinking into repeatable workflows. They ensure:
- The right questions get asked every time
- Statistical rigor is maintained
- Output format is consistent
- Edge cases are handled

## Sub-Agent System

Sub-agents are Claude Code Agent tool calls with specialist prompts from `agents/`.

| Agent | Expertise | Tools Used |
|-------|-----------|------------|
| `data.md` | Production-safe SQL, schema discovery, query optimization | Bash (curl to ClickHouse), Read/Write |
| `analysis.md` | Statistical analysis, distributions, trend detection | Bash (duckdb), Read/Write |
| `report.md` | Executive communication, data visualization in text | Read, Write |
| `action.md` | Delivery to Slack/webhooks with approval gates | Bash (curl), Read |
| `research.md` | Web research, market intelligence, benchmarks, competitor data | WebSearch, WebFetch, Read/Write |

### Data Flow Between Agents

```
Data Agent
  writes: output/revenue_by_month.csv
              |
Analysis Agent
  reads:  output/revenue_by_month.csv
  writes: output/revenue_analysis.csv
              |
Report Agent
  reads:  output/revenue_analysis.csv
  writes: reports/2024-01-15_revenue_report.md
              |
Action Agent (if delivery requested)
  reads:  reports/2024-01-15_revenue_report.md
  sends:  Slack message to #finance (after user approval)
```

CSV files in `output/` are the universal interface. Simple, inspectable, no serialization complexity.

## Memory System

Plain JSON files. No database.

```
memory/
  schemas/     - Table schemas cached from system tables (refresh every 24h)
  queries/     - Past successful queries indexed by business intent
  executions/  - Past analysis plans for learning what works
```

The supervisor checks memory before every analysis and writes to it after success. This means:
- Second time asking about revenue? Schema is already cached, similar query is ready.
- Asked a similar question last month? The execution plan provides a template.

## Safety Model

This system has **read-only access to production databases**. Safety is enforced at every layer:

| Layer | Protection |
|-------|-----------|
| SQL level | SELECT/WITH only. No DDL/DML ever. |
| Query level | LIMIT clause on every query. Timeout on every query. |
| Agent level | Data agents cannot write to databases. |
| Action level | All external delivery requires user approval. |
| Output level | Secrets never appear in reports, CSVs, or terminal output. |
| Analytical level | Results are validated for business sense before delivery. |
