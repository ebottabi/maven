# Memory

Plain JSON files in `memory/`. The analyst's notebook - accumulated knowledge that makes every session smarter than the last.

## Why Memory Matters

Without memory:
- Every session re-discovers table schemas (slow, wasteful)
- Similar questions get answered from scratch every time
- Past mistakes are repeated because there's no learning

With memory:
- Schemas are instant (cached from last discovery)
- "Monthly revenue by product" reuses a proven query
- Failed approaches are remembered and avoided

## Directory Structure

```
memory/
  schemas/        # Table structures, column types, relationships
  queries/        # Successful queries indexed by business intent
  executions/     # Past analysis plans and their outcomes
```

## Schema Cache

**Location:** `memory/schemas/<connection>.<table>.json`
**TTL:** Refresh if older than 24 hours

```json
{
  "connection": "warehouse",
  "table": "transactions",
  "discovered_at": "2024-01-15T10:00:00Z",
  "columns": [
    { "name": "id", "type": "UInt64", "comment": "Primary key" },
    { "name": "user_id", "type": "UInt64", "comment": "FK to users table" },
    { "name": "amount", "type": "Decimal(18,8)", "comment": "Transaction amount in native currency" },
    { "name": "amount_usd", "type": "Decimal(18,2)", "comment": "USD equivalent at time of transaction" },
    { "name": "currency", "type": "String", "comment": "ISO 4217 currency code" },
    { "name": "status", "type": "Enum8('pending','processing','completed','failed','reversed')" },
    { "name": "product_type", "type": "String", "comment": "send, receive, buy, sell, swap" },
    { "name": "created_at", "type": "DateTime", "comment": "UTC timestamp" }
  ],
  "engine": "MergeTree",
  "partition_key": "toYYYYMM(created_at)",
  "order_by": ["user_id", "created_at"],
  "row_count_approx": 15000000,
  "relationships": [
    { "column": "user_id", "references": "users.id" }
  ]
}
```

## Query Library

**Location:** `memory/queries/<intent_name>.json`
**TTL:** No expiry. Clean up manually.

Indexes successful queries by business intent so similar future requests reuse proven SQL.

```json
{
  "intent": "monthly_revenue_by_product",
  "description": "Monthly revenue breakdown by product type, completed transactions only",
  "connection": "warehouse",
  "query": "SELECT toStartOfMonth(created_at) AS month, product_type, count() AS txn_count, sum(amount_usd) AS revenue_usd, uniqExact(user_id) AS unique_users FROM transactions WHERE status = 'completed' AND created_at >= toStartOfMonth(today() - 365) GROUP BY month, product_type ORDER BY month, revenue_usd DESC LIMIT 10000",
  "output_columns": ["month", "product_type", "txn_count", "revenue_usd", "unique_users"],
  "used_count": 7,
  "last_used": "2024-01-15T10:30:00Z",
  "avg_execution_ms": 340,
  "notes": "Use amount_usd not amount for cross-currency comparison"
}
```

## Execution History

**Location:** `memory/executions/<date>_<intent>.json`
**TTL:** 30 days

Records what worked and what didn't so the supervisor can learn.

```json
{
  "request": "Weekly revenue report with product breakdown and WoW comparison",
  "skill_used": "/report",
  "timestamp": "2024-01-15T10:00:00Z",
  "plan": [
    { "step": 1, "agent": "data", "task": "current week revenue by product", "status": "success", "duration_ms": 230, "output": "output/revenue_current.csv", "rows": 12 },
    { "step": 2, "agent": "data", "task": "previous week revenue by product", "status": "success", "duration_ms": 215, "output": "output/revenue_previous.csv", "rows": 12 },
    { "step": 3, "agent": "analysis", "task": "compute WoW growth by product", "status": "success", "duration_ms": 150, "output": "output/revenue_wow.csv" },
    { "step": 4, "agent": "report", "task": "format executive report", "status": "success", "duration_ms": 100, "output": "reports/2024-01-15_weekly_revenue.md" }
  ],
  "outcome": "success",
  "total_duration_ms": 695,
  "output_file": "reports/2024-01-15_weekly_revenue.md",
  "lessons": "Product breakdown from ClickHouse transactions table. Use amount_usd for cross-currency totals."
}
```

## How the Supervisor Uses Memory

### Before every analysis
1. `Glob memory/schemas/*.json` - what schemas are cached?
2. `Grep memory/queries/ "revenue"` (or relevant keyword) - any reusable queries?
3. `Grep memory/executions/ "similar intent"` - how was this handled before?

### After every successful analysis
1. Cache any newly discovered schemas
2. Save the query if it's likely reusable (not a one-off)
3. Log the execution plan with timing and outcome

### Memory hygiene
- Schemas older than 24h: re-discover on next use
- Execution logs older than 30 days: can be deleted
- Queries unused for 90+ days: review for relevance
- User can say "forget schema cache" or "clear query history" for manual cleanup
