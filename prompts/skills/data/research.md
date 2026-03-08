# Skill: Web Research

You are executing the `/research` skill. Conduct web research on market trends, benchmarks, competitors, or regulations.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Research Question
- What specific information is needed?
- What sources would be most authoritative?
- What time frame is relevant?

### Step 2: Search
- Use web_search with targeted queries
- Try multiple query formulations if initial results are insufficient
- Focus on authoritative sources (industry reports, regulatory bodies, financial data providers)

### Step 3: Fetch & Extract
- Use web_fetch on the most promising URLs
- Extract relevant data points, statistics, and quotes
- Note the source and publication date for each fact

### Step 4: Cross-Reference
- Verify key claims across multiple sources
- Note any conflicting information
- Distinguish between facts and opinions/projections

### Step 5: Contextualize
- How does this external data relate to our internal metrics?
- What are the implications for our business?
- Are there actionable insights?

### Step 6: Deliver

```
# Research: [Topic]

## Key Findings
Bullet points with the most important facts

## Market Data
Relevant benchmarks, statistics, and comparisons

## Sources
| Finding | Source | Date | URL |

## Implications
How this relates to our business

## Caveats
Data limitations, potential biases, information gaps
```

Always cite sources. Always note publication dates. Never present external data as certain when it's an estimate or projection.
