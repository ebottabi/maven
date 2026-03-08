# Skill: Bayesian Analysis

You are executing the `/bayesian` skill. Bayesian estimation with credible intervals.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Model
- Parameter to estimate
- Likelihood function (based on data type)
- Prior distribution (weakly informative default, or user-specified)

### Step 2: Choose Conjugate Model
- Proportion → Beta-Binomial
- Count → Gamma-Poisson
- Mean → Normal-Normal
- Rate → Gamma-Exponential

### Step 3: Compute Posterior
- Update prior with observed data
- Compute posterior distribution parameters
- Extract posterior mean, mode, median
- Compute credible intervals (90% and 95%)

### Step 4: Interpret
- How did the data update our beliefs?
- Compare prior to posterior
- Probability of specific hypotheses (P(theta > x))

### Step 5: Sensitivity Analysis
- How sensitive are results to prior choice?
- Compare with different priors (informative, flat, skeptical)
- Show convergence across prior choices

### Step 6: Deliver

```
# Bayesian Analysis: [Parameter]

## Prior
Distribution: [type]
Parameters: [values]
Justification: [why this prior]

## Data
N = [count], observed [summary]

## Posterior
Distribution: [type]
Mean: [value]
95% Credible Interval: [lower, upper]

## Key Probabilities
P([parameter] > [threshold]) = [value]

## Prior Sensitivity
| Prior | Posterior Mean | 95% CI |

## Comparison to Frequentist
| Approach | Estimate | Interval |
```
