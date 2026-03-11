# Feature: Autonomous Customer Support Ticket Handling

## Overview

Extend the Maven Runtime to autonomously handle customer support tickets — triaging, investigating, responding, and resolving issues with human escalation when needed. The agent ingests tickets from a ticketing system, gathers customer and product context, drafts responses following brand guidelines, and either auto-resolves or escalates based on policy rules.

## Architecture

Builds on existing runtime patterns:
- Tools in `src/tools/` for ticket system and customer data access
- Skills in `prompts/skills/support/` for support-specific methodologies
- Context injection via `prompts/context/support_context.md` (static) and per-ticket assembly (dynamic)
- Safety rules for response confirmation, refund limits, PII handling
- Daemon mode for continuous ticket queue polling

## New Tools

### `src/tools/ticket.rs` — Ticket System Integration

CRUD operations against the ticketing system (Zendesk, Freshdesk, Intercom, or internal API).

**Actions:**
| Action | Description |
|--------|-------------|
| `list_tickets` | Fetch open/pending tickets, filterable by status, priority, assignee, tags |
| `get_ticket` | Get full ticket detail — subject, body, history, tags, SLA status, customer ID |
| `update_ticket` | Update status, priority, tags, assignee. Cannot delete. |
| `add_response` | Post a customer-facing response to the ticket. **Requires confirmation** (like bash tool). |
| `add_internal_note` | Add an internal-only note (not visible to customer). |
| `close_ticket` | Close with resolution category and summary. |

**Configuration (`.env`):**
```
TICKET_PROVIDER=zendesk          # zendesk | freshdesk | intercom | custom
TICKET_API_URL=https://...
TICKET_API_KEY=...
TICKET_ASSIGNEE_ID=...           # Agent's own assignee ID for claiming tickets
```

**Safety:**
- `add_response` requires user/operator confirmation before sending (same pattern as bash confirmation via `UiEvent::BashConfirm` or auto-approve in daemon mode with policy checks)
- All ticket mutations are logged via `safety/action_log.rs`
- Rate limited: max N responses per minute to prevent runaway loops

**Tool definition for LLM:**
```json
{
  "name": "ticket",
  "description": "Interact with the support ticket system. Actions: list_tickets, get_ticket, update_ticket, add_response, add_internal_note, close_ticket.",
  "parameters": {
    "action": "string (required) — one of: list_tickets, get_ticket, update_ticket, add_response, add_internal_note, close_ticket",
    "ticket_id": "string (optional) — ticket ID for single-ticket actions",
    "filters": "object (optional) — for list_tickets: {status, priority, tags, assignee, since}",
    "content": "string (optional) — response body or note content",
    "updates": "object (optional) — for update_ticket: {status, priority, tags, assignee}",
    "resolution_category": "string (optional) — for close_ticket: category tag"
  }
}
```

### `src/tools/customer.rs` — Customer Profile Lookup

Fetch customer context from CRM or customer database.

**Actions:**
| Action | Description |
|--------|-------------|
| `get_customer` | Full profile — name, email, plan, billing status, LTV, account age |
| `get_history` | Past tickets, interactions, satisfaction scores |
| `get_subscription` | Current plan, features, usage, billing cycle, payment status |
| `get_activity` | Recent product activity — API calls, logins, feature usage |

**Configuration (`.env`):**
```
CUSTOMER_API_URL=https://...
CUSTOMER_API_KEY=...
```

If customer data lives in ClickHouse, this tool can be skipped — use existing `clickhouse_query` with customer schemas instead.

**Tool definition for LLM:**
```json
{
  "name": "customer_lookup",
  "description": "Look up customer information. Actions: get_customer, get_history, get_subscription, get_activity.",
  "parameters": {
    "action": "string (required)",
    "customer_id": "string (optional) — lookup by ID",
    "email": "string (optional) — lookup by email",
    "limit": "number (optional) — max results for history/activity"
  }
}
```

