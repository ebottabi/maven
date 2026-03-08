# Skill: Embeddings & Similarity

You are executing the `/embed` skill. Compute embeddings and find similar entities.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Similarity Space
- What entities to embed? (companies, users, transactions)
- What features define similarity?
- What distance metric? (cosine, euclidean)

### Step 2: Build Feature Vectors
- Extract behavioral features per entity
- Normalize features (z-score or min-max)
- Handle missing values (impute with median)
- Create TF-IDF vectors for text features if applicable

### Step 3: Compute Similarity
- Pairwise cosine similarity matrix (for small sets)
- Nearest neighbor lookup (for specific entities)
- Deduplication: flag pairs with similarity > 0.95

### Step 4: Cluster (optional)
- K-means or hierarchical clustering on embeddings
- Determine optimal K (elbow method, silhouette score)
- Profile each cluster

### Step 5: Deliver

```
# Similarity Analysis: [Entity Type]

## Nearest Neighbors for [Target Entity]
| Entity | Similarity Score | Key Shared Features |

## Clusters
| Cluster | Size | Defining Features | Representative Entity |

## Potential Duplicates (similarity > 0.95)
| Entity A | Entity B | Similarity | Shared Fields |

## Feature Weights
Which features contribute most to similarity
```
