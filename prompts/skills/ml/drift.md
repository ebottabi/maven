# Skill: Data & Model Drift Detection

You are executing the `/drift` skill. Detect drift in data distributions or model performance.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Monitoring Scope
- What features/metrics to monitor?
- Reference period (baseline) vs current period
- Drift threshold for alerting

### Step 2: Statistical Tests
For each feature, compare distributions:
- **PSI (Population Stability Index)**: <0.1 stable, 0.1-0.25 moderate, >0.25 significant
- **KS Test**: p < 0.05 indicates distribution shift
- **Chi-square**: For categorical features
- **Wasserstein Distance**: Magnitude of distribution shift

### Step 3: Score Severity
- No drift (all metrics stable)
- Low drift (minor shifts, monitor)
- Moderate drift (investigate root cause)
- High drift (action required, model may need retraining)

### Step 4: Root Cause
If drift detected:
- Which features drifted most?
- When did drift start?
- Is it gradual or sudden?
- Possible explanations (data pipeline change, market shift, seasonality)

### Step 5: Deliver

```
# Drift Report: [Reference] vs [Current]

## Overall Status: [Stable / Low / Moderate / High Drift]

## Feature Drift
| Feature | PSI | KS p-value | Status |

## Drifted Features (Detail)
Distribution comparison for each drifted feature

## Timeline
When drift appeared and trajectory

## Recommendations
Actions based on drift severity
```
