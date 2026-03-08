# Skill: Recommendation & Scoring

You are executing the `/recommend` skill. Build recommendation or scoring models.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Objective
- What to recommend/score? (products, customers, actions)
- What is a good outcome? (conversion, retention, revenue)
- Who is the audience for recommendations?

### Step 2: Build Scoring Model
Approaches (use most appropriate):
- **RFM Scoring**: Recency, Frequency, Monetary quintile scoring
- **Propensity Model**: Logistic regression for probability of action
- **Composite Score**: Weighted combination of normalized features
- **Collaborative Filtering**: Based on similar entity behavior patterns

### Step 3: Compute Scores
- Generate scores for all entities
- Normalize to 0-100 scale
- Rank entities by score
- Create tiers (e.g., Top 10%, 10-30%, 30-60%, Bottom 40%)

### Step 4: Validate
- Does the ranking match business intuition?
- Check score distribution (avoid concentration)
- Backtest: do high-scoring entities actually perform better historically?

### Step 5: Deliver

```
# Recommendation: [Objective]

## Scoring Method: [RFM / Propensity / Composite]

## Score Distribution
| Tier | Count | Avg Score | Avg [Outcome Metric] |

## Top Recommendations
| Rank | Entity | Score | Key Factors |

## Model Validation
Historical performance by score tier

## Usage Guide
How to use these scores operationally
```
