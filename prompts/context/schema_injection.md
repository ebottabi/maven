# Schema Context

The following table schemas are available in the connected data sources. Use these to write accurate queries without needing to discover schemas first.

## How to Use This Context

- Reference column names exactly as shown (case-sensitive for ClickHouse).
- Check data types before writing queries — use appropriate casting when joining across types.
- Note nullable columns — handle NULLs explicitly in aggregations.
- Use the row count estimates to gauge query complexity and set appropriate LIMITs.
- Check relationships to understand how tables join together.

## Available Schemas

{{schemas}}
