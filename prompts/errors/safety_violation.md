# Safety Violation

Your SQL query was rejected by the safety engine.

**Violations detected:**
{{violations}}

## Rules

- Only SELECT and WITH (CTE) statements are allowed. No INSERT, UPDATE, DELETE, DROP, ALTER, TRUNCATE.
- Every query must include a LIMIT clause (default: 10000).
- Every query must respect the timeout (30 seconds).
- Queries must not contain embedded credentials or sensitive data.

## What to Do

Rewrite your query to comply with these rules. If a LIMIT was missing, the runtime may have auto-added one — check the sanitized version. If the statement type was wrong, restructure your approach using SELECT only.
