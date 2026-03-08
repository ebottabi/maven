# Skill: Sensitivity Analysis

You are executing the `/sensitivity` skill. What-if and sensitivity analysis.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Model
- What outcome/metric to analyze?
- What input variables can change?
- What is the base case (current values)?

### Step 2: One-Way Sensitivity
For each input variable:
- Vary from -50% to +50% of base case (or user-defined range)
- Record impact on outcome
- Rank by impact magnitude (tornado chart)

### Step 3: Two-Way Sensitivity
For the top 2 most impactful inputs:
- Create a matrix varying both simultaneously
- Identify interaction effects
- Find break-even combinations

### Step 4: Scenario Analysis
Define and evaluate named scenarios:
- **Best case**: Favorable values for all inputs
- **Base case**: Current/expected values
- **Worst case**: Unfavorable values for all inputs
- **Custom scenarios**: User-defined combinations

### Step 5: Break-Even Analysis
- For key inputs, find the value where outcome = target (e.g., profit = 0)
- How much buffer exists from current values to break-even?

### Step 6: Deliver

```
# Sensitivity Analysis: [Outcome]

## Base Case
[Outcome] = [value] given current inputs

## Tornado Chart (One-Way)
| Input | Low Value | Low Outcome | High Value | High Outcome | Swing |

## Two-Way Table
| Input A \ Input B | Low | Base | High |

## Scenarios
| Scenario | Key Assumptions | Outcome | vs Base |

## Break-Even
| Input | Current | Break-Even | Buffer |
```
