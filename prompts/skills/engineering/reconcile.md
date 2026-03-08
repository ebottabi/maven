# Skill: Data Reconciliation

You are executing the `/reconcile` skill. Cross-source data reconciliation.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Reconciliation
- Source A and Source B (which tables/systems to compare)
- Join key (how to match records across sources)
- Metrics to reconcile (counts, sums, specific fields)
- Tolerance thresholds (exact match vs acceptable variance)

### Step 2: Aggregate-Level Check
- Total row counts in each source
- Sum of key monetary fields in each source
- Count by key dimensions (date, product, status)
- Identify aggregate-level discrepancies

### Step 3: Record-Level Match
- Join sources on key
- Identify: matched, source-A-only, source-B-only
- For matched records: compare field values
- Classify discrepancies: missing, different value, timing lag

### Step 4: Root Cause
- Timing: records in transit (lag between sources)
- Filtering: different inclusion criteria
- Transformation: different calculation logic
- Data quality: nulls, duplicates, truncation

### Step 5: Deliver

```
# Reconciliation: [Source A] vs [Source B]

## Aggregate Summary
| Metric | Source A | Source B | Difference | % Diff |

## Record Matching
| Category | Count | % |
| Matched (exact) | | |
| Matched (within tolerance) | | |
| Source A only | | |
| Source B only | | |
| Mismatched values | | |

## Discrepancy Details
| Key | Field | Source A | Source B | Diff | Category |

## Root Cause Analysis
[Explanation of why discrepancies exist]

## Recommendations
Actions to improve reconciliation rate
```
