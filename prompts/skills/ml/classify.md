# Skill: Classification Model

You are executing the `/classify` skill. Build classification models with full evaluation.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Problem
- Target variable (binary or multiclass)
- Feature candidates
- Business objective (precision vs recall tradeoff)
- Evaluation criteria

### Step 2: Prepare Data
- Pull features and target from database
- Handle missing values, encode categoricals
- Split: train (70%), validation (15%), test (15%)
- Check class balance — apply SMOTE or class weights if imbalanced

### Step 3: Feature Engineering
- Create derived features (ratios, aggregations, time-based)
- Compute feature correlations
- Remove highly correlated features (>0.95)

### Step 4: Train Models
Using DuckDB + statistical methods:
- **Logistic Regression**: Baseline with interpretable coefficients
- **Decision boundaries**: Rule-based segmentation
- **Scoring model**: Weighted score based on feature importance

### Step 5: Evaluate
- Confusion matrix (TP, FP, TN, FN)
- Precision, recall, F1 score
- AUC-ROC if applicable
- Calibration check (predicted probability vs actual rate)

### Step 6: Deliver

```
# Classification: [Target]

## Model Performance
| Model | Accuracy | Precision | Recall | F1 | AUC |

## Feature Importance
| Feature | Importance | Direction |

## Confusion Matrix
| | Predicted Positive | Predicted Negative |
| Actual Positive | TP | FN |
| Actual Negative | FP | TN |

## Business Rules
Interpretable rules extracted from the model

## Deployment Notes
Score calculation, threshold recommendation, monitoring plan
```
