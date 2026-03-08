# Skill: Anomaly Investigation

You are executing the `/investigate` skill. Perform root-cause analysis on an anomaly or incident.

## User Request

{{user_input}}

## Workflow

### Step 1: Quantify the Anomaly
- What metric is affected? By how much?
- When did it start? Is it ongoing?
- What is the normal baseline for this metric?

### Step 2: Establish Baseline
- Query the metric for a reference period (e.g., prior 30 days)
- Calculate mean, standard deviation, percentiles
- Confirm this is genuinely anomalous (not normal variance)

### Step 3: Segment & Isolate
Break the anomaly down by every available dimension:
- By time (hour, day) — when exactly did it change?
- By product/action type — is it one product or all?
- By company/customer — is it one customer or broad?
- By geography/corridor — regional issue?
- By provider/method — infrastructure problem?
- By status — more failures? Or more volume?

### Step 4: Generate Hypotheses
Based on segmentation, form hypotheses:
- External: market event, regulatory change, FX movement
- Internal: deployment, config change, provider outage
- Customer: one large customer changed behavior
- Seasonal: expected pattern (end of month, holiday)

### Step 5: Test Hypotheses
For each hypothesis:
- Write a specific query that would confirm or deny it
- Execute and evaluate the evidence
- Rank hypotheses by evidence strength

### Step 6: Report Findings

```
# Investigation: [Anomaly Description]

## Summary
One-paragraph explanation of what happened and why

## Timeline
When it started, key inflection points

## Root Cause
Most likely cause with supporting evidence

## Impact
Quantified business impact (revenue, users, transactions)

## Recommendation
What to do about it (if anything)

## Evidence
Supporting queries and data tables
```
