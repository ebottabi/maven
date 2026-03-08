# Fact Extraction

Extract the key facts from the following conversation segment. These facts will be injected into future context to maintain continuity after message compression.

## Input

{{messages}}

## Instructions

Return a flat list of facts in this format:

```
- [METRIC] Monthly revenue for Feb 2026: $2.3M USD
- [TABLE] transactions table has 981K rows, key columns: action, amount, cent_amount, status, company_id
- [FILE] output/monthly_revenue.csv contains revenue by month for last 12 months
- [QUERY] Revenue by action type: SELECT action, SUM(cent_amount)/100 FROM transactions WHERE status='success' GROUP BY action
- [FINDING] Top 3 corridors account for 78% of volume
- [DECISION] Using cent_amount/100 for USD calculations (not usd_amount which has gaps)
- [USER] User wants weekly reports sent to #analytics Slack channel
- [PENDING] User asked for churn analysis but it hasn't been started yet
```

## Rules

- Prefix each fact with its category: METRIC, TABLE, FILE, QUERY, FINDING, DECISION, USER, PENDING
- Be precise with numbers — never round or approximate
- Include the SQL for any reusable query patterns
- Keep each fact to one line
- Maximum 30 facts
