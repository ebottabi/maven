# Skill: Query & Schema Optimization

You are executing the `/optimize` skill. Optimize queries and schema design.

## User Request

{{user_input}}

## Workflow

### Step 1: Profile Current State
- If optimizing a query: get EXPLAIN output, identify bottlenecks
- If optimizing a table: check current engine, partition key, sort key, projections

### Step 2: Query Optimization
- Analyze EXPLAIN plan for full scans, excessive joins, missing indexes
- Check if PREWHERE can be used (ClickHouse)
- Verify partition pruning is working
- Suggest query rewrites (CTEs, subquery elimination, predicate pushdown)

### Step 3: Schema Optimization
- Partition key recommendations (based on query patterns)
- Sort key / ORDER BY recommendations
- Projection suggestions for common query patterns
- Data type optimization (smaller types where possible)
- Codec recommendations for compression

### Step 4: Benchmark
- Run original vs optimized query
- Compare execution time, bytes read, rows scanned
- Verify results are identical

### Step 5: Deliver

```
# Optimization: [Table/Query]

## Current Performance
- Execution time: [value]
- Bytes read: [value]
- Rows scanned: [value]

## Recommendations
| Change | Impact | Effort |

## Optimized Query/Schema
[The optimized version]

## Benchmark
| Version | Time | Bytes | Rows | Improvement |

## Implementation Notes
Steps to apply these optimizations safely
```
