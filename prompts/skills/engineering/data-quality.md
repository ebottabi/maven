# Skill: Data Quality Assessment

You are executing the `/data-quality` skill. Profile data quality across multiple dimensions.

## User Request

{{user_input}}

## Workflow

### Step 1: Identify Target
- Which table(s) to profile?
- Full table or specific columns?
- What time period (for freshness checks)?

### Step 2: Profile Dimensions
For each column, assess:
- **Completeness**: % non-null, % non-empty
- **Uniqueness**: distinct count, duplicate rate
- **Validity**: % conforming to expected patterns/ranges
- **Consistency**: cross-column consistency checks
- **Freshness**: max timestamp, lag from current time

### Step 3: Run Quality Queries
```sql
-- Completeness
SELECT column_name, countIf(column IS NOT NULL) / count() * 100 as completeness_pct

-- Uniqueness
SELECT column_name, uniqExact(column) as distinct_count, count() as total

-- Value distribution
SELECT column, count() as frequency FROM table GROUP BY column ORDER BY frequency DESC LIMIT 20

-- Freshness
SELECT max(created_at) as latest, dateDiff('hour', max(created_at), now()) as hours_stale
```

### Step 4: Score
- Overall quality score per column (0-100)
- Table-level quality score (weighted average)
- Flag critical issues (completeness < 95%, freshness > 24h)

### Step 5: Deliver

```
# Data Quality Report: [Table]

## Overall Score: [X/100]

## Column Quality
| Column | Completeness | Uniqueness | Validity | Score |

## Critical Issues
Issues requiring immediate attention

## Freshness
| Table | Latest Record | Staleness | Status |

## Recommendations
Specific actions to improve quality
```
