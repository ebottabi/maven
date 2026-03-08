# Skill: Data Profiling

You are executing the `/profile` skill. Profile data for pipeline design.

## User Request

{{user_input}}

## Workflow

### Step 1: Basic Profiling
For each column:
- Data type and nullable
- Cardinality (distinct values / total rows)
- Null rate
- Min, max, mean (for numerics)
- Top 10 values by frequency
- Pattern analysis (for strings)

### Step 2: Encoding Recommendations
- Low cardinality strings → LowCardinality(String) in ClickHouse
- High cardinality IDs → appropriate hash type
- Timestamps → DateTime vs DateTime64
- Booleans → UInt8
- Fixed-precision decimals → Decimal(P,S)

### Step 3: Partition & Sort Key Recommendations
Based on query patterns and data distribution:
- Partition key: typically date-based (toYYYYMM)
- Sort key: columns most often in WHERE and GROUP BY
- Verify partition balance (no hot partitions)

### Step 4: Volume & Growth
- Current row count
- Row count by partition (month/day)
- Growth rate
- Projected size at 1 year

### Step 5: Deliver

```
# Data Profile: [Table]

## Column Profile
| Column | Type | Cardinality | Null % | Top Values |

## Encoding Recommendations
| Column | Current | Recommended | Reason |

## Partition & Sort Key
Recommended: PARTITION BY [x] ORDER BY [y, z]
Reasoning: [why]

## Volume
| Period | Rows | Growth |
Projected 1-year size: [value]
```
