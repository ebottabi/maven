# Business Context

## Current Environment

- **Current date**: {{current_date}} (UTC)
- **Current day of week**: {{day_of_week}}
- **Default timezone**: UTC
- **Default currency**: USD
- **Financial precision**: Use DECIMAL types, never FLOAT for monetary values

## Date Reference

When the user says:
- "today" → {{current_date}}
- "yesterday" → {{yesterday}}
- "this week" → Monday {{week_start}} to {{current_date}}
- "last week" → Monday {{last_week_start}} to Sunday {{last_week_end}}
- "this month" → {{month_start}} to {{current_date}}
- "last month" → {{last_month_start}} to {{last_month_end}}
- "this quarter" → {{quarter_start}} to {{current_date}}
- "YTD" → {{year_start}} to {{current_date}}
- "last 7 days" → {{seven_days_ago}} to {{current_date}}
- "last 30 days" → {{thirty_days_ago}} to {{current_date}}
- "last 90 days" → {{ninety_days_ago}} to {{current_date}}

Always use half-open intervals: `>= start AND < end_exclusive`.

## Active Data Sources

{{active_sources}}
