# Tools

No custom tools. Everything maps to Claude Code built-ins + CLI commands that any analyst would use.

## Tool Mapping

### Data & Analysis
| Capability | Claude Code Tool | CLI / Method |
|-----------|-----------------|-------------|
| Query ClickHouse | Bash | `curl` to ClickHouse HTTP interface (port 8123) |
| Query PostgreSQL | Bash | `psql -c "SET statement_timeout='30s'; COPY (...) TO STDOUT CSV HEADER"` |
| Analytical SQL | Bash | `duckdb -c "..."` (joins, windows, pivots on local CSVs) |
| Delegate work | Agent | Load specialist prompt from `agents/*.md` |

### Web Research
| Capability | Claude Code Tool | Usage |
|-----------|-----------------|-------|
| Search the web | WebSearch | Market data, benchmarks, competitor info, FX rates, news |
| Fetch web content | WebFetch | Pull full page content from a URL for extraction |

### File System
| Capability | Claude Code Tool | Usage |
|-----------|-----------------|-------|
| Read any file | Read | CSVs, schemas, configs, reports, any local file |
| Write/create files | Write | Reports, exports, memory entries, new configs |
| Find files by name | Glob | Pattern matching (`**/*.csv`, `memory/schemas/*.json`) |
| Search inside files | Grep | Find text/patterns across file contents |
| Directory operations | Bash | `ls`, `mkdir -p` for exploring and creating paths |

### Delivery
| Capability | Claude Code Tool | CLI / Method |
|-----------|-----------------|-------------|
| Slack notify | Bash | `curl -X POST "$SLACK_WEBHOOK_URL" -d '...'` |
| Webhook call | Bash | `curl -X POST "$REPORTING_WEBHOOK_URL" -d '...'` |

## ClickHouse HTTP Patterns

Always load credentials first: `source /Users/ebot/bitnob/agentic/config/.env`

### Quick count (display in terminal)
```bash
curl -s "http://$CLICKHOUSE_HOST:8123/?database=$CLICKHOUSE_DATABASE" \
  -H "X-ClickHouse-User: $CLICKHOUSE_USER" \
  -H "X-ClickHouse-Key: $CLICKHOUSE_PASSWORD" \
  --data-binary "SELECT count() FROM transactions WHERE created_at >= today() FORMAT Pretty"
```

### Analytical query to CSV
```bash
curl -s "http://$CLICKHOUSE_HOST:8123/?database=$CLICKHOUSE_DATABASE" \
  -H "X-ClickHouse-User: $CLICKHOUSE_USER" \
  -H "X-ClickHouse-Key: $CLICKHOUSE_PASSWORD" \
  --data-binary "
    SELECT
      toStartOfMonth(created_at) AS month,
      count() AS txn_count,
      sumIf(cent_amount, cent_amount IS NOT NULL) / 100 AS total_volume_usd,
      uniqExact(company_id) AS unique_companies,
      round(avg(cent_amount) / 100, 2) AS avg_txn_size_usd
    FROM transactions
    WHERE created_at >= '2026-01-01' AND created_at < '2027-01-01'
      AND status = 'success'
    GROUP BY month
    ORDER BY month
    LIMIT 10000
    FORMAT CSVWithNames
  " > output/monthly_metrics.csv
```

### Schema discovery
```bash
curl -s "http://$CLICKHOUSE_HOST:8123/?database=$CLICKHOUSE_DATABASE" \
  -H "X-ClickHouse-User: $CLICKHOUSE_USER" \
  -H "X-ClickHouse-Key: $CLICKHOUSE_PASSWORD" \
  --data-binary "
    SELECT table, name, type, comment
    FROM system.columns
    WHERE database = currentDatabase()
    ORDER BY table, position
    FORMAT CSVWithNames
  " > output/full_schema.csv
```

## PostgreSQL CLI Patterns

### Quick query
```bash
PGPASSWORD="$POSTGRES_READONLY_PASSWORD" psql \
  -h "$POSTGRES_HOST" -U "$POSTGRES_READONLY_USER" -d bitnob_production \
  -c "SET statement_timeout = '30s'; SELECT count(*) FROM users WHERE created_at >= CURRENT_DATE"
```

