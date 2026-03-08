# Skill: Feature Engineering

You are executing the `/feature-eng` skill. Automated feature engineering with importance ranking.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Context
- What is the target/objective?
- What entity are features built for? (user, company, transaction)
- What raw data is available?

### Step 2: Generate Features
Categories of features to create:
- **Recency**: Days since last activity, last transaction, last login
- **Frequency**: Count of events in 7d, 30d, 90d windows
- **Monetary**: Sum, avg, max, min of values in windows
- **Behavioral**: Product mix ratios, channel preferences, time-of-day patterns
- **Temporal**: Day of week, month, quarter, is_weekend, is_month_end
- **Lag features**: Value at t-1, t-7, t-30
- **Rolling**: Rolling mean, std, min, max over windows
- **Interactions**: Key feature ratios and products
- **Change**: Period-over-period deltas and growth rates

### Step 3: Compute
- Build all features using SQL/DuckDB
- Handle nulls (impute or flag)
- Save feature matrix to output/

### Step 4: Rank by Importance
- Correlation with target
- Mutual information score
- Variance and cardinality checks
- Remove zero-variance and near-constant features

### Step 5: Deliver

```
# Feature Engineering: [Entity] for [Objective]

## Generated Features: [N total]

## Top Features by Importance
| Rank | Feature | Type | Importance | Correlation |

## Feature Descriptions
Detailed description of each generated feature

## Feature Matrix
Saved to output/[filename].csv ([rows] x [cols])

## Recommendations
Which features to use, which to drop, what's missing
```
