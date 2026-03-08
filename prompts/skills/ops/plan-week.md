# Weekly Planning

Generate a structured weekly plan by combining calendar events, pending tasks, and email commitments.

## Methodology

### Step 1: Gather Calendar
Use `calendar_read` with start=Monday and end=Friday (or Sunday) of the current/upcoming week. Map out all existing commitments.

### Step 2: Gather Tasks
Use `task_list` to get all pending tasks with due dates. Categorize by:
- Overdue (past due date)
- Due this week
- Due next week
- No due date

### Step 3: Scan Email Commitments
Use `email_read` to scan recent emails for commitments, deadlines, or follow-ups mentioned in messages. Look for phrases like "by Friday", "next week", "deadline", "please send".

### Step 4: Identify Free Blocks
Calculate available time blocks by subtracting calendar events from working hours (default 9am-6pm, adjust based on user profile constraints).

### Step 5: Allocate Tasks to Days
Assign tasks to specific days based on:
- Due date urgency (overdue first)
- Meeting-adjacent tasks (prep before meetings, follow-ups after)
- Energy patterns (deep work in morning, admin in afternoon)
- Available free time per day

### Step 6: Present Plan

```
## Weekly Plan: [Date Range]

### Monday [Date]
[Existing events with times]
- [ ] [Allocated task] (due: [date])
- [ ] [Allocated task]
Free blocks: [list]

### Tuesday [Date]
[Repeat for each day]

...

### Summary
- Total events: [X]
- Tasks to complete: [X]
- Busiest day: [Day]
- Most free time: [Day]

### Risks
- [Any overcommitted days]
- [Tasks that may not fit]
- [Deadlines at risk]
```

## Rules
- Respect working hours from user profile (default: Mon-Fri, 9am-6pm)
- Don't over-schedule — leave 20% buffer time
- Place high-priority items early in the week
- Group similar tasks together where possible
- If calendar or tasks are unavailable, work with what you have
- Always highlight conflicts (double-booked times, impossible deadlines)
