//! Email tools — read and send email via Gmail API or Microsoft Graph.
//!
//! `email_read` — searches/lists emails with optional query, returns subjects,
//! senders, dates, and body snippets. Supports both Gmail and Outlook.
//!
//! `email_send` — sends an email with to, subject, and body. Gmail uses
//! RFC 2822 MIME encoding; Microsoft Graph uses a JSON payload.
//!
//! Authentication: OAuth 2.0 tokens from the credential vault. The tool
//! auto-detects which provider is available (Google first, then Microsoft).

use crate::auth::{self, Provider};
use crate::error::{AgentError, Result};

const NO_AUTH: &str = "No email credentials found. Run /auth google or /auth microsoft first.";

/// Read/search emails. Supports query filtering, max results, and returns
/// subject, sender, date, and a snippet of each matching message.
pub async fn read(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "email_read".into(),
            message: NO_AUTH.into(),
        })?;

    let query = args["query"].as_str().unwrap_or("");
    let max_results = args["max_results"].as_u64().unwrap_or(10).min(50);

    match provider {
        Provider::Google => read_gmail(&token, query, max_results).await,
        Provider::Microsoft => read_outlook(&token, query, max_results).await,
    }
}

/// Send an email with to, subject, and body (plain text or HTML).
pub async fn send(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "email_send".into(),
            message: NO_AUTH.into(),
        })?;

    let to = args["to"].as_str().unwrap_or_default();
    let subject = args["subject"].as_str().unwrap_or_default();
    let body = args["body"].as_str().unwrap_or_default();
    let cc = args["cc"].as_str().unwrap_or("");
    let is_html = args["html"].as_bool().unwrap_or(false);

    if to.is_empty() || subject.is_empty() {
        return Ok("Error: 'to' and 'subject' are required".into());
    }

    match provider {
        Provider::Google => send_gmail(&token, to, cc, subject, body, is_html).await,
        Provider::Microsoft => send_outlook(&token, to, cc, subject, body, is_html).await,
    }
}

// ---------------------------------------------------------------------------
// Gmail implementation
// ---------------------------------------------------------------------------

async fn read_gmail(token: &str, query: &str, max_results: u64) -> Result<String> {
    let client = reqwest::Client::new();

    // Step 1: List message IDs matching the query
    let mut url = format!(
        "https://gmail.googleapis.com/gmail/v1/users/me/messages?maxResults={}",
        max_results
    );
    if !query.is_empty() {
        url.push_str(&format!("&q={}", urlencod(query)));
    }

    let list_resp = client
        .get(&url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "email_read".into(),
            message: format!("Gmail API error: {e}"),
        })?;

    if !list_resp.status().is_success() {
        let status = list_resp.status();
        let body = list_resp.text().await.unwrap_or_default();
        return Ok(format!("Gmail API error ({status}): {body}"));
    }

    let list_body: serde_json::Value = list_resp.json().await.unwrap_or_default();
    let messages = list_body["messages"].as_array();

    if messages.is_none() || messages.unwrap().is_empty() {
        return Ok(format!("No emails found{}", if query.is_empty() { "" } else { " matching query" }));
    }

    let msg_ids: Vec<&str> = messages
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();

    // Step 2: Fetch each message's metadata
    let mut output = format!("Found {} emails:\n\n", msg_ids.len());

    for (i, msg_id) in msg_ids.iter().enumerate() {
        let msg_url = format!(
            "https://gmail.googleapis.com/gmail/v1/users/me/messages/{}?format=metadata&metadataHeaders=Subject&metadataHeaders=From&metadataHeaders=Date",
            msg_id
        );
        let msg_resp = client.get(&msg_url).bearer_auth(token).send().await;
        if let Ok(resp) = msg_resp {
            if let Ok(msg) = resp.json::<serde_json::Value>().await {
                let headers = msg["payload"]["headers"].as_array();
                let mut subject = "";
                let mut from = "";
                let mut date = "";

                if let Some(hdrs) = headers {
                    for h in hdrs {
                        match h["name"].as_str().unwrap_or("") {
                            "Subject" => subject = h["value"].as_str().unwrap_or("(no subject)"),
                            "From" => from = h["value"].as_str().unwrap_or(""),
                            "Date" => date = h["value"].as_str().unwrap_or(""),
                            _ => {}
                        }
                    }
                }

                let snippet = msg["snippet"].as_str().unwrap_or("");
                output.push_str(&format!(
                    "{}. **{}**\n   From: {} | Date: {}\n   {}\n\n",
                    i + 1,
                    subject,
                    from,
                    date,
                    truncate(snippet, 200)
                ));
            }
        }
    }

    Ok(output)
}

