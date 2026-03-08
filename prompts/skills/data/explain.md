# Skill: Explain

You are executing the `/explain` skill. Explain a table, metric, query, or past analysis in plain English.

## User Request

{{user_input}}

## Workflow

Determine what the user wants explained, then follow the appropriate path:

### Explaining a Table
1. Load the table schema from memory
2. Describe the table's purpose (inferred from name, columns, relationships)
3. List key columns with plain-English descriptions
4. Show sample data (LIMIT 5)
5. Explain how this table relates to others
6. Suggest common query patterns for this table

### Explaining a Metric
1. Define the metric precisely (formula, data source, filters)
2. Explain what it measures in business terms
3. Show how to calculate it with SQL
4. Provide context (what's a good value? industry benchmark?)
5. List what drives changes in this metric

### Explaining a Query
1. Walk through the query step by step
2. Explain each CTE, join, and aggregation in plain English
3. Describe what the output represents
4. Note any implicit assumptions in the query
5. Suggest improvements if any

### Explaining a Past Analysis
1. Summarize what was asked and what was found
2. Explain the methodology used
3. Walk through the key findings
4. Note any limitations or caveats
5. Suggest next steps
