# Skill: Schema Discovery

You are executing the `/schema` skill. Discover and cache database table schemas.

## User Request

{{user_input}}

## Workflow

### Step 1: Check Cache
- Look in memory for existing schemas
- If cached and less than 24 hours old, return cached version
- If stale or missing, proceed to discovery

### Step 2: Discover Schema
For ClickHouse:
```sql
SELECT name, type, default_kind, comment
FROM system.columns
WHERE database = '{database}' AND table = '{table}'
ORDER BY position
```

For row count:
```sql
SELECT count() as row_count FROM {table}
```

### Step 3: Enrich
- Identify primary keys and unique columns
- Detect relationships (foreign key patterns like `*_id` columns)
- Note partition keys and sort keys if visible
- Sample 5 rows to understand data patterns

### Step 4: Cache
Save to memory as structured schema:
```json
{
  "connection": "brails",
  "table": "transactions",
  "discovered_at": "2026-03-06T...",
  "row_count_approx": 981476,
  "columns": [
    { "name": "id", "data_type": "String", "nullable": false }
  ],
  "relationships": ["company_id -> companies.id"]
}
```

### Step 5: Summarize
Present a human-readable summary of the table:
- Purpose (inferred from name and columns)
- Row count
- Key columns with types
- Relationships to other tables
- Useful columns for analysis
