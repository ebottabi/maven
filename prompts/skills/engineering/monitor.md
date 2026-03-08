# Skill: Pipeline Health Monitor

You are executing the `/monitor` skill. Check pipeline health and freshness.

## User Request

{{user_input}}

## Workflow

### Step 1: Freshness Check
For each monitored table:
- Latest record timestamp
- Staleness (hours since last record)
- Expected freshness SLA
- Status: OK / WARNING / CRITICAL

### Step 2: Volume Check
- Row count for current period vs previous period
- Percentage change
- Flag significant deviations (>20% change)

### Step 3: Distribution Check
- Key metric distributions: current vs baseline
- PSI score for critical columns
- Flag drifted distributions

### Step 4: Schema Check
- Compare current schema to cached schema
- Flag new columns, removed columns, type changes

### Step 5: Deliver

```
# Pipeline Health: {{current_date}}

## Status: [ALL OK / WARNINGS / CRITICAL]

## Freshness
| Table | Latest Record | Staleness | SLA | Status |

## Volume
| Table | Current Period | Previous | Change % | Status |

## Distribution Drift
| Table | Column | PSI | Status |

## Schema Changes
| Table | Change Type | Details |

## Actions Required
[List of items needing attention]
```
