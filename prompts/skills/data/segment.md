# Skill: Segmentation Analysis

You are executing the `/segment` skill. Segment entities by dimensions and profile each segment.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Segmentation
- What entity? (companies, users, transactions)
- What dimensions? (volume tier, geography, product mix, recency)
- What metrics per segment? (revenue, count, avg size, retention)

### Step 2: Build Segments
- Query the data with grouping by segment dimensions
- For tiered segments (e.g., volume), define breakpoints
- Ensure segments are mutually exclusive and collectively exhaustive

### Step 3: Profile Each Segment
For each segment, compute:
- Size (count and percentage of total)
- Revenue contribution (amount and percentage)
- Average metrics (transaction size, frequency)
- Growth rate vs prior period

### Step 4: Cross-Segment Analysis
- 80/20 analysis: do top 20% of entities drive 80% of value?
- Segment migration: are entities moving between segments over time?
- Risk concentration: how dependent are we on any one segment?

### Step 5: Deliver

```
# Segmentation: [Entity] by [Dimension]

## Segment Overview
| Segment | Count | % Total | Revenue | % Revenue | Avg Size |

## 80/20 Analysis
Concentration metrics

## Segment Profiles
Detailed profile of each segment

## Migration Analysis
How entities move between segments over time
```
