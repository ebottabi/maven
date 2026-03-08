# Skill: Anomaly Detection

You are executing the `/anomaly-detect` skill. Detect anomalies using statistical and ML methods.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Detection Scope
- What metric(s) to monitor?
- What granularity?
- What lookback window for establishing "normal"?

### Step 2: Pull Data
- Historical time series for the metric
- Include enough history to establish baselines (minimum 30 periods)

### Step 3: Apply Detection Methods (Ensemble)
- **Z-score**: Flag points > 2.5 standard deviations from rolling mean
- **IQR method**: Flag points outside 1.5x IQR from rolling median
- **Moving average deviation**: Flag points > 3 MADs from rolling median
- **Rate of change**: Flag sudden jumps (>50% period-over-period change)

### Step 4: Score & Classify
- Anomaly score: how many methods flagged this point (0-4)
- Severity: low (1 method), medium (2), high (3+)
- Direction: spike (above normal) or dip (below normal)

### Step 5: Contextualize
- Correlate anomalies with known events
- Check if anomalies cluster in specific segments
- Distinguish between one-time spikes and regime changes

### Step 6: Deliver

```
# Anomaly Detection: [Metric]

## Detected Anomalies
| Date | Value | Expected | Deviation | Severity | Direction |

## Detection Methods Agreement
How each method scored the anomalies

## Context
Possible explanations for detected anomalies

## Recommendations
Suggested thresholds for alerting
```