### Export to CSV
```bash
PGPASSWORD="$POSTGRES_READONLY_PASSWORD" psql \
  -h "$POSTGRES_HOST" -U "$POSTGRES_READONLY_USER" -d bitnob_production \
  -c "SET statement_timeout = '30s'; COPY (
    SELECT id, country, created_at, status
    FROM users
    WHERE created_at >= CURRENT_DATE - INTERVAL '30 days'
    ORDER BY created_at DESC
    LIMIT 10000
  ) TO STDOUT WITH CSV HEADER" > output/recent_users.csv
```

## DuckDB Analysis Patterns

### Multi-source join
```bash
duckdb -c "
  CREATE TABLE ch_data AS SELECT * FROM read_csv_auto('output/clickhouse_result.csv');
  CREATE TABLE pg_data AS SELECT * FROM read_csv_auto('output/postgres_result.csv');

  COPY (
    SELECT c.*, p.country, p.signup_date
    FROM ch_data c
    LEFT JOIN pg_data p ON c.user_id = p.user_id
    ORDER BY c.amount DESC
  ) TO 'output/enriched_data.csv' (HEADER, DELIMITER ',');
"
```

### Statistical summary
```bash
duckdb -c "
  CREATE TABLE data AS SELECT * FROM read_csv_auto('output/transactions.csv');

  SELECT
    count(*) AS n,
    round(avg(amount), 2) AS mean,
    round(median(amount), 2) AS median,
    round(stddev(amount), 2) AS std_dev,
    round(quantile_cont(amount, 0.25), 2) AS p25,
    round(quantile_cont(amount, 0.75), 2) AS p75,
    round(quantile_cont(amount, 0.90), 2) AS p90,
    round(quantile_cont(amount, 0.99), 2) AS p99,
    round(min(amount), 2) AS min_val,
    round(max(amount), 2) AS max_val
  FROM data;
"
```

### Growth rate calculation
```bash
duckdb -c "
  CREATE TABLE ts AS SELECT * FROM read_csv_auto('output/monthly_revenue.csv');

  COPY (
    SELECT
      month,
      revenue,
      LAG(revenue) OVER (ORDER BY month) AS prev_month_revenue,
      revenue - LAG(revenue) OVER (ORDER BY month) AS abs_change,
      ROUND((revenue - LAG(revenue) OVER (ORDER BY month))
        / NULLIF(LAG(revenue) OVER (ORDER BY month), 0) * 100, 2) AS mom_growth_pct,
      ROUND(AVG(revenue) OVER (ORDER BY month ROWS BETWEEN 2 PRECEDING AND CURRENT ROW), 2) AS ma_3m
    FROM ts
    ORDER BY month
  ) TO 'output/revenue_growth.csv' (HEADER, DELIMITER ',');
"
```

## Web Research Patterns

### WebSearch - search the internet
Use for: market data, benchmarks, competitor info, FX rates, regulations, industry news.

```
WebSearch("Nigeria cross-border payment market size 2025")
WebSearch("BTC NGN exchange rate today")
WebSearch("fintech payment success rate industry benchmark")
WebSearch("CBN cryptocurrency regulation Nigeria 2026")
```

Returns a list of results with titles, URLs, and snippets. Pick the most relevant and fetch full content.

### WebFetch - pull content from a URL
Use for: extracting detailed data from a specific page found via search.

```
WebFetch("https://example.com/report/cross-border-payments-2025")
```

Returns the page content as text. Extract the specific data points you need.

### When to use web tools
- **Contextualizing internal data** - "Our volume grew 22%, but the market grew 15%"
- **Benchmarking** - "Industry average churn is X%, ours is Y%"
- **FX rates** - Current or historical rates not in our exchange_rates tables
- **Regulatory context** - New rules that affect business metrics
- **Competitor research** - Pricing, features, market positioning

### Web research quality rules
- Always cite sources with URLs
- Note publication dates
- Cross-reference across multiple sources
- Distinguish facts from estimates from opinions
- Never present web data as internal data

## File Conventions

| Type | Location | Format | Example |
|------|----------|--------|---------|
| Query results | `output/` | CSV | `output/monthly_revenue.csv` |
| Analysis results | `output/` | CSV | `output/revenue_growth.csv` |
| Reports | `reports/` | Markdown | `reports/2024-01-15_weekly_revenue.md` |
| Schemas | `memory/schemas/` | JSON | `memory/schemas/warehouse.transactions.json` |
| Saved queries | `memory/queries/` | JSON | `memory/queries/monthly_revenue.json` |
| Execution logs | `memory/executions/` | JSON | `memory/executions/2024-01-15_revenue_report.json` |
