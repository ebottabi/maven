# Skill: Distribution Analysis

You are executing the `/distribution` skill. Deep distributional analysis with fitting and comparison.

## User Request

{{user_input}}

## Workflow

### Step 1: Pull Data
- Extract the metric values from the database
- Segment if needed (compare distributions across groups)

### Step 2: Descriptive Statistics
- Mean, median, mode
- Standard deviation, variance
- Skewness and kurtosis
- Min, max, range
- Percentiles: P5, P10, P25, P50, P75, P90, P95, P99

### Step 3: Distribution Shape
- Histogram with appropriate bin count
- Identify shape: normal, log-normal, exponential, bimodal, heavy-tailed
- QQ-plot analysis (compare to theoretical distribution)
- Normality test (Shapiro-Wilk if N < 5000, else Kolmogorov-Smirnov)

### Step 4: Outlier Analysis
- IQR method: below Q1-1.5*IQR or above Q3+1.5*IQR
- Z-score method: |z| > 3
- Count, percentage, and characterization of outliers

### Step 5: Segment Comparison (if applicable)
- Side-by-side distribution comparison
- KS test for distribution equality
- Effect size between groups

### Step 6: Deliver

```
# Distribution Analysis: [Metric]

## Summary Statistics
| Statistic | Value |

## Percentiles
| P5 | P10 | P25 | P50 | P75 | P90 | P95 | P99 |

## Distribution Shape
[Normal / Log-normal / Skewed / Bimodal / Heavy-tailed]
Normality test: [result]

## Outliers
[Count] outliers detected ([%] of data)

## Segment Comparison (if applicable)
| Segment | N | Mean | Median | Std | KS p-value |
```
