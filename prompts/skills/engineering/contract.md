# Skill: Data Contract

You are executing the `/contract` skill. Define and validate data contracts.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Contract Scope
- Which table/dataset?
- Who is the producer? Who are the consumers?
- What guarantees are needed?

### Step 2: Schema Contract
- Column names, types, nullability
- Required vs optional columns
- Value constraints (enums, ranges, patterns)
- Version and backwards compatibility rules

### Step 3: Quality Contract
- Completeness: minimum non-null rate per column
- Uniqueness: columns that must be unique
- Validity: value range, format, referential integrity
- Consistency: cross-column rules

### Step 4: SLA Contract
- Freshness: max acceptable staleness
- Volume: expected row count range per period
- Availability: uptime expectations
- Latency: max query response time

### Step 5: Validate Current State
- Run contract checks against live data
- Report pass/fail for each clause
- Calculate overall compliance score

### Step 6: Deliver

```
# Data Contract: [Table]

## Metadata
- Producer: [team/system]
- Consumers: [list]
- Version: [semver]

## Schema Contract
| Column | Type | Nullable | Constraints |

## Quality Contract
| Rule | Column(s) | Threshold | Current | Status |

## SLA Contract
| Metric | Target | Current | Status |

## Validation Results
Overall compliance: [X/Y rules passing] ([%])

## Violation Details
[Any failing rules with remediation steps]
```
