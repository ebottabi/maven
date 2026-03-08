//! Calendar tools — read and create events via Google Calendar or Microsoft Graph.
//!
//! `calendar_read` — lists events in a date range. Returns title, time,
//! location, attendees, and description for each event.
//!
//! `calendar_write` — creates a new calendar event with title, start/end time,
//! optional location, description, and attendees.
//!
//! Both tools auto-detect the available OAuth provider (Google or Microsoft).

use crate::auth::{self, Provider};
use crate::error::{AgentError, Result};

const NO_AUTH: &str =
    "No calendar credentials found. Run /auth google or /auth microsoft first.";

/// List calendar events within a date range.
pub async fn read(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "calendar_read".into(),
            message: NO_AUTH.into(),
        })?;

    // Default range: today to 7 days from now
    let now = chrono::Utc::now();
    let default_start = now.to_rfc3339();
    let default_end = (now + chrono::Duration::days(7)).to_rfc3339();

    let time_min = args["start"].as_str().unwrap_or(&default_start);
    let time_max = args["end"].as_str().unwrap_or(&default_end);
    let max_results = args["max_results"].as_u64().unwrap_or(20).min(50);

    match provider {
        Provider::Google => read_google(&token, time_min, time_max, max_results).await,
        Provider::Microsoft => read_microsoft(&token, time_min, time_max, max_results).await,
    }
}

/// Create a new calendar event.
pub async fn write(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "calendar_write".into(),
            message: NO_AUTH.into(),
        })?;

    let title = args["title"].as_str().unwrap_or_default();
    let start = args["start"].as_str().unwrap_or_default();
    let end = args["end"].as_str().unwrap_or_default();
    let location = args["location"].as_str().unwrap_or("");
    let description = args["description"].as_str().unwrap_or("");
    let attendees: Vec<&str> = args["attendees"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();

    if title.is_empty() || start.is_empty() || end.is_empty() {
        return Ok("Error: 'title', 'start', and 'end' are required".into());
    }

    match provider {
        Provider::Google => {
            create_google(&token, title, start, end, location, description, &attendees).await
        }
        Provider::Microsoft => {
            create_microsoft(&token, title, start, end, location, description, &attendees).await
        }
    }
}

// ---------------------------------------------------------------------------
// Google Calendar
// ---------------------------------------------------------------------------

async fn read_google(
    token: &str,
    time_min: &str,
    time_max: &str,
    max_results: u64,
) -> Result<String> {
    let client = reqwest::Client::new();
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/primary/events?\
         timeMin={}&timeMax={}&maxResults={}&singleEvents=true&orderBy=startTime",
        urlencod(time_min),
        urlencod(time_max),
        max_results
    );

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "calendar_read".into(),
            message: format!("Google Calendar API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Google Calendar error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let items = body["items"].as_array();

    if items.is_none() || items.unwrap().is_empty() {
        return Ok("No events found in the specified range.".into());
    }

    let events = items.unwrap();
    let mut output = format!("Found {} events:\n\n", events.len());

    for (i, event) in events.iter().enumerate() {
        let summary = event["summary"].as_str().unwrap_or("(no title)");
        let start = event["start"]["dateTime"]
            .as_str()
            .or_else(|| event["start"]["date"].as_str())
            .unwrap_or("");
        let end = event["end"]["dateTime"]
            .as_str()
            .or_else(|| event["end"]["date"].as_str())
            .unwrap_or("");
        let location = event["location"].as_str().unwrap_or("");
        let desc = event["description"].as_str().unwrap_or("");

        output.push_str(&format!("{}. **{}**\n", i + 1, summary));
        output.push_str(&format!("   Time: {} → {}\n", start, end));
        if !location.is_empty() {
            output.push_str(&format!("   Location: {}\n", location));
        }
        if !desc.is_empty() {
            output.push_str(&format!("   Description: {}\n", truncate(desc, 150)));
        }

        if let Some(attendees) = event["attendees"].as_array() {
            let names: Vec<&str> = attendees
                .iter()
                .filter_map(|a| a["email"].as_str())
                .take(5)
                .collect();
            if !names.is_empty() {
                output.push_str(&format!("   Attendees: {}\n", names.join(", ")));
            }
        }
        output.push('\n');
    }

    Ok(output)
}

