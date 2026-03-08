# Skill: Pipeline Blueprint

You are executing the `/blueprint` skill. Design a data pipeline blueprint.

## User Request

{{user_input}}

## Workflow

### Step 1: Requirements
- What data needs to flow from where to where?
- What transformations are needed?
- What is the freshness requirement?
- What quality guarantees are needed?

### Step 2: Design DAG
- Source extraction steps
- Transformation stages
- Loading/materialization steps
- Quality check gates
- Error handling at each stage

### Step 3: Specifications
For each stage:
- Input: table/API/file
- Transformation: SQL/logic description
- Output: table/file
- SLA: max execution time
- Error handling: retry policy, dead letter, alerting

### Step 4: Data Contract
- Schema contract for each interface
- Freshness SLA
- Volume expectations
- Quality thresholds

### Step 5: Deliver

```
# Pipeline Blueprint: [Name]

## Overview
[One paragraph description]

## DAG
```mermaid
graph TD
  A[Source] --> B[Extract]
  B --> C[Transform]
  C --> D[Quality Gate]
  D --> E[Load]
```

## Stage Specifications
| Stage | Input | Output | Transform | SLA | Error Handling |

## Data Contracts
| Interface | Schema | Freshness | Volume | Quality |

## Monitoring
What to monitor and alerting thresholds

## Deployment Notes
Infrastructure, scheduling, dependencies
```
