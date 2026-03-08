# Skill: Incident Response

Structured incident investigation: establish timeline, assess impact, identify root cause, define remediation.

## Methodology

### Step 1: Triage
- What is the reported symptom? (errors, latency, outage, data issue)
- When did it start? When was it noticed?
- What's the blast radius? (all users, specific segment, one customer)
- What's the severity? (critical: service down, high: degraded, medium: partial impact, low: cosmetic)
- Call `think` to prioritize: mitigate first or investigate first?

### Step 2: Establish Timeline
- Use `git` to check recent deployments (`git log --oneline --since="2 days ago"`)
- Use `bash` to check logs, metrics, or monitoring data if accessible
- Use `web_search` for external factors (provider outages, DNS issues, third-party status pages)
- Build a timeline:
  ```
  [time] Event
  [time] First symptoms observed
  [time] Alert triggered / user reported
  [time] Investigation started
  ```

### Step 3: Assess Impact
- Quantify if possible:
  - How many users/requests affected?
  - What percentage of traffic?
  - Revenue impact estimate?
  - Duration of impact?
- Use data tools (`clickhouse_query`, `bash`) if metrics are accessible
- Categorize: availability, correctness, performance, security

### Step 4: Investigate Root Cause
- Form hypotheses based on timeline and symptoms
- For each hypothesis:
  - What evidence would confirm it?
  - What evidence would rule it out?
  - How do I gather that evidence?
- Use tools systematically:
  - `git diff` for code changes
  - `bash` for log analysis
  - `grep_search` for config changes
  - `web_search` for third-party status
- Call `reflect` after each round: which hypotheses are eliminated? Which remain?
- Distinguish:
  - **Trigger**: What changed that caused the incident
  - **Root cause**: Why the system was vulnerable to that change
  - **Contributing factors**: What made detection or recovery slow

### Step 5: Remediation
- **Immediate**: What needs to happen right now? (rollback, restart, hotfix, failover)
- **Short-term**: What prevents recurrence this week? (fix, config change, monitoring)
- **Long-term**: What systemic improvement prevents this class of issue? (tests, architecture, process)

### Step 6: Report
Structure as:

**Incident Summary**: One paragraph — what happened, when, impact, resolution

**Timeline**: Chronological events with timestamps

**Impact**: Users affected, duration, severity, business impact

**Root Cause**: Clear explanation of what went wrong and why

**Resolution**: What was done to fix it

**Action Items**:
- [ ] Immediate (owner, ETA)
- [ ] Short-term (owner, ETA)
- [ ] Long-term (owner, ETA)

**Lessons Learned**: What should change in process, architecture, or monitoring

## Quality Checks
- [ ] Timeline has specific timestamps
- [ ] Impact is quantified (not just "some users")
- [ ] Root cause identified (not just symptom described)
- [ ] Trigger vs root cause vs contributing factors distinguished
- [ ] Action items are specific with owners and ETAs
- [ ] Lessons learned go beyond "be more careful"

## Output
- Incident report saved to `reports/incident_{date}_{topic}.md`
- Summary in conversation