async fn create_google(
    token: &str,
    title: &str,
    start: &str,
    end: &str,
    location: &str,
    description: &str,
    attendees: &[&str],
) -> Result<String> {
    let mut event = serde_json::json!({
        "summary": title,
        "start": { "dateTime": start },
        "end": { "dateTime": end }
    });

    if !location.is_empty() {
        event["location"] = serde_json::json!(location);
    }
    if !description.is_empty() {
        event["description"] = serde_json::json!(description);
    }
    if !attendees.is_empty() {
        let att: Vec<serde_json::Value> = attendees
            .iter()
            .map(|e| serde_json::json!({"email": e}))
            .collect();
        event["attendees"] = serde_json::json!(att);
    }

    let client = reqwest::Client::new();
    let resp = client
        .post("https://www.googleapis.com/calendar/v3/calendars/primary/events")
        .bearer_auth(token)
        .json(&event)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "calendar_write".into(),
            message: format!("Google Calendar create error: {e}"),
        })?;

    if resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let id = body["id"].as_str().unwrap_or("unknown");
        let link = body["htmlLink"].as_str().unwrap_or("");
        Ok(format!(
            "Event created: '{}' (id: {})\n  Link: {}",
            title, id, link
        ))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Calendar create failed ({status}): {body}"))
    }
}

// ---------------------------------------------------------------------------
// Microsoft Graph Calendar
// ---------------------------------------------------------------------------

async fn read_microsoft(
    token: &str,
    time_min: &str,
    time_max: &str,
    max_results: u64,
) -> Result<String> {
    let client = reqwest::Client::new();
    let url = format!(
        "https://graph.microsoft.com/v1.0/me/calendarView?\
         startDateTime={}&endDateTime={}&$top={}&$orderby=start/dateTime&\
         $select=subject,start,end,location,bodyPreview,attendees",
        urlencod(time_min),
        urlencod(time_max),
        max_results
    );

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "calendar_read".into(),
            message: format!("Outlook Calendar API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Outlook Calendar error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let items = body["value"].as_array();

    if items.is_none() || items.unwrap().is_empty() {
        return Ok("No events found in the specified range.".into());
    }

    let events = items.unwrap();
    let mut output = format!("Found {} events:\n\n", events.len());

    for (i, event) in events.iter().enumerate() {
        let subject = event["subject"].as_str().unwrap_or("(no title)");
        let start = event["start"]["dateTime"].as_str().unwrap_or("");
        let end = event["end"]["dateTime"].as_str().unwrap_or("");
        let location = event["location"]["displayName"].as_str().unwrap_or("");
        let preview = event["bodyPreview"].as_str().unwrap_or("");

        output.push_str(&format!("{}. **{}**\n", i + 1, subject));
        output.push_str(&format!("   Time: {} → {}\n", start, end));
        if !location.is_empty() {
            output.push_str(&format!("   Location: {}\n", location));
        }
        if !preview.is_empty() {
            output.push_str(&format!("   Description: {}\n", truncate(preview, 150)));
        }
        output.push('\n');
    }

    Ok(output)
}

async fn create_microsoft(
    token: &str,
    title: &str,
    start: &str,
    end: &str,
    location: &str,
    description: &str,
    attendees: &[&str],
) -> Result<String> {
    let mut event = serde_json::json!({
        "subject": title,
        "start": { "dateTime": start, "timeZone": "UTC" },
        "end": { "dateTime": end, "timeZone": "UTC" }
    });

    if !location.is_empty() {
        event["location"] = serde_json::json!({"displayName": location});
    }
    if !description.is_empty() {
        event["body"] = serde_json::json!({
            "contentType": "Text",
            "content": description
        });
    }
    if !attendees.is_empty() {
        let att: Vec<serde_json::Value> = attendees
            .iter()
            .map(|e| {
                serde_json::json!({
                    "emailAddress": {"address": e},
                    "type": "required"
                })
            })
            .collect();
        event["attendees"] = serde_json::json!(att);
    }

    let client = reqwest::Client::new();
    let resp = client
        .post("https://graph.microsoft.com/v1.0/me/events")
        .bearer_auth(token)
        .json(&event)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "calendar_write".into(),
            message: format!("Outlook Calendar create error: {e}"),
        })?;

    if resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let id = body["id"].as_str().unwrap_or("unknown");
        Ok(format!("Event created: '{}' (id: {})", title, id))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Calendar create failed ({status}): {body}"))
    }
}

fn urlencod(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' | ':' => r.push(c),
            _ => {
                for b in c.to_string().as_bytes() {
                    r.push_str(&format!("%{:02X}", b));
                }
            }
        }
    }
    r
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }
}