### `src/tools/knowledge.rs` — Knowledge Base Search

Search internal help docs, FAQs, runbooks, and past resolutions.

**Actions:**
| Action | Description |
|--------|-------------|
| `search` | Semantic or keyword search across knowledge base. Returns ranked articles with relevance scores. |
| `get_article` | Fetch full article content by ID. |
| `search_resolutions` | Search past ticket resolutions by issue type. Returns what worked. |

**Configuration (`.env`):**
```
KB_API_URL=https://...            # Internal KB search endpoint
KB_API_KEY=...
```

Alternative: if KB content is indexed in a database, use `clickhouse_query` with a `knowledge_articles` schema.

**Tool definition for LLM:**
```json
{
  "name": "knowledge_search",
  "description": "Search the internal knowledge base and past resolutions. Actions: search, get_article, search_resolutions.",
  "parameters": {
    "action": "string (required)",
    "query": "string (required for search/search_resolutions)",
    "article_id": "string (required for get_article)",
    "limit": "number (optional, default 5)"
  }
}
```

### `src/tools/escalate.rs` — Escalation Router

Route tickets to human agents with full context.

**Actions:**
| Action | Description |
|--------|-------------|
| `escalate` | Assign ticket to a human agent or team. Includes context summary, reason, and suggested action. |
| `get_availability` | Check which human agents/teams are available. |

**Tool definition for LLM:**
```json
{
  "name": "escalate",
  "description": "Escalate a ticket to a human support agent. Includes context summary.",
  "parameters": {
    "ticket_id": "string (required)",
    "department": "string (required) — billing, engineering, security, management",
    "reason": "string (required) — why escalation is needed",
    "context_summary": "string (required) — brief summary of investigation so far",
    "urgency": "string (optional) — low, medium, high, critical"
  }
}
```

### `src/tools/sla.rs` — SLA Monitoring

Check SLA compliance and breach risk.

**Actions:**
| Action | Description |
|--------|-------------|
| `check_sla` | Get SLA status for a ticket — time remaining, breach risk, required response time |
| `list_at_risk` | List tickets approaching SLA breach |

**Tool definition for LLM:**
```json
{
  "name": "sla_check",
  "description": "Check SLA status and breach risk for tickets.",
  "parameters": {
    "action": "string (required) — check_sla or list_at_risk",
    "ticket_id": "string (optional) — for check_sla",
    "threshold_minutes": "number (optional) — for list_at_risk, default 30"
  }
}
```

## New Skills

All skills go in `prompts/skills/support/` — auto-discovered by the runtime, no code changes needed.

### `prompts/skills/support/triage.md`

**Purpose:** Classify and prioritize incoming tickets.

**Methodology:**
1. Read ticket subject and body
2. Classify intent: question, bug report, feature request, billing issue, account access, complaint, other
3. Assess urgency: critical (service down), high (blocking work), medium (degraded), low (question/enhancement)
4. Detect sentiment: positive, neutral, frustrated, angry, churn-risk
5. Auto-tag the ticket with category + urgency + sentiment
6. Suggest routing: auto-resolve, agent handle, or escalate

**Output:** Updated ticket with tags, priority, and routing recommendation.

### `prompts/skills/support/investigate.md`

**Purpose:** Gather all context before drafting a response.

**Methodology:**
1. Fetch full ticket details and conversation history
2. Look up customer profile — plan, tenure, LTV, satisfaction history
3. Check for known issues matching the ticket description
4. Search knowledge base for relevant articles
5. Search past tickets from this customer for patterns
6. Search similar resolved tickets for successful resolution approaches
7. Check SLA status and time pressure
8. Synthesize findings into an investigation summary

**Output:** Structured investigation report with: root cause hypothesis, relevant KB articles, similar past resolutions, customer context, SLA status, recommended approach.

### `prompts/skills/support/draft-response.md`

**Purpose:** Write a customer-facing response following brand guidelines.

