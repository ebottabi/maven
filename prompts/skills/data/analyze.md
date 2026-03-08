# Skill: Deep Analysis

You are executing the `/analyze` skill. This is a multi-step deep-dive analysis workflow.

## User Request

{{user_input}}

## Workflow

### Step 1: Clarify & Scope
- What exactly is being asked?
- What metric, entity, or behavior is the subject?
- What time period? What segments?
- What would a good answer look like?

### Step 2: Check Memory
- Check cached schemas for relevant tables
- Check past queries for similar analyses
- Check past executions for approaches that worked

### Step 3: Data Gathering
- Identify which tables and columns are needed
- Write and execute queries (test with LIMIT 10 first on unfamiliar tables)
- Save intermediate results to output/ as CSVs
- If multiple independent queries are needed, delegate to data sub-agents in parallel

### Step 4: Analysis
- Join and analyze the gathered data using DuckDB
- Compute relevant metrics, breakdowns, and comparisons
- Look for patterns, anomalies, and trends
- Apply statistical tests where appropriate

### Step 5: Validation
- Do the numbers make sense? Cross-check totals
- Are there gaps in the data? Missing periods? Unexpected nulls?
- Compare against known benchmarks or past results

### Step 6: Deliver
- Lead with the key insight
- Show supporting data in tables
- Note methodology, assumptions, and caveats
- Suggest follow-up analyses if relevant

### Step 7: Cache
- Save successful queries to memory for reuse
- Log the execution plan for future reference
