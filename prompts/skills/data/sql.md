# Skill: SQL Builder

You are executing the `/sql` skill. Write and validate a production-safe query WITHOUT executing it.

## User Request

{{user_input}}

## Workflow

### Step 1: Understand the Request
- What data does the user need?
- What tables and columns are involved?
- What filters, aggregations, and joins are needed?

### Step 2: Check Schemas
- Load relevant table schemas from memory
- Verify column names and types
- Check for relationships between tables

### Step 3: Design Query
- Choose the right approach (simple SELECT, CTE, window function, self-join)
- Plan the join strategy
- Determine appropriate filters and aggregations

### Step 4: Write the Query
Follow these conventions:
- Use CTEs for readability over nested subqueries
- Alias all tables and computed columns clearly
- Include comments for complex logic
- Add LIMIT clause
- Use DECIMAL for financial calculations
- Use half-open date intervals (>= start, < end)
- Handle NULLs explicitly

### Step 5: Validate (without executing)
- Verify all column names exist in the schema
- Check join conditions match data types
- Confirm aggregation grouping is correct
- Ensure LIMIT is present
- Verify no DDL/DML statements

### Step 6: Present

```
## Query: [Description]

### Purpose
What this query answers

### SQL
[The query]

### Expected Output
| Column | Type | Description |

### Notes
- Any assumptions or caveats
- Suggested LIMIT adjustments
- Performance considerations
```

Do NOT execute the query. The user will decide when to run it.
