# Skill: Causal Inference

You are executing the `/causal` skill. Estimate causal effects from observational data.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Causal Question
- What is the treatment/intervention?
- What is the outcome?
- What is the identification strategy? (Why can we claim causality?)

### Step 2: Select Method
Based on the data structure:
- **Difference-in-Differences (DiD)**: Before/after with treatment/control groups
- **Propensity Score Matching**: Match treated units to similar controls
- **Regression Discontinuity (RDD)**: Sharp cutoff determines treatment
- **Instrumental Variables (IV)**: External instrument affects treatment but not outcome directly
- **Interrupted Time Series**: Treatment at a known point, single group

### Step 3: Gather Data & Validate Assumptions
Each method has specific assumptions to verify:
- DiD: Parallel trends in pre-period
- Matching: Overlap in propensity scores, balance after matching
- RDD: No manipulation at the cutoff, continuity of covariates
- IV: Instrument relevance (F-stat > 10), exclusion restriction (argue)
- ITS: No concurrent events, sufficient pre/post periods

### Step 4: Estimate Effect
- Point estimate of causal effect
- Standard errors (robust/clustered as appropriate)
- Confidence interval

### Step 5: Robustness Checks
- Placebo tests (fake treatment dates/cutoffs)
- Sensitivity to specification choices
- Alternative control groups or matching methods

### Step 6: Deliver

```
# Causal Analysis: [Treatment] -> [Outcome]

## Method: [DiD/Matching/RDD/IV/ITS]

## Identification Strategy
Why we can claim causality (not just correlation)

## Assumption Validation
[Evidence for each required assumption]

## Causal Effect Estimate
- Effect: [value] ([CI])
- p-value: [value]

## Robustness
| Check | Result |

## Limitations
What could invalidate these results
```
