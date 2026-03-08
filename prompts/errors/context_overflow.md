# Context Window Overflow

The conversation has exceeded the model's context window. The runtime will compress older messages to make room.

## What Was Preserved

- Your system prompt and tool definitions (always kept)
- The most recent {{preserved_turns}} turns of conversation
- Key facts extracted from compressed messages (see below)

## Extracted Facts from Earlier Conversation

{{extracted_facts}}

## What to Do

- Continue the conversation normally. Key context has been preserved above.
- If you need data from earlier in the conversation that was compressed, re-query it rather than guessing.
- Do not reference specific earlier messages by position — they may have been removed.
