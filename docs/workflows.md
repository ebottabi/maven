# Workflows

Workflows are how skills, agents, and tools compose into end-to-end analyses.

## Workflow Selection Logic

The supervisor picks the simplest path that answers the question:

```
User request
    |
    v
Is this a skill invocation? (/kpi, /analyze, /cohort, etc.)
    |
    +-- Yes --> follow the skill's defined process
    |
    +-- No --> reason about complexity:
                |
                +-- Single number/table? --> direct Bash query
                +-- Needs analysis? --> data agent + analysis
                +-- Needs formatting? --> + report agent
                +-- Needs delivery? --> + action agent
```

## Example Workflows

### Direct: Quick Metric (no agents)

**User:** "How many transactions today?"

```
Supervisor:
  Bash: clickhouse-client ... --query "SELECT count() FROM transactions
        WHERE created_at >= today()" --format Pretty
  Return: "42,531 transactions so far today (UTC)"
```

### Skill: /kpi (multi-query, formatted)

**User:** `/kpi`

```
Supervisor follows .claude/commands/kpi.md:
  1. Bash: query today's metrics --> output/kpi_today.csv
  2. Bash: query yesterday's metrics --> output/kpi_yesterday.csv
  3. Bash: query same day last week --> output/kpi_lastweek.csv
     (parallel)
  4. Observe: all CSVs have data
  5. DuckDB: join all three, compute DoD and WoW changes
  6. Format as dashboard and display
  7. Save to reports/2024-01-15_kpi_dashboard.md
```

### Skill: /cohort (complex multi-step)

**User:** `/cohort monthly signups retention`

```
Supervisor follows .claude/commands/cohort.md:
  1. Check memory/schemas/ for user and event tables
  2. Agent(data.md): build cohort assignment query
     --> output/cohort_raw.csv
  3. Observe: data has expected cohort months and period numbers
  4. Agent(analysis.md): compute retention matrix, LTV curves
     --> output/retention_matrix.csv
  5. Observe: retention rates decline monotonically (sanity check)
  6. Agent(report.md): format retention matrix + insights
     --> reports/2024-01-15_cohort_analysis.md
  7. Return report
```

### Skill: /investigate (detective work)

**User:** `/investigate payment success rate dropped 5% yesterday`

```
Supervisor follows .claude/commands/investigate.md:
  1. Agent(data.md): hourly success rates, last 72h --> output/success_hourly.csv
  2. Agent(data.md): failure reasons breakdown --> output/failure_reasons.csv
  3. Agent(data.md): success rates by provider --> output/success_by_provider.csv
  4. Agent(data.md): success rates by country --> output/success_by_country.csv
     (parallel)
  5. Observe: all data present. Identify the spike window.
  6. Agent(analysis.md): correlate across dimensions, identify root cause
     --> output/investigation_analysis.csv
  7. Observe: one provider shows 3x normal failure rate starting at 14:00 UTC
  8. Agent(report.md): investigation summary with timeline and impact
     --> reports/2024-01-15_investigation_payment_failures.md
  9. Return findings. Ask if user wants to notify on-call.
```

### Skill: /report with delivery

**User:** `/report weekly revenue` then "send to #finance"

```
Supervisor follows .claude/commands/report.md:
  1. Agent(data.md): this week revenue by product --> output/revenue_current.csv
  2. Agent(data.md): last week revenue by product --> output/revenue_previous.csv
     (parallel)
  3. Agent(analysis.md): compute growth, rank products, identify movers
     --> output/revenue_analysis.csv
  4. Agent(report.md): format executive report
     --> reports/2024-01-15_weekly_revenue.md

User: "send to #finance"
  5. Agent(action.md): preview message, ask approval
  6. User approves
  7. curl to Slack webhook
  8. Save execution to memory/executions/
```

## The Observe-Reflect Loop

After every step, the supervisor validates like a senior analyst:

```
Results returned
    |
    +-- Empty dataset?
    |     Query might be wrong (bad table, wrong date filter)
    |     Or genuinely no data (tell user, explain why)
    |
    +-- Suspicious numbers?
    |     All zeros: probably wrong column or filter
    |     Negative revenue: check for refund logic
    |     Impossibly large: check for double-counting or wrong units
    |     Round numbers: might be hitting a LIMIT or default
    |
    +-- Doesn't answer the question?
    |     Wrong granularity (daily when monthly was asked)
    |     Missing dimension (asked "by country" but got totals only)
    |     Wrong metric (volume when revenue was asked)
    |
    +-- Error?
          Timeout: narrow the date range or add stronger filters
          Table not found: check schema, discover tables
          Column not found: verify against cached schema
          Permission denied: check credentials
```

Don't pass through garbage. Fix it before the user sees it.
