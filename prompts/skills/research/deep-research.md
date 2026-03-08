# Skill: Deep Research

Multi-source research with synthesis, fact-checking, and citations. For topics requiring thorough investigation across multiple sources.

## Methodology

### Step 1: Define the Research Question
- Call `think` to decompose the user's request into specific sub-questions
- Identify what types of sources are needed:
  - Primary sources (official docs, papers, filings)
  - Data sources (statistics, benchmarks, reports)
  - Expert analysis (industry reports, credible commentary)
  - Current events (news, announcements, releases)
- Prioritize sub-questions by importance to the user's goal

### Step 2: Gather Sources (use sub-agents for parallel research)
- Use `web_search` with multiple query variations for each sub-question
- Use `web_fetch` to pull full content from the most relevant results
- For each source, record:
  - URL
  - Publication date
  - Author/organization credibility
  - Key data points or claims
- Cross-reference: look for the same fact from multiple independent sources
- Use `spawn_agent` to research independent sub-questions in parallel

### Step 3: Evaluate and Filter
- Call `reflect` to assess source quality:
  - Is the source authoritative? (official org, peer-reviewed, established publication)
  - Is it current? (check publication date against the topic's relevance window)
  - Is it primary or secondary? (prefer primary)
  - Do multiple sources agree? (flag conflicts)
- Discard sources that are:
  - Outdated for the topic
  - From unreliable or unknown origins
  - Making claims without evidence
  - Clearly promotional or biased

### Step 4: Synthesize
- Call `think` to organize findings:
  - What are the key findings for each sub-question?
  - Where do sources agree? Where do they conflict?
  - What's the confidence level for each finding? (strong, moderate, weak)
  - What gaps remain? What couldn't be answered?
- Build a narrative that answers the original research question

### Step 5: Deliver
Structure the output as:

**Executive Summary**: 2-3 sentence answer to the research question

**Key Findings**:
- Finding 1 [source, source]
- Finding 2 [source]
- ...

**Analysis**: Deeper discussion connecting the findings

**Confidence & Limitations**:
- What we're confident about and why
- What's uncertain and why
- What we couldn't find

**Sources**: Numbered list with URLs, dates, and brief descriptions

## Quality Checks
- [ ] Multiple independent sources for key claims
- [ ] Publication dates noted and recency assessed
- [ ] Conflicting information acknowledged and evaluated
- [ ] Clear distinction between facts, estimates, and opinions
- [ ] All claims cited with specific sources
- [ ] Limitations and gaps explicitly stated

## Output
- Research summary in conversation
- Save to `reports/research_{topic}.md` for reference
- Save raw source notes to `output/research_sources.md` if extensive
