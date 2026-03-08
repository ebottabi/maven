//! Push notification tool via Ntfy.sh or Pushover.
//!
//! `notification_send` — sends a push notification to the user's phone or
//! desktop. Supports title, message, priority, and optional action URLs.
//!
//! Ntfy.sh (default): Free, no account needed, just a topic name.
//! Pushover: Requires API token and user key.
//!
//! Configuration:
//! - `NTFY_TOPIC` — Ntfy.sh topic name (e.g. "my-maven-alerts")
//! - `NTFY_SERVER` — optional custom Ntfy server (default: ntfy.sh)
//! - `PUSHOVER_TOKEN` + `PUSHOVER_USER` — alternative: Pushover credentials

use crate::error::{AgentError, Result};

/// Send a push notification.
pub async fn send(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let title = args["title"].as_str().unwrap_or("Maven Runtime");
    let message = args["message"].as_str().unwrap_or_default();
    let priority = args["priority"].as_str().unwrap_or("default");
    let url = args["url"].as_str().unwrap_or("");

    if message.is_empty() {
        return Ok("Error: 'message' is required".into());
    }

    // Try Ntfy first, then Pushover
    if let Ok(topic) = std::env::var("NTFY_TOPIC") {
        send_ntfy(&topic, title, message, priority, url).await
    } else if let (Ok(token), Ok(user)) = (
        std::env::var("PUSHOVER_TOKEN"),
        std::env::var("PUSHOVER_USER"),
    ) {
        send_pushover(&token, &user, title, message, priority, url).await
    } else {
        Ok("No notification service configured. Set NTFY_TOPIC or PUSHOVER_TOKEN + PUSHOVER_USER in .env".into())
    }
}

async fn send_ntfy(
    topic: &str,
    title: &str,
    message: &str,
    priority: &str,
    url: &str,
) -> Result<String> {
    let server = std::env::var("NTFY_SERVER").unwrap_or_else(|_| "https://ntfy.sh".into());
    let endpoint = format!("{}/{}", server, topic);

    let ntfy_priority = match priority {
        "urgent" | "high" => "5",
        "low" => "2",
        "min" => "1",
        _ => "3",
    };

    let client = reqwest::Client::new();
    let mut req = client
        .post(&endpoint)
        .header("Title", title)
        .header("Priority", ntfy_priority)
        .body(message.to_string());

    if !url.is_empty() {
        req = req.header("Click", url);
    }

    let resp = req.send().await.map_err(|e| AgentError::Tool {
        tool: "notification_send".into(),
        message: format!("Ntfy error: {e}"),
    })?;

    if resp.status().is_success() {
        Ok(format!(
            "Notification sent via Ntfy (topic: {}): {}",
            topic, title
        ))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Ntfy send failed ({status}): {body}"))
    }
}

async fn send_pushover(
    token: &str,
    user: &str,
    title: &str,
    message: &str,
    priority: &str,
    url: &str,
) -> Result<String> {
    let pushover_priority = match priority {
        "urgent" | "high" => "1",
        "low" => "-1",
        "min" => "-2",
        _ => "0",
    };

    let mut params = vec![
        ("token", token.to_string()),
        ("user", user.to_string()),
        ("title", title.to_string()),
        ("message", message.to_string()),
        ("priority", pushover_priority.to_string()),
    ];

    if !url.is_empty() {
        params.push(("url", url.to_string()));
    }

    let client = reqwest::Client::new();
    let resp = client
        .post("https://api.pushover.net/1/messages.json")
        .form(&params)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "notification_send".into(),
            message: format!("Pushover error: {e}"),
        })?;

    if resp.status().is_success() {
        Ok(format!("Notification sent via Pushover: {}", title))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Pushover send failed ({status}): {body}"))
    }
}
