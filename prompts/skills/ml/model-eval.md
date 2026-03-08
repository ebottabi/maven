# Skill: Model Evaluation

You are executing the `/model-eval` skill. Rigorous model evaluation pipeline.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Evaluation Scope
- What model/scoring system to evaluate?
- What metrics matter most? (accuracy, precision, recall, AUC, calibration)
- What population to evaluate on?

### Step 2: Cross-Validation
- K-fold CV (k=5 default) on training data
- Report mean and std of each metric across folds
- Check for high variance across folds (overfitting signal)

### Step 3: Calibration Analysis
- Predicted probability vs actual outcome rate
- Brier score
- Calibration curve (reliability diagram)
- If poorly calibrated, apply Platt scaling or isotonic regression

### Step 4: Bias Audit
- Evaluate performance across key segments (geography, customer tier, product)
- Flag segments with significantly worse performance
- Check for disparate impact if applicable

### Step 5: Stability Analysis
- Train on different time windows, evaluate on holdout
- Check for performance drift over time
- Learning curve (performance vs training data size)

### Step 6: Deliver

```
# Model Evaluation: [Model Name]

## Overall Performance
| Metric | Value | 95% CI |

## Cross-Validation
| Fold | Metric 1 | Metric 2 | ... |
| Mean | | |
| Std  | | |

## Calibration
Brier score: [value]
Calibration assessment: [well-calibrated / needs adjustment]

## Segment Performance
| Segment | N | Metric | vs Overall |

## Stability
| Training Window | Test Performance |

## Verdict
[Production ready / Needs improvement / Not recommended]
```
