# Data Sources

## Connection Config

All connections in `config/connections.yaml`. Credentials via environment variables. Never hardcoded.

## ClickHouse (Analytical Data Warehouse)

The primary source for analytical queries. Optimized for aggregations over large datasets.

### Connection
```bash
clickhouse-client \
  --host "$CLICKHOUSE_HOST" --port 9440 \
  --user "$CLICKHOUSE_USER" --password "$CLICKHOUSE_PASSWORD" \
  --database analytics --secure \
  --max_execution_time=30
```

### Output Formats
- `--format Pretty` - terminal display (human-readable tables)
- `--format CSVWithNames` - file export (for downstream DuckDB analysis)
- `--format JSON` - structured parsing when needed
- `--format TabSeparatedWithNames` - alternative flat format

### ClickHouse SQL Expertise

**Time functions** (use these, not generic SQL):
- `toStartOfDay(dt)`, `toStartOfWeek(dt, 1)`, `toStartOfMonth(dt)`, `toStartOfQuarter(dt)`
- `today()`, `yesterday()`, `now()`
- `dateDiff('day', start, end)`, `dateAdd(DAY, 7, dt)`
- `toYYYYMM(dt)` for partition-aligned filters

**Aggregation functions**:
- `count()` not `count(*)` (ClickHouse optimization)
- `countIf(condition)`, `sumIf(col, condition)`, `avgIf(col, condition)` - conditional aggregation without CASE
- `uniqExact(col)` - exact distinct count
- `uniq(col)` - approximate distinct (faster on huge datasets)
- `quantile(0.5)(col)` - median, `quantile(0.95)(col)` - P95
- `groupArray(col)` - collect values into an array

**Performance patterns**:
- `PREWHERE` on partition key columns (faster than WHERE for filtered scans)
- Avoid JOINs on large tables when possible - prefer subqueries or pre-aggregation
- Use `LIMIT` always. Use `LIMIT ... BY` for top-N per group
- `FINAL` keyword for CollapsingMergeTree/ReplacingMergeTree tables

**Financial query patterns**:
```sql
-- Revenue with currency handling
SELECT
  toStartOfMonth(created_at) AS month,
  currency,
  count() AS txn_count,
  sum(amount) AS total_volume,
  round(avg(amount), 2) AS avg_size,
  quantile(0.5)(amount) AS median_size,
  sum(fee_amount) AS total_fees
FROM transactions
WHERE created_at >= toStartOfMonth(today() - 365)
  AND status = 'completed'
GROUP BY month, currency
ORDER BY month, currency
LIMIT 10000
```

### Schema Discovery
```sql
-- All tables and columns
SELECT table, name, type, comment
FROM system.columns
WHERE database = 'analytics'
ORDER BY table, position

-- Table sizes and row counts
SELECT table, formatReadableSize(sum(bytes)) AS size,
       sum(rows) AS row_count, count() AS parts
FROM system.parts
WHERE database = 'analytics' AND active
GROUP BY table
ORDER BY sum(bytes) DESC

-- Partition structure
SELECT table, partition, sum(rows) AS rows, count() AS parts
FROM system.parts
WHERE database = 'analytics' AND active
GROUP BY table, partition
ORDER BY table, partition
```

## PostgreSQL (Application Database)

Read replica of the production application DB. Used for data not yet in ClickHouse.

### Connection
```bash
PGPASSWORD="$POSTGRES_READONLY_PASSWORD" psql \
  -h "$POSTGRES_HOST" -p 5432 \
  -U "$POSTGRES_READONLY_USER" -d bitnob_production
```

### Safety Rules
- **Read replica only.** Never query primary.
- **Always timeout.** `SET statement_timeout = '30s'` before every query.
- **Always LIMIT.** Default 5,000 for PostgreSQL (smaller tables, more normalized).
- **COPY for CSV export.** `COPY (query) TO STDOUT WITH CSV HEADER`

### Schema Discovery
```sql
SELECT table_schema, table_name, column_name, data_type,
       is_nullable, column_default,
       col_description((table_schema||'.'||table_name)::regclass, ordinal_position)
FROM information_schema.columns
WHERE table_schema NOT IN ('pg_catalog', 'information_schema')
ORDER BY table_schema, table_name, ordinal_position

-- Table sizes
SELECT schemaname, tablename,
       pg_size_pretty(pg_total_relation_size(schemaname||'.'||tablename)) AS total_size,
       n_live_tup AS approx_rows
FROM pg_stat_user_tables
ORDER BY pg_total_relation_size(schemaname||'.'||tablename) DESC
```

## DuckDB (Local Analysis Engine)

Not a data source - the in-memory analytical engine for joining and transforming CSV results.

### When to Use DuckDB
- Joining data from ClickHouse + PostgreSQL results
- Window functions on query results (growth rates, moving averages, rankings)
- Pivoting/unpivoting data
- Statistical computations (percentiles, stddev, correlations)
- Any transformation that's easier in SQL than string formatting

### Key DuckDB Features
- `read_csv_auto()` - auto-detect CSV schema
- Full window function support (LAG, LEAD, RANK, NTILE, frame specs)
- `PIVOT` / `UNPIVOT` syntax
- `generate_series()` for date filling
- `COPY ... TO` for CSV export
- `median()`, `quantile_cont()`, `stddev()` aggregate functions

## Adding a New Data Source

1. Add connection details to `config/connections.yaml`
2. Add env vars to `config/.env.example`
3. Set env vars in your shell
4. Test: run a simple `SELECT 1` via the CLI tool
5. Discover schema: run schema discovery queries
6. Cache: save schemas to `memory/schemas/`
7. Update `agents/data.md` with the new connection's CLI pattern
