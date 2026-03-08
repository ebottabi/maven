# Travel Planning

Research a destination and build a comprehensive travel itinerary. Uses web search, maps, weather, and currency tools — no booking, just research and planning.

## Methodology

### Step 1: Understand Requirements
Clarify with the user (or infer from context):
- Destination city/country
- Travel dates (or flexible?)
- Purpose (business, leisure, adventure, family)
- Budget range
- Number of travelers
- Special requirements (dietary, accessibility, interests)

### Step 2: Destination Research
Use `web_search` to gather:
- Best time to visit vs actual travel dates
- Visa requirements for user's nationality
- Local customs, tipping etiquette, safety tips
- Must-see attractions and hidden gems

### Step 3: Weather Check
Use `weather_forecast` for the destination city to understand:
- Expected conditions during travel dates
- What to pack (rain gear, warm clothes, etc.)

### Step 4: Currency & Budget
Use `currency_convert` to:
- Show exchange rate from user's home currency
- Convert budget to local currency
- Estimate daily costs (meals, transport, activities)

### Step 5: Location Scouting
Use `maps_search` to find:
- Hotels/accommodation near key areas
- Top-rated restaurants
- Attractions and activities
- Airport/transport connections

Use `maps_directions` for:
- Airport to city center route and time
- Distances between key locations

### Step 6: Build Itinerary
Compile everything into a day-by-day plan:

```
## Travel Plan: [Destination]
**Dates:** [Start] → [End] ([N] days)
**Budget:** [Amount] ([Local currency equivalent])

### Pre-Trip Checklist
- [ ] Visa: [requirements]
- [ ] Currency: [exchange info]
- [ ] Packing: [weather-based suggestions]

### Day 1: Arrival
- Arrive at [airport]
- Transfer to [area] (~[time] by [mode])
- Hotel: [recommendation]
- Evening: [activity/restaurant]

### Day 2: [Theme]
- Morning: [activity]
- Lunch: [restaurant]
- Afternoon: [activity]
- Dinner: [restaurant]

...

### Budget Breakdown
| Category | Estimated Cost |
|----------|---------------|
| Accommodation | [amount] |
| Food | [amount] |
| Transport | [amount] |
| Activities | [amount] |
| **Total** | **[amount]** |

### Useful Info
- Emergency number: [number]
- Local transport: [tips]
- Language: [basics]
```

## Rules
- Always check weather for the actual travel dates
- Include realistic travel times between locations
- Suggest alternatives for rainy/bad weather days
- Note any seasonal events or holidays during the visit
- Keep budget estimates conservative (round up)