**Methodology:**
1. Start from investigation summary (requires `/investigate` first)
2. Follow brand voice rules (from support_context.md)
3. Structure: acknowledge issue, explain what happened (if known), provide solution/next steps, set expectations
4. Reference specific KB articles or documentation links where helpful
5. Match tone to sentiment — extra empathy for frustrated customers, direct for technical users
6. End with a clear single next step
7. Draft only — requires confirmation before sending

**Output:** Draft response ready for `ticket add_response`.

### `prompts/skills/support/escalate-decision.md`

**Purpose:** Determine whether to auto-resolve or escalate.

**Decision framework:**
- **Always escalate:** Legal threats, data deletion requests (GDPR/CCPA), security incidents, refunds above policy limit, VIP accounts flagged for human touch, repeated unresolved tickets (3+ on same issue)
- **Auto-resolve if confident:** Password resets, FAQ-answerable questions, known issue with existing fix, status inquiries, feature already exists
- **Agent judgment:** Complex technical issues, billing disputes within policy, feature requests with workarounds, multi-issue tickets

**Output:** Decision (auto-resolve / escalate) with reasoning.

### `prompts/skills/support/resolution.md`

**Purpose:** Close out a ticket properly.

**Methodology:**
1. Verify the fix was applied or information was provided
2. Ask customer to confirm resolution (if async channel)
3. Categorize resolution: solved, workaround provided, known issue acknowledged, escalated, not reproducible, duplicate
4. Log resolution details for future pattern matching
5. Close ticket with summary
6. If customer satisfaction survey is enabled, trigger it

**Output:** Closed ticket with resolution category, summary, and any follow-up actions.

### `prompts/skills/support/sentiment.md`

**Purpose:** Detect emotional signals and adjust approach.

**Signals to detect:**
- Frustration indicators: repeated messages, caps, exclamation marks, "this is unacceptable", "cancel my account"
- Churn risk: mentions of competitors, "looking for alternatives", long-time customer with recent complaints
- Urgency: "blocking our business", "production is down", "losing money"
- Positive: "thanks", "great support", "resolved"

**Output:** Sentiment score, churn risk assessment, tone adjustment recommendations.

### `prompts/skills/support/refund-credit.md`

**Purpose:** Handle refund and credit requests within policy bounds.

**Methodology:**
1. Determine request type: full refund, partial refund, account credit, billing adjustment
2. Check policy: amount limits, eligibility window, reason category
3. If within policy: calculate amount, apply via billing tool, confirm with customer
4. If outside policy: explain policy, offer alternatives (credit, extension, downgrade), escalate if customer insists
5. Log all refund/credit actions

**Output:** Refund/credit applied or escalation with context.

## Context Injection

### Layer 1: Static Support Context

**File:** `prompts/context/support_context.md`

Loaded once at startup, injected into system prompt alongside `business_context.md`.

```markdown
## Support Operating Context

You are handling customer support tickets for {{product_name}}.
Today's date is {{current_date}}.

### Response Guidelines
- Address the customer by their first name
- Acknowledge the problem before providing a solution
- Be empathetic but concise — respect the customer's time
- No corporate jargon: avoid "we apologize for the inconvenience", "please be advised"
- Always end with a clear, single next step
- If you don't know the answer, say so and escalate — never guess

### SLA Policies
| Tier | First Response | Resolution Target |
|------|---------------|-------------------|
| Premium | < 1 hour | < 4 hours |
| Standard | < 4 hours | < 24 hours |
| Free | < 24 hours | < 72 hours |

### Auto-Resolve Authority
You may resolve without escalation:
- Password reset guidance
- FAQ-answerable questions (link to KB article)
- Status inquiries about known issues
- How-to questions covered in documentation
- Duplicate tickets (merge and notify)

### Always Escalate
- Billing disputes over ${{refund_escalation_threshold}}
- Legal threats or regulatory requests (GDPR, CCPA, subpoenas)
- Data deletion or export requests
- Security incidents or vulnerability reports
- Repeated unresolved complaints (3+ tickets on same issue)
- Customer explicitly requests human agent

### Known Issues (Auto-Updated)
{{known_issues}}

### Recent Deployments
{{recent_deploys}}
```

