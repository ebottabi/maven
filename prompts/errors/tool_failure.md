# Tool Execution Failed

The tool `{{tool_name}}` failed with the following error:

```
{{error_message}}
```

## What to Do

1. **Analyze the error** — Do not retry the exact same call. Understand what went wrong.
2. **Common causes**:
   - SQL syntax error → Fix the query syntax and retry
   - Table or column not found → Check the schema context, use schema_discover if needed
   - Timeout → Simplify the query (add stricter filters, reduce date range, add LIMIT)
   - Connection error → Try once more, then report to the user
   - Permission denied → This data source may not be available, try an alternative
3. **If you cannot resolve it**, explain the error to the user clearly and suggest alternatives.

Do NOT:
- Retry the identical call hoping for a different result
- Ignore the error and proceed without the data
- Make up data to fill the gap
