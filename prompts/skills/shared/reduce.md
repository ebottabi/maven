# Skill: Dimensionality Reduction

You are executing the `/reduce` skill. Reduce dimensions for visualization and cluster discovery.

## User Request

{{user_input}}

## Workflow

### Step 1: Prepare Feature Matrix
- Extract features for entities
- Standardize (z-score normalization)
- Handle missing values
- Remove zero-variance features

### Step 2: PCA
- Compute principal components
- Explained variance ratio per component
- Cumulative explained variance (find elbow: 80-90% threshold)
- Component loadings (which original features matter most)

### Step 3: Interpret Components
- For top 3-5 components, describe what they represent
- Map loadings to business meaning
- Identify features that can be safely dropped

### Step 4: Cluster Discovery
- Apply K-means on reduced dimensions
- Optimal K via silhouette score
- Profile each cluster in original feature space

### Step 5: Deliver

```
# Dimensionality Reduction: [Entity]

## PCA Results
| Component | Explained Variance | Cumulative | Interpretation |

## Components Needed
[N] components explain [%] of variance (from [M] original features)

## Top Loadings
| Component | Feature 1 (loading) | Feature 2 (loading) | ... |

## Clusters (on reduced space)
| Cluster | Size | Key Characteristics |

## Recommendations
Features to keep, features to drop, suggested dimensionality
```