**Template variable injection** follows the same pattern as `business_context.md` in `main.rs` — replace `{{variables}}` with live values at startup or per-session.

### Layer 2: Per-Ticket Context (Dynamic)

Injected into the user message before calling the agent, same location where experience context is injected today in `main.rs`.

**Assembly flow:**
```
Ticket arrives (from queue poll or manual input)
  → Fetch ticket details (ticket tool)
  → Fetch customer profile (customer tool or ClickHouse)
  → Search knowledge base for matching articles (knowledge tool)
  → Check SLA status (sla tool)
  → Assemble context block
  → Prepend to user message
  → Pass to agent
```

**Context block format:**
```
[Ticket #{{ticket_id}}]
Channel: {{channel}} | Priority: {{priority}} | Status: {{status}}
Created: {{created_at}} | SLA: {{sla_status}}
Tags: {{tags}}

[Customer]
Name: {{name}} | Email: {{email}}
Plan: {{plan}} | Since: {{account_created}} | LTV: ${{ltv}}
Open tickets: {{open_count}} | Past tickets: {{total_count}}
Satisfaction avg: {{csat}}/5
Last interaction: {{last_interaction_summary}}

[Conversation]
{{ticket_messages}}

[Relevant Knowledge]
{{matched_kb_articles}}

[Similar Past Tickets]
{{similar_resolved_tickets}}
```

### Layer 3: Schema Injection

**File:** `memory/schemas/support_tables.json`

Cache ticket system and customer database schemas for direct querying:

```json
{
  "tickets": {
    "database": "support",
    "columns": {
      "id": "String",
      "customer_id": "String",
      "subject": "String",
      "body": "String",
      "status": "Enum('open','pending','solved','closed')",
      "priority": "Enum('low','medium','high','critical')",
      "channel": "Enum('email','chat','phone','api','web')",
      "tags": "Array(String)",
      "assignee_id": "Nullable(String)",
      "created_at": "DateTime",
      "updated_at": "DateTime",
      "first_response_at": "Nullable(DateTime)",
      "resolved_at": "Nullable(DateTime)",
      "satisfaction_score": "Nullable(UInt8)",
      "resolution_category": "Nullable(String)"
    },
    "row_count": "~50000",
    "description": "Support tickets"
  },
  "ticket_messages": {
    "database": "support",
    "columns": {
      "id": "String",
      "ticket_id": "String",
      "sender_type": "Enum('customer','agent','system')",
      "sender_id": "String",
      "body": "String",
      "is_internal": "Bool",
      "created_at": "DateTime"
    },
    "description": "Ticket conversation messages and internal notes"
  },
  "customers": {
    "database": "support",
    "columns": {
      "id": "String",
      "name": "String",
      "email": "String",
      "plan": "Enum('free','standard','premium','enterprise')",
      "created_at": "DateTime",
      "ltv_usd": "Float64",
      "company": "Nullable(String)",
      "timezone": "Nullable(String)"
    },
    "description": "Customer profiles"
  },
  "known_issues": {
    "database": "support",
    "columns": {
      "id": "String",
      "title": "String",
      "description": "String",
      "status": "Enum('investigating','identified','monitoring','resolved')",
      "affected_services": "Array(String)",
      "created_at": "DateTime",
      "resolved_at": "Nullable(DateTime)"
    },
    "description": "Active and recent known issues / incidents"
  }
}
```

## Safety Rules

Add to `src/safety/mod.rs` or a new `src/safety/support.rs`:

1. **Response confirmation** — Every customer-facing response requires operator confirmation in interactive mode. In daemon mode, auto-approve only if: ticket matches auto-resolve criteria AND confidence > threshold AND response passes quality checks.

