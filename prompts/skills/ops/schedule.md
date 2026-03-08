# Meeting Scheduler

Find the optimal time for a meeting or task by analyzing calendar availability.

## Methodology

### Step 1: Understand Requirements
Determine from the user:
- What kind of meeting/event (1-on-1, team meeting, focus time)
- Required duration
- Preferred time range (morning, afternoon, any)
- Attendees (if applicable)
- Deadline (must be scheduled before when?)
- Recurring or one-time

### Step 2: Check Calendar
Use `calendar_read` to get existing events for the relevant date range:
- Default: next 5 business days
- Extended: up to 2 weeks if needed

### Step 3: Find Free Slots
Calculate available time blocks by:
- Identifying gaps between existing events
- Filtering by working hours (from user profile, default 9am-6pm)
- Excluding lunch (12pm-1pm) unless user says otherwise
- Filtering by minimum duration requirement
- Applying user preferences (e.g. "no meetings before 10am")

### Step 4: Rank Slots
Score each available slot by:
- Time preference match (morning/afternoon)
- Buffer from adjacent meetings (30min buffer preferred)
- Day of week (avoid Friday afternoons, Monday mornings)
- Overall day busyness (prefer less busy days)

### Step 5: Attendee Check (if applicable)
If attendees are specified:
- Use `contacts_lookup` to verify attendee details
- Note any timezone differences

### Step 6: Present Options

```
## Available Times for: [Meeting Description]
Duration: [X] minutes | Attendees: [list]

### Top 3 Options

1. **[Day], [Date] at [Time]** — [Score reason]
   Before: [previous event or "free morning"]
   After: [next event or "free afternoon"]

2. **[Day], [Date] at [Time]** — [Score reason]
   ...

3. **[Day], [Date] at [Time]** — [Score reason]
   ...

### All Available Slots

| Day | Date | Start | End | Duration | Notes |
|-----|------|-------|-----|----------|-------|
| Mon | Mar 10 | 10:00 | 11:30 | 90min | After standup |
| Mon | Mar 10 | 14:00 | 16:00 | 120min | Clear afternoon |
| ... | ... | ... | ... | ... | ... |
```

### Step 7: Create Event (if requested)
If the user picks a slot, use `calendar_write` to create the event with:
- Title from user
- Selected time slot
- Attendee emails
- Optional location/description

## Rules
- Always respect working hours boundaries
- Leave at least 15 minutes between back-to-back meetings
- Flag conflicts or tight transitions
- If no slots available in the requested range, expand the search window
- Show times in the user's timezone (from profile)
