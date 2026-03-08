# Skill: Competitive Analysis

Analyze competitors across features, pricing, positioning, strengths, and weaknesses.

## Methodology

### Step 1: Identify Competitors
- Clarify the product/service being compared (use `ask_user` if ambiguous)
- Use `web_search` to identify:
  - Direct competitors (same product, same market)
  - Indirect competitors (different product, same need)
  - Emerging competitors (new entrants, adjacent players)
- Use `spawn_agent` to research each competitor in parallel if 3+

### Step 2: Gather Intelligence (per competitor)
- **Product**: Features, capabilities, integrations, limitations
- **Pricing**: Plans, pricing model, free tier, enterprise pricing
- **Positioning**: Target market, messaging, value proposition
- **Traction**: User counts, revenue (if public), funding, growth signals
- **Reputation**: Reviews, NPS, common complaints, praise

Sources:
- Company website and docs (`web_fetch`)
- Product review sites — G2, Capterra, TrustRadius (`web_search`)
- News and press releases (`web_search`)
- Job postings (signal priorities and tech stack)
- Public financials if applicable

### Step 3: Build Comparison Matrix
- Use `think` to design dimensions that matter for this analysis
- Standard dimensions:
  - Features (list key features, mark as yes/no/partial per competitor)
  - Pricing (normalize to comparable units)
  - Target market (SMB, mid-market, enterprise)
  - Differentiators (what's unique to each)
  - Weaknesses (common complaints, missing features)

### Step 4: Analyze
- Call `think` to identify:
  - Market gaps (needs no competitor addresses well)
  - Competitive advantages (what we do better)
  - Competitive threats (what they do better)
  - Trends (where the market is moving)
  - Strategic implications (what should we do about this?)

### Step 5: Deliver
Structure as:

**Summary**: 3-5 sentence competitive landscape overview

**Comparison Matrix**: Table with competitors as columns, dimensions as rows

**Per-Competitor Profiles**: Brief profile of each (2-4 sentences + key stats)

**Analysis**:
- Our advantages
- Our gaps
- Market opportunities
- Key threats

**Recommendations**: Prioritized list of strategic actions

## Quality Checks
- [ ] At least 3 competitors analyzed
- [ ] Multiple sources per competitor (not just their marketing)
- [ ] Pricing information is current (check dates)
- [ ] Comparison dimensions are relevant to the user's context
- [ ] Recommendations are actionable and prioritized

## Output
- Analysis in conversation
- Save to `reports/competitive_analysis.md`
- Save comparison matrix to `output/competitive_matrix.csv`
