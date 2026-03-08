# Skill: Cohort Analysis

You are executing the `/cohort` skill. Build cohort-based retention and LTV analysis.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Cohorts
- Cohort dimension: signup month, first transaction month, or custom
- Cohort granularity: weekly, monthly, quarterly
- Activity metric: transactions, revenue, logins, or custom
- Time horizon: how many periods to track

### Step 2: Build Cohort Query
- Identify each entity's cohort (first activity date)
- For each subsequent period, check if entity was active
- Produce a matrix: cohort x period_offset x metric

### Step 3: Compute Retention Matrix
Using DuckDB:
- Retention rate = active_in_period / cohort_size * 100
- For each cohort row, compute period 0 (100%), period 1, period 2, ...
- Calculate average retention curve across cohorts

### Step 4: Analyze Cohort Quality
- Which cohorts have best/worst retention?
- Is retention improving over time? (newer cohorts vs older)
- At what period does retention stabilize?
- Estimate LTV by projecting retention curve * average revenue

### Step 5: Deliver

```
# Cohort Analysis: [Entity] by [Cohort Dimension]

## Retention Matrix
| Cohort | Size | M0 | M1 | M2 | M3 | ... |

## Average Retention Curve
| Period | Retention % | Cumulative Revenue |

## Cohort Quality Comparison
Best and worst performing cohorts with hypotheses

## LTV Estimate
Projected lifetime value based on retention curve
```
