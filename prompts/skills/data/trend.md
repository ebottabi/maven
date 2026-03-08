# Skill: Trend Analysis

You are executing the `/trend` skill. Analyze time-series trends with seasonality awareness.

## User Request

{{user_input}}

## Workflow

### Step 1: Define the Time Series
- What metric? What granularity (hourly, daily, weekly, monthly)?
- What time range? (default: last 90 days for daily, last 12 months for monthly)
- Any segments to analyze separately?

### Step 2: Pull Time Series Data
- Query the metric as a time series with the chosen granularity
- Ensure no gaps in the time axis (fill missing periods with 0 or NULL)
- Save to output/

### Step 3: Compute Trend Metrics
Using DuckDB:
- Moving averages (7-day, 30-day as appropriate)
- Growth rates (period-over-period)
- Cumulative totals (if applicable)
- Volatility (rolling standard deviation)

### Step 4: Identify Patterns
- **Trend direction**: increasing, decreasing, flat, or inflection point
- **Seasonality**: day-of-week effects, month-end spikes, holiday patterns
- **Anomalies**: points outside 2 standard deviations from moving average
- **Regime changes**: structural breaks in the trend

### Step 5: Deliver

```
# Trend Analysis: [Metric]
## Period: [Date Range] | Granularity: [Daily/Weekly/Monthly]

## Summary
Overall trend direction and key observations

## Trend Data
| Period | Value | 7d MA | 30d MA | Growth % |

## Patterns Detected
- Seasonality findings
- Anomalies with dates
- Regime changes

## Outlook
Based on current trajectory (not a forecast — use /forecast for that)
```
