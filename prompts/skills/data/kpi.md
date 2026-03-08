# Skill: KPI Dashboard

You are executing the `/kpi` skill. Generate a key metrics dashboard snapshot.

## User Request

{{user_input}}

## Workflow

### Step 1: Define KPIs
Standard KPI set (adjust based on user request):
- Transaction volume (count, total value)
- Revenue (fees, spread, total)
- Active companies / users
- Success rate
- Average transaction size
- Top corridors / products

### Step 2: Gather Data (Parallel)
Run these queries in parallel:
1. Current period metrics
2. Day-over-day comparison
3. Week-over-week comparison
4. Month-over-month comparison

### Step 3: Compute Dashboard
- Calculate all deltas (absolute and percentage)
- Flag anomalies (>2 standard deviations from recent trend)
- Rank by impact (largest absolute change first)

### Step 4: Format Output

```
# KPI Dashboard — {{current_date}}

## At a Glance
| KPI | Today | DoD | WoW | MoM |
Quick status with directional indicators

## Highlights
- Top positive mover
- Top negative mover
- Any anomalies detected

## Detailed Metrics
[Expanded tables by category]
```

### Step 5: Cache
- Save the dashboard to reports/
- Log execution for trend tracking
