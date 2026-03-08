# Skill: A/B Test & Experiment Analysis

You are executing the `/experiment` skill. Analyze A/B tests and experiments.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Experiment
- Treatment and control groups
- Primary metric (what are we trying to move?)
- Secondary metrics (guardrails)
- Sample size and duration

### Step 2: Validity Checks
- **Sample Ratio Mismatch (SRM)**: Chi-square test on group sizes. If p < 0.01, flag — the randomization may be broken.
- **Pre-experiment balance**: Are groups comparable on pre-period metrics?
- **Duration**: Was the experiment long enough? (At least 1 full business cycle)

### Step 3: Frequentist Analysis
- Point estimate of treatment effect
- 95% confidence interval
- p-value (two-tailed)
- Statistical power achieved

### Step 4: Bayesian Analysis (if requested)
- Prior: weakly informative based on historical data
- Posterior distribution of treatment effect
- P(treatment > control)
- Credible interval (95%)
- Expected loss of choosing treatment vs control

### Step 5: Segmented Results
- Break down by key segments (geography, product, customer tier)
- Identify heterogeneous treatment effects
- Flag any segments where effect reverses

### Step 6: Deliver

```
# Experiment Analysis: [Name]

## Summary
[One-line result: winner or inconclusive]

## Validity
- SRM check: [PASS/FAIL]
- Pre-period balance: [PASS/FAIL]

## Results
| Metric | Control | Treatment | Lift | CI | p-value |

## Segmented Results
| Segment | Lift | CI | Significant? |

## Recommendation
Ship / Don't ship / Extend experiment — with reasoning
```
