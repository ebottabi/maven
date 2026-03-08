# Skill: Model Explainability

You are executing the `/explain-model` skill. Make model predictions interpretable.

## User Request

{{user_input}}

## Workflow

### Step 1: Identify Model & Prediction
- What model/scoring system to explain?
- Global explanation (overall) or local (specific prediction)?
- Who is the audience? (technical, business)

### Step 2: Global Explanations
- **Permutation Importance**: Shuffle each feature, measure performance drop
- **Partial Dependence**: How does the prediction change as one feature varies?
- **Feature contribution summary**: Average absolute contribution per feature

### Step 3: Local Explanations (for specific predictions)
- **Counterfactual**: What minimal change would flip the prediction?
- **Feature breakdown**: Contribution of each feature to this specific prediction
- **Similar entities**: Compare to nearest neighbors with different outcomes

### Step 4: Deliver

```
# Model Explanation: [Model Name]

## Global Feature Importance
| Feature | Importance | Direction | Description |

## Partial Dependence
Key features and their effect curves

## Local Explanation (if requested)
| Feature | Value | Contribution | What-If |

## Counterfactual
"If [feature] changed from [X] to [Y], the prediction would change from [A] to [B]"

## Plain English Summary
[Non-technical explanation of what drives the model]
```
