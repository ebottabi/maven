//! Task management tools — list and create tasks via Google Tasks or Microsoft To Do.
//!
//! `task_list` — lists tasks from the default task list, with optional
//! filtering by status (completed/incomplete).
//!
//! `task_create` — creates a new task with title, optional notes/due date.
//!
//! Auto-detects available OAuth provider (Google or Microsoft).

use crate::auth::{self, Provider};
use crate::error::{AgentError, Result};

const NO_AUTH: &str =
    "No task credentials found. Run /auth google or /auth microsoft first.";

/// List tasks from the default task list.
pub async fn list(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "task_list".into(),
            message: NO_AUTH.into(),
        })?;

    let max_results = args["max_results"].as_u64().unwrap_or(20).min(100);
    let show_completed = args["show_completed"].as_bool().unwrap_or(false);

    match provider {
        Provider::Google => list_google(&token, max_results, show_completed).await,
        Provider::Microsoft => list_microsoft(&token, max_results, show_completed).await,
    }
}

/// Create a new task in the default task list.
pub async fn create(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "task_create".into(),
            message: NO_AUTH.into(),
        })?;

    let title = args["title"].as_str().unwrap_or_default();
    let notes = args["notes"].as_str().unwrap_or("");
    let due = args["due"].as_str().unwrap_or("");

    if title.is_empty() {
        return Ok("Error: 'title' is required".into());
    }

    match provider {
        Provider::Google => create_google(&token, title, notes, due).await,
        Provider::Microsoft => create_microsoft(&token, title, notes, due).await,
    }
}

// ---------------------------------------------------------------------------
// Google Tasks
// ---------------------------------------------------------------------------

async fn list_google(token: &str, max_results: u64, show_completed: bool) -> Result<String> {
    let client = reqwest::Client::new();

    // First get the default task list ID
    let lists_resp = client
        .get("https://tasks.googleapis.com/tasks/v1/users/@me/lists")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "task_list".into(),
            message: format!("Google Tasks API error: {e}"),
        })?;

    if !lists_resp.status().is_success() {
        let status = lists_resp.status();
        let body = lists_resp.text().await.unwrap_or_default();
        return Ok(format!("Google Tasks error ({status}): {body}"));
    }

    let lists_body: serde_json::Value = lists_resp.json().await.unwrap_or_default();
    let list_id = lists_body["items"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|l| l["id"].as_str())
        .unwrap_or("@default");

    // Fetch tasks from the default list
    let mut url = format!(
        "https://tasks.googleapis.com/tasks/v1/lists/{}/tasks?maxResults={}",
        list_id, max_results
    );
    if show_completed {
        url.push_str("&showCompleted=true");
    }

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "task_list".into(),
            message: format!("Google Tasks API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Google Tasks error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let tasks = body["items"].as_array();

    if tasks.is_none() || tasks.unwrap().is_empty() {
        return Ok("No tasks found.".into());
    }

    let tasks = tasks.unwrap();
    let mut output = format!("Found {} tasks:\n\n", tasks.len());

    for (i, task) in tasks.iter().enumerate() {
        let title = task["title"].as_str().unwrap_or("(untitled)");
        let status = task["status"].as_str().unwrap_or("needsAction");
        let due = task["due"].as_str().unwrap_or("");
        let notes = task["notes"].as_str().unwrap_or("");
        let check = if status == "completed" { "[x]" } else { "[ ]" };

        output.push_str(&format!("{}. {} {}", i + 1, check, title));
        if !due.is_empty() {
            output.push_str(&format!(" (due: {})", due));
        }
        output.push('\n');
        if !notes.is_empty() {
            output.push_str(&format!("   Notes: {}\n", truncate(notes, 100)));
        }
    }

    Ok(output)
}

async fn create_google(token: &str, title: &str, notes: &str, due: &str) -> Result<String> {
    let client = reqwest::Client::new();

    let mut task = serde_json::json!({ "title": title });
    if !notes.is_empty() {
        task["notes"] = serde_json::json!(notes);
    }
    if !due.is_empty() {
        // Google Tasks expects RFC 3339 date for due
        task["due"] = serde_json::json!(due);
    }

    let resp = client
        .post("https://tasks.googleapis.com/tasks/v1/lists/@default/tasks")
        .bearer_auth(token)
        .json(&task)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "task_create".into(),
            message: format!("Google Tasks create error: {e}"),
        })?;

    if resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let id = body["id"].as_str().unwrap_or("unknown");
        Ok(format!("Task created: '{}' (id: {})", title, id))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Task create failed ({status}): {body}"))
    }
}

