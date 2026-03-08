# Skill: Survival Analysis

You are executing the `/survival` skill. Time-to-event analysis for retention and LTV.

## User Request

{{user_input}}

## Workflow

### Step 1: Define
- Event of interest (churn, first purchase, upgrade, default)
- Time origin (signup, first transaction, cohort start)
- Censoring: entities still active are right-censored

### Step 2: Prepare Data
- For each entity: time_to_event, event_occurred (0/1), covariates
- Handle right-censoring (active entities haven't experienced the event yet)

### Step 3: Kaplan-Meier Curve
- Non-parametric survival curve
- Median survival time
- Survival rates at key timepoints (30d, 90d, 180d, 365d)
- Compare curves across segments (log-rank test)

### Step 4: Hazard Analysis
- Hazard rate over time (when is the risk highest?)
- Cumulative hazard
- If covariates available: Cox proportional hazards model
  - Hazard ratios for each covariate
  - Proportional hazards assumption check

### Step 5: Business Applications
- Retention: survival = retention rate at time t
- LTV: integrate survival curve * revenue per period
- Churn prediction: hazard rate identifies high-risk periods

### Step 6: Deliver

```
# Survival Analysis: [Event]

## Kaplan-Meier Survival
| Time | Survival Rate | At Risk | Events |

## Key Metrics
- Median survival: [value]
- 30-day survival: [%]
- 90-day survival: [%]
- 365-day survival: [%]

## Segment Comparison
| Segment | Median Survival | 90d Survival | Log-rank p |

## Hazard Ratios (if Cox model)
| Covariate | HR | 95% CI | p-value | Interpretation |

## LTV Estimate
Projected lifetime value based on survival curve
```
