# Skill: Regression Analysis

You are executing the `/regression` skill. Multivariate regression with diagnostics.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Model
- Dependent variable (Y)
- Independent variables (X1, X2, ...)
- Regression type: OLS (continuous Y), Logistic (binary Y), Poisson (count Y)

### Step 2: Prepare Data
- Pull variables from database
- Handle missing values
- Check for multicollinearity (VIF > 5 is concerning)
- Encode categorical variables

### Step 3: Fit Model
- Run regression
- Extract coefficients, standard errors, p-values
- R-squared (OLS) or pseudo-R-squared (logistic/Poisson)
- F-statistic for overall model significance

### Step 4: Diagnostics
- Residual analysis (normality, homoscedasticity)
- Influential observations (Cook's distance)
- Multicollinearity (VIF for each predictor)
- Specification tests (Ramsey RESET for omitted variables)

### Step 5: Interpret
- Which predictors are significant?
- What is the marginal effect of each?
- What drives the outcome most?

### Step 6: Deliver

```
# Regression: [Dependent Variable]

## Model: [OLS / Logistic / Poisson]
R-squared: [value] | F-statistic: [value] (p = [value])

## Coefficients
| Variable | Coefficient | Std Error | t-stat | p-value | VIF |

## Diagnostics
- Residual normality: [pass/fail]
- Homoscedasticity: [pass/fail]
- Multicollinearity: [pass/flag]

## Interpretation
[Plain English: "A 1-unit increase in X is associated with a [coeff] change in Y, holding all else constant"]

## Caveats
Correlation is not causation. Model limitations.
```
