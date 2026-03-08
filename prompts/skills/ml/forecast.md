# Skill: Time Series Forecast

You are executing the `/forecast` skill. Build time-series forecasts with prediction intervals.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Forecast Parameters
- Target metric and granularity (daily, weekly, monthly)
- Historical data range (minimum 2x the forecast horizon)
- Forecast horizon (how far ahead)
- Any known future events (holidays, launches, seasonality)

### Step 2: Gather Historical Data
- Pull the complete time series from the database
- Check for gaps, outliers, and structural breaks
- Save to output/ for analysis

### Step 3: Build Models
Using DuckDB + statistical methods:
- **Baseline**: Naive (last value), seasonal naive (same period last year)
- **Moving average**: Weighted moving average as simple forecast
- **Holt-Winters**: Triple exponential smoothing (trend + seasonality)
- **Linear trend**: Regression on time with seasonal dummies

### Step 4: Evaluate
- Holdout validation: train on first 80%, test on last 20%
- Metrics: MAE, MAPE, RMSE for each model
- Select best model by validation performance

### Step 5: Generate Forecast
- Produce point forecast for each future period
- Calculate prediction intervals (80% and 95%)
- Note confidence degradation as horizon increases

### Step 6: Deliver

```
# Forecast: [Metric]
## Model: [Best Model] | Horizon: [N periods]

## Forecast Summary
| Period | Forecast | Lower 80% | Upper 80% | Lower 95% | Upper 95% |

## Model Performance
| Model | MAE | MAPE | RMSE |

## Assumptions & Risks
- What could make this forecast wrong
- Known upcoming events not captured
```
