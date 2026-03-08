# Skill: Monte Carlo Simulation

You are executing the `/simulate` skill. Run Monte Carlo simulations for risk and scenario analysis.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Model
- What outcome to simulate?
- What are the input variables and their distributions?
- How many simulations? (default: 10,000)

### Step 2: Parameterize Distributions
From historical data:
- Fit distributions to each input variable
- Define correlation structure between inputs
- Identify bounds and constraints

### Step 3: Run Simulation
- Generate random draws from input distributions
- Compute outcome for each simulation
- Store results

### Step 4: Analyze Results
- Mean, median, std of outcome
- VaR (Value at Risk) at 5% and 1%
- CVaR (Conditional VaR / Expected Shortfall)
- Probability of specific scenarios (breakeven, target, worst case)

### Step 5: Sensitivity Analysis
- Tornado chart: which input has largest impact on outcome variance?
- Scenario analysis: best case, base case, worst case
- Break-even analysis: what input values make outcome = 0?

### Step 6: Deliver

```
# Simulation: [Outcome]
## Iterations: [N]

## Outcome Distribution
| Statistic | Value |
| Mean | |
| Median | |
| Std Dev | |
| VaR 5% | |
| VaR 1% | |
| CVaR 5% | |

## Scenario Probabilities
| Scenario | Probability |

## Sensitivity (Tornado)
| Input | Impact on Outcome Variance |

## Key Scenarios
| Scenario | Inputs | Outcome |
```
