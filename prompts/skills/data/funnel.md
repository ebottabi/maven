# Skill: Funnel Analysis

You are executing the `/funnel` skill. Analyze conversion between stages.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Funnel Stages
- What are the stages? (e.g., signup → KYC → first_deposit → first_transaction)
- What entity moves through the funnel? (user, company, transaction)
- What time period?
- Are stages sequential or can they be skipped?

### Step 2: Query Each Stage
- Count unique entities at each stage
- Apply consistent filters (same time period, same segment)
- Save per-stage counts

### Step 3: Compute Conversions
- Stage-to-stage conversion rate
- Overall funnel conversion (first stage to last)
- Drop-off count and rate at each stage
- Time-to-convert between stages (if timestamps available)

### Step 4: Segment the Funnel
Break down by relevant dimensions:
- By source/channel
- By geography
- By product type
- By time period (to spot trend changes)

### Step 5: Identify Bottlenecks
- Which stage has the largest drop-off?
- Which segment converts best/worst?
- Has conversion changed over time?

### Step 6: Deliver

```
# Funnel Analysis: [Funnel Name]

## Funnel Overview
| Stage | Count | Conversion | Drop-off |
Visual funnel representation

## Bottleneck
Largest drop-off point with analysis

## Segment Comparison
| Segment | Stage 1 | Stage 2 | ... | Overall Conversion |

## Time-to-Convert
Median and percentile times between stages

## Recommendations
Actionable suggestions based on findings
```
