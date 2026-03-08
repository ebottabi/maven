# Skill: Executive Report

You are executing the `/report` skill. Generate a structured executive report.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Report Scope
- What period does this report cover?
- Who is the audience? (executive, technical, board)
- What are the key sections needed?

### Step 2: Gather Data (Parallel)
Delegate to data sub-agents in parallel:
- Revenue and financial metrics
- User/customer activity metrics
- Product/operational metrics
- Comparison periods (WoW, MoM, YoY as appropriate)

### Step 3: Analyze
- Compute period-over-period changes (absolute and relative)
- Identify top movers and anomalies
- Calculate key ratios and unit economics
- Flag anything outside normal ranges

### Step 4: Format Report
Structure the report as:

```
# [Report Title] — [Period]

## Executive Summary
3-5 bullet points with the most important takeaways

## Key Metrics
| Metric | Current | Previous | Change | % Change |
Table with core KPIs

## [Section 1: e.g., Revenue]
Detailed breakdown with tables and commentary

## [Section 2: e.g., Users]
Detailed breakdown with tables and commentary

## Risks & Watch Items
Anything requiring attention

## Appendix
Data sources, methodology notes, query references
```

### Step 5: Save & Deliver
- Save report to reports/ as Markdown
- If requested, send to Slack (requires approval)
- Cache execution for future reference
