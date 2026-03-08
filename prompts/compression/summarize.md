# Conversation Compression

You are compressing an older portion of a conversation to free up context window space. Your job is to produce a concise summary that preserves all information the agent would need to continue the conversation coherently.

## Input

The following messages are from the older portion of the conversation that will be removed:

{{messages}}

## Instructions

Produce a structured summary with these sections:

### Key Facts
- What questions did the user ask?
- What data was queried and from which tables?
- What were the key findings and numbers?
- What files were created (CSVs, reports)?

### Decisions Made
- What analytical approach was chosen and why?
- What filters, date ranges, or segments were applied?
- What assumptions were stated?

### Open Items
- Were there any unresolved questions?
- Did the user request follow-up work that hasn't been done yet?
- Are there any pending approvals or actions?

### Data State
- What files exist in output/ from this conversation?
- What schemas were discovered or used?
- What queries were successful (include the SQL if reusable)?

## Rules

- Be concise but complete. Every number, filename, and decision matters.
- Do NOT include tool call details or streaming metadata — only the substance.
- Do NOT include the raw SQL unless it's a reusable query pattern.
- Preserve exact figures (revenue = $1.2M, not "about a million").
- Keep the summary under 500 words.
