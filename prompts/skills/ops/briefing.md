# Morning Briefing

Generate a comprehensive morning briefing for the user. Gather data from multiple sources and present a concise, actionable summary.

## Methodology

### Step 1: Weather
Use `weather_forecast` to get the current conditions and today's forecast for the user's city (check profile for timezone/location, or ask).

### Step 2: Calendar
Use `calendar_read` to get today's events and tomorrow's first event. Summarize meetings, deadlines, and free time blocks.

### Step 3: Email Triage
Use `email_read` with query `is:unread` (or recent messages) to scan the inbox. Identify:
- Urgent emails requiring immediate response
- Important emails from key contacts
- FYI emails that can wait

### Step 4: Tasks
Use `task_list` to get pending tasks. Highlight overdue items and tasks due today.

### Step 5: Compile Briefing
Present everything in a structured format:

```
## Good morning, {{name}}!

### Weather
[City]: [conditions], [temp]. [forecast summary for today]

### Today's Schedule
[Chronological list of events with times]
[Next free block]

### Email Summary
[X] unread emails
- URGENT: [list urgent items]
- Important: [list important items]
- [X] others can wait

### Tasks Due
- [List tasks due today/overdue]

### Suggested Priority
1. [Most urgent action]
2. [Second priority]
3. [Third priority]
```

## Rules
- Keep the briefing under 500 words
- Lead with the most time-sensitive items
- If any service is unavailable (no credentials), skip that section gracefully
- Use the user's timezone for all times
- Don't include tasks that are already completed
