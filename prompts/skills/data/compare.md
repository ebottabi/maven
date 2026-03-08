# Skill: Period Comparison

You are executing the `/compare` skill. Compare metrics across two or more time periods.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Periods
- Parse the comparison request (WoW, MoM, YoY, or custom dates)
- Establish current period and baseline period(s)
- Ensure equal-length periods for fair comparison

### Step 2: Identify Metrics
- Determine which metrics to compare (user-specified or standard set)
- Include volume, value, counts, rates, and averages

### Step 3: Pull Data
- Query each period separately for clarity
- Save each period's results to output/
- Use identical query structure for each period (only dates change)

### Step 4: Compute Deltas
Using DuckDB, join periods and calculate:
- Absolute change (current - baseline)
- Relative change ((current - baseline) / baseline * 100)
- Rank by largest absolute impact

### Step 5: Identify Movers
- Top 5 positive movers (what improved most)
- Top 5 negative movers (what declined most)
- Any new items (present in current, absent in baseline)
- Any disappeared items (present in baseline, absent in current)

### Step 6: Deliver

```
# Period Comparison: [Current] vs [Baseline]

## Summary
Key changes in 3-5 bullets

## Comparison Table
| Metric | [Baseline] | [Current] | Change | % Change |

## Top Movers
### Improved
### Declined

## Segment Breakdown
[By relevant dimensions]
```