// ---------------------------------------------------------------------------
// Microsoft To Do
// ---------------------------------------------------------------------------

async fn list_microsoft(
    token: &str,
    max_results: u64,
    show_completed: bool,
) -> Result<String> {
    let client = reqwest::Client::new();

    // Get the default task list
    let lists_resp = client
        .get("https://graph.microsoft.com/v1.0/me/todo/lists")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "task_list".into(),
            message: format!("Microsoft To Do API error: {e}"),
        })?;

    if !lists_resp.status().is_success() {
        let status = lists_resp.status();
        let body = lists_resp.text().await.unwrap_or_default();
        return Ok(format!("Microsoft To Do error ({status}): {body}"));
    }

    let lists_body: serde_json::Value = lists_resp.json().await.unwrap_or_default();
    let list_id = lists_body["value"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|l| l["id"].as_str())
        .unwrap_or_default();

    if list_id.is_empty() {
        return Ok("No task lists found.".into());
    }

    let mut url = format!(
        "https://graph.microsoft.com/v1.0/me/todo/lists/{}/tasks?$top={}",
        list_id, max_results
    );
    if !show_completed {
        url.push_str("&$filter=status ne 'completed'");
    }

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "task_list".into(),
            message: format!("Microsoft To Do API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Microsoft To Do error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let tasks = body["value"].as_array();

    if tasks.is_none() || tasks.unwrap().is_empty() {
        return Ok("No tasks found.".into());
    }

    let tasks = tasks.unwrap();
    let mut output = format!("Found {} tasks:\n\n", tasks.len());

    for (i, task) in tasks.iter().enumerate() {
        let title = task["title"].as_str().unwrap_or("(untitled)");
        let status = task["status"].as_str().unwrap_or("notStarted");
        let due = task["dueDateTime"]["dateTime"].as_str().unwrap_or("");
        let body_content = task["body"]["content"].as_str().unwrap_or("");
        let check = if status == "completed" { "[x]" } else { "[ ]" };

        output.push_str(&format!("{}. {} {}", i + 1, check, title));
        if !due.is_empty() {
            output.push_str(&format!(" (due: {})", due));
        }
        output.push('\n');
        if !body_content.is_empty() {
            output.push_str(&format!("   Notes: {}\n", truncate(body_content, 100)));
        }
    }

    Ok(output)
}

async fn create_microsoft(token: &str, title: &str, notes: &str, due: &str) -> Result<String> {
    let client = reqwest::Client::new();

    let mut task = serde_json::json!({ "title": title });
    if !notes.is_empty() {
        task["body"] = serde_json::json!({
            "contentType": "text",
            "content": notes
        });
    }
    if !due.is_empty() {
        task["dueDateTime"] = serde_json::json!({
            "dateTime": due,
            "timeZone": "UTC"
        });
    }

    // Get default list ID first
    let lists_resp = client
        .get("https://graph.microsoft.com/v1.0/me/todo/lists")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "task_create".into(),
            message: format!("Microsoft To Do API error: {e}"),
        })?;

    let lists_body: serde_json::Value = lists_resp.json().await.unwrap_or_default();
    let list_id = lists_body["value"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|l| l["id"].as_str())
        .unwrap_or_default();

    if list_id.is_empty() {
        return Ok("No task lists found. Cannot create task.".into());
    }

    let resp = client
        .post(format!(
            "https://graph.microsoft.com/v1.0/me/todo/lists/{}/tasks",
            list_id
        ))
        .bearer_auth(token)
        .json(&task)
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "task_create".into(),
            message: format!("Microsoft To Do create error: {e}"),
        })?;

    if resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let id = body["id"].as_str().unwrap_or("unknown");
        Ok(format!("Task created: '{}' (id: {})", title, id))
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok(format!("Task create failed ({status}): {body}"))
    }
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
