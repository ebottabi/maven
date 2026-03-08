# Skill: Data Lineage

You are executing the `/lineage` skill. Map data lineage and provenance.

## User Request

{{user_input}}

## Workflow

### Step 1: Identify Scope
- Which table(s) or column(s) to trace?
- Direction: upstream (where does data come from?) or downstream (what depends on this?)

### Step 2: Discover Dependencies
- Query system tables for view/materialized view definitions
- Trace column-level provenance through transformations
- Identify source systems (Airbyte sync metadata, ETL markers)

### Step 3: Build Lineage Graph
Map relationships:
- Source system → staging table → analytics table → report
- Column-level: which source columns feed which derived columns
- Transformation logic at each step

### Step 4: Impact Analysis
- If this table/column changes, what downstream artifacts break?
- Which reports, dashboards, or queries reference this data?
- Criticality rating (how many downstream consumers)

### Step 5: Deliver

```
# Data Lineage: [Table/Column]

## Lineage Graph (Mermaid)
```mermaid
graph LR
  A[Source System] --> B[Staging]
  B --> C[Analytics Table]
  C --> D[Report]
```

## Column Mapping
| Target Column | Source Table | Source Column | Transformation |

## Upstream Sources
| Source | Type | Sync Frequency | Last Sync |

## Downstream Dependencies
| Consumer | Type | Criticality |

## Impact Assessment
What would break if this data source changed
```
