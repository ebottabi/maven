# Query Timeout

The query exceeded the maximum execution time of {{timeout_seconds}} seconds.

**Query that timed out:**
```sql
{{sql}}
```

## What to Do

1. **Reduce scope** — Add tighter date range filters, filter to specific entities, reduce granularity
2. **Simplify joins** — Avoid joining large tables without filters applied first
3. **Use approximations** — Consider `approx_count_distinct()` instead of `COUNT(DISTINCT ...)` in ClickHouse
4. **Sample first** — Add `SAMPLE 0.1` (ClickHouse) to test on a subset before running full query
5. **Break it up** — Split into multiple smaller queries and join results locally with DuckDB

Do NOT simply increase the timeout. Optimize the query instead.
