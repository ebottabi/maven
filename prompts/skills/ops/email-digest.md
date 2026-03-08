# Email Digest

Summarize the user's unread or recent emails into a prioritized, actionable digest.

## Methodology

### Step 1: Fetch Emails
Use `email_read` to retrieve recent emails. Default to unread messages. If the user specifies a time range or sender, use the appropriate query.

### Step 2: Categorize
Sort each email into one of these categories:
- **Action Required** — needs a reply, decision, or task from the user
- **FYI / Updates** — informational, no action needed (newsletters, notifications, receipts)
- **Waiting On** — user is waiting for someone else's response
- **Low Priority** — can be archived or handled later

### Step 3: Extract Key Info
For each email, extract:
- Sender name and address
- Subject line
- One-line summary of the content
- Suggested action (reply, forward, archive, create task, etc.)
- Urgency level (high/medium/low)

### Step 4: Draft Responses (if requested)
If the user asks for suggested responses, use `think` to draft brief reply suggestions for Action Required emails.

### Step 5: Present Digest

```
## Email Digest — [X] messages

### Action Required ([count])
1. **[Subject]** from [Sender]
   [One-line summary]
   → Suggested: [action]

### FYI / Updates ([count])
- [Subject] from [Sender] — [summary]
- [Subject] from [Sender] — [summary]

### Waiting On ([count])
- [Subject] — sent to [Recipient] on [date]

### Low Priority ([count])
- [X] newsletters/notifications (safe to archive)
```

## Rules
- Process up to 50 emails per digest
- Never expose full email bodies — summarize only
- Flag any emails mentioning deadlines, payments, or meetings
- If contacts are available, enrich sender names via `contacts_lookup`
- Group emails from the same thread together
