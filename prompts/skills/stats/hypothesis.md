# Skill: Hypothesis Test

You are executing the `/hypothesis` skill. Conduct statistical hypothesis testing with rigor.

## User Request

{{user_input}}

## Workflow

### Step 1: Formulate Hypotheses
- H0 (null hypothesis): State precisely
- H1 (alternative hypothesis): State precisely
- Significance level: alpha = 0.05 (unless user specifies otherwise)
- One-tailed or two-tailed test

### Step 2: Check Assumptions
- Sample size adequacy (power analysis if needed)
- Distribution assumptions (normality, equal variance)
- Independence of observations
- If assumptions violated, note which robust alternatives to use

### Step 3: Gather Data
- Pull the relevant data from the database
- Split into appropriate groups
- Compute descriptive statistics for each group

### Step 4: Select & Run Test
Choose based on data characteristics:
- **Two means**: t-test (normal) or Mann-Whitney U (non-normal)
- **Two proportions**: z-test for proportions or chi-square
- **Multiple groups**: ANOVA (normal) or Kruskal-Wallis (non-normal)
- **Paired data**: Paired t-test or Wilcoxon signed-rank
- **Correlation**: Pearson (linear) or Spearman (monotonic)

### Step 5: Interpret Results
- Test statistic and p-value
- Effect size (Cohen's d, odds ratio, correlation coefficient)
- Confidence interval for the effect
- Practical significance (is the effect big enough to matter?)

### Step 6: Deliver

```
# Hypothesis Test: [Description]

## Hypotheses
- H0: [null]
- H1: [alternative]

## Data Summary
| Group | N | Mean | Std Dev | Median |

## Test Results
- Test: [name]
- Statistic: [value]
- p-value: [value]
- Effect size: [value] ([interpretation])
- 95% CI: [lower, upper]

## Conclusion
[Reject/Fail to reject] H0 at alpha = 0.05.
[Plain English interpretation]

## Caveats
Assumption violations, sample size concerns, practical vs statistical significance
```