async fn send_gmail(
    token: &str,
    to: &str,
    cc: &str,
    subject: &str,
    body: &str,
    is_html: bool,
) -> Result<String> {
    use base64::Engine;

    let content_type = if is_html { "text/html" } else { "text/plain" };
    let mut mime = format!(
        "To: {to}\r\nSubject: {subject}\r\nContent-Type: {content_type}; charset=utf-8\r\n"
    );
    if !cc.is_empty() {
        mime.push_str(&format!("Cc: {cc}\r\n"));
    }
    mime.push_str(&format!("\r\n{body}"));

    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mime.as_bytes());

    let client = reqwest::Client::new();
    let resp = client
        .post("https://gmail.googleapis.com/gmail/v1/users/me/messages/send")
        .bearer_auth(token)
        .json(&serde_json::json!({ "raw": raw }))
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "email_send".into(),
            message: format!("Gmail send error: {e}"),
        })?;

    if resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let id = body["id"].as_str().unwrap_or("unknown");
        Ok(format!("Email sent successfully (id: {id}) to {to}"))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Gmail send failed ({status}): {body}"))
    }
}

// ---------------------------------------------------------------------------
// Microsoft Graph implementation
// ---------------------------------------------------------------------------

async fn read_outlook(token: &str, query: &str, max_results: u64) -> Result<String> {
    let client = reqwest::Client::new();

    let mut url = format!(
        "https://graph.microsoft.com/v1.0/me/messages?$top={}&$select=subject,from,receivedDateTime,bodyPreview&$orderby=receivedDateTime desc",
        max_results
    );
    if !query.is_empty() {
        url.push_str(&format!("&$search=\"{}\"", query.replace('"', "")));
    }

    let resp = client
        .get(&url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "email_read".into(),
            message: format!("Outlook API error: {e}"),
        })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Outlook API error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let messages = body["value"].as_array();

    if messages.is_none() || messages.unwrap().is_empty() {
        return Ok("No emails found".into());
    }

    let msgs = messages.unwrap();
    let mut output = format!("Found {} emails:\n\n", msgs.len());

    for (i, msg) in msgs.iter().enumerate() {
        let subject = msg["subject"].as_str().unwrap_or("(no subject)");
        let from = msg["from"]["emailAddress"]["address"]
            .as_str()
            .unwrap_or("unknown");
        let from_name = msg["from"]["emailAddress"]["name"]
            .as_str()
            .unwrap_or("");
        let date = msg["receivedDateTime"].as_str().unwrap_or("");
        let preview = msg["bodyPreview"].as_str().unwrap_or("");

        output.push_str(&format!(
            "{}. **{}**\n   From: {} <{}> | Date: {}\n   {}\n\n",
            i + 1,
            subject,
            from_name,
            from,
            date,
            truncate(preview, 200)
        ));
    }

    Ok(output)
}

async fn send_outlook(
    token: &str,
    to: &str,
    cc: &str,
    subject: &str,
    body: &str,
    is_html: bool,
) -> Result<String> {
    let content_type = if is_html { "HTML" } else { "Text" };

    let to_recipients: Vec<serde_json::Value> = to
        .split(',')
        .map(|addr| {
            serde_json::json!({
                "emailAddress": { "address": addr.trim() }
            })
        })
        .collect();

    let mut payload = serde_json::json!({
        "message": {
            "subject": subject,
            "body": {
                "contentType": content_type,
                "content": body
            },
            "toRecipients": to_recipients
        }
    });

    if !cc.is_empty() {
        let cc_recipients: Vec<serde_json::Value> = cc
            .split(',')
            .map(|addr| {
                serde_json::json!({
                    "emailAddress": { "address": addr.trim() }
                })
            })
            .collect();
        payload["message"]["ccRecipients"] = serde_json::json!(cc_recipients);
    }

    let client = reqwest::Client::new();
    let resp = client
        .post("https://graph.microsoft.com/v1.0/me/sendMail")
        .bearer_auth(token)
        .json(&payload)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "email_send".into(),
            message: format!("Outlook send error: {e}"),
        })?;

    if resp.status().is_success() || resp.status() == 202 {
        Ok(format!("Email sent successfully to {to}"))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Outlook send failed ({status}): {body}"))
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn urlencod(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => result.push(c),
            _ => {
                for byte in c.to_string().as_bytes() {
                    result.push_str(&format!("%{:02X}", byte));
                }
            }
        }
    }
    result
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