2. **PII redaction** — Strip customer PII (email, phone, account numbers) from all logs, trajectories, and learned patterns. PII stays in tool responses only, never persisted to disk.

3. **Refund limits** — Block refund/credit actions above configured threshold without explicit escalation approval.

4. **Rate limiting** — Max responses per minute per agent instance. Prevents runaway loops where agent keeps responding to its own ticket updates.

5. **Tone guard** — Block responses containing: blame language, promises about unreleased features, specific timelines not from official roadmap, internal system names or architecture details.

6. **Escalation circuit breaker** — If agent attempts to resolve the same ticket 3+ times without closing, force escalation.

## Daemon Mode Integration

The runtime already supports daemon mode. For ticket support:

```
DAEMON_MODE=true
TICKET_POLL_INTERVAL=60          # seconds between queue checks
TICKET_QUEUE_FILTER=status:open,assignee:unassigned
AUTO_CLAIM=true                  # auto-assign tickets to this agent
MAX_CONCURRENT_TICKETS=5         # parallel ticket processing limit
AUTO_APPROVE_RESPONSES=false     # require human approval for responses
```

**Poll loop:**
1. Every `TICKET_POLL_INTERVAL` seconds, call `ticket list_tickets` with queue filter
2. For each new ticket: claim it, run triage skill, run investigate skill
3. Based on triage result: auto-resolve or escalate
4. If auto-resolve: draft response, apply quality checks, send (or queue for approval)
5. Log trajectory for RL learning

## RL Integration

The existing 4-layer RL system applies directly:

- **Trajectory logging** — Each ticket interaction becomes a trajectory. Reward signals: customer satisfaction score (if available), resolution time vs SLA, escalation rate, reopen rate.
- **Experience retrieval** — Find similar past tickets that scored well, inject resolution patterns.
- **Learned patterns** — Aggregate which response approaches work for which ticket categories.
- **Bandits** — Should we auto-load the investigate skill? Should we search KB before responding? Should we escalate preemptively for this customer tier?

**New reward signals for `trajectory.rs`:**
| Signal | Weight | Source |
|--------|--------|--------|
| `csat_score` | 0.25 | Customer satisfaction rating (1-5 normalized to 0-1) |
| `sla_met` | 0.20 | 1.0 if resolved within SLA, 0.0 if breached |
| `first_contact_resolution` | 0.20 | 1.0 if resolved without reopen or escalation |
| `no_escalation` | 0.10 | 1.0 if resolved without human intervention |
| `response_quality` | 0.10 | LLM self-assessment of response quality |
| `base` | 0.15 | Base reward for attempting |

## Implementation Phases

### Phase 1: Core Tools + Read-Only
- Implement `ticket.rs` (read-only: list, get)
- Implement `customer.rs` (read-only: get_customer, get_history)
- Add `support_context.md` template
- Add schema file for ticket/customer tables
- Test: agent can read and investigate tickets, output analysis to chat

### Phase 2: Knowledge + Triage
- Implement `knowledge.rs` (search, get_article)
- Write triage, investigate, and sentiment skills
- Implement per-ticket context assembly in main.rs
- Test: agent triages tickets and produces investigation summaries

### Phase 3: Response + Resolution
- Add write operations to `ticket.rs` (update, add_response, close)
- Implement `escalate.rs`
- Write draft-response, escalate-decision, and resolution skills
- Add response confirmation safety gate
- Test: agent drafts responses for human approval

### Phase 4: Autonomy + Learning
- Implement `sla.rs`
- Add daemon mode ticket polling
- Wire RL reward signals (CSAT, SLA, FCR)
- Add auto-approve logic with confidence thresholds
- Write refund-credit skill
- Test: agent handles simple tickets end-to-end autonomously

### Phase 5: Quality + Scale
- Add PII redaction
- Add tone guard
- Add escalation circuit breaker
- Tune bandit decisions with production data
- Add analytics: resolution rate, avg handle time, CSAT trend, escalation rate
