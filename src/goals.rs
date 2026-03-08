//! Persistent goal tracking across sessions.
//!
//! Goals represent multi-step objectives that span multiple conversations.
//! They are stored in `~/.maven-runtime/goals.json` and injected into the
//! system prompt on startup so the agent is always aware of ongoing work.
//!
//! Three tools let the agent manage goals:
//! - `goal_create` — create a new goal with title, description, due date
//! - `goal_update` — add progress notes, change status, update fields
//! - `goal_list` — list goals filtered by status

use crate::error::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A persistent goal that spans multiple sessions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Goal {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// active, paused, completed
    pub status: String,
    #[serde(default)]
    pub progress: Vec<ProgressEntry>,
    pub created_at: String,
    #[serde(default)]
    pub due_date: Option<String>,
    pub updated_at: String,
}

/// A single progress note on a goal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEntry {
    pub note: String,
    pub timestamp: String,
}

/// Load goals from `<base>/goals.json`.
pub fn load_goals(base: &Path) -> Vec<Goal> {
    let path = base.join("goals.json");
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str(&content).unwrap_or_default()
}

/// Save goals to `<base>/goals.json`.
fn save_goals(base: &Path, goals: &[Goal]) {
    let path = base.join("goals.json");
    if let Ok(json) = serde_json::to_string_pretty(goals) {
        let _ = std::fs::write(&path, json);
    }
}

// ---------------------------------------------------------------------------
// Tool implementations
// ---------------------------------------------------------------------------

/// Create a new goal. Returns confirmation message.
pub fn create(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let title = args["title"].as_str().unwrap_or_default();
    if title.is_empty() {
        return Ok("Error: 'title' is required".into());
    }

    let description = args["description"].as_str().unwrap_or("").to_string();
    let due_date = args["due_date"].as_str().map(String::from);
    let now = Utc::now().to_rfc3339();
    let id = format!("goal_{}", &uuid::Uuid::new_v4().to_string()[..8]);

    let goal = Goal {
        id: id.clone(),
        title: title.to_string(),
        description,
        status: "active".into(),
        progress: Vec::new(),
        created_at: now.clone(),
        due_date,
        updated_at: now,
    };

    let mut goals = load_goals(&base);
    goals.push(goal);
    save_goals(&base, &goals);

    let due_str = args["due_date"]
        .as_str()
        .map(|d| format!(" (due: {})", d))
        .unwrap_or_default();
    Ok(format!("Goal created: '{}' (id: {}){}", title, id, due_str))
}

/// Update an existing goal — add progress, change status, etc.
pub fn update(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let goal_id = args["id"].as_str().unwrap_or_default();
    if goal_id.is_empty() {
        return Ok("Error: 'id' is required".into());
    }

    let mut goals = load_goals(&base);
    let goal = match goals.iter_mut().find(|g| g.id == goal_id) {
        Some(g) => g,
        None => return Ok(format!("No goal found with id '{}'", goal_id)),
    };

    let now = Utc::now().to_rfc3339();
    let mut changes = Vec::new();

    // Add progress note
    if let Some(note) = args["progress"].as_str() {
        goal.progress.push(ProgressEntry {
            note: note.to_string(),
            timestamp: now.clone(),
        });
        changes.push(format!("added progress: {}", truncate(note, 80)));
    }

    // Change status
    if let Some(status) = args["status"].as_str() {
        match status {
            "active" | "paused" | "completed" => {
                goal.status = status.to_string();
                changes.push(format!("status → {}", status));
            }
            _ => {
                return Ok(format!(
                    "Invalid status '{}'. Use: active, paused, completed",
                    status
                ));
            }
        }
    }

    // Update description
    if let Some(desc) = args["description"].as_str() {
        goal.description = desc.to_string();
        changes.push("updated description".into());
    }

    // Update due date
    if let Some(due) = args["due_date"].as_str() {
        goal.due_date = Some(due.to_string());
        changes.push(format!("due date → {}", due));
    }

    if changes.is_empty() {
        return Ok("No changes specified. Provide 'progress', 'status', 'description', or 'due_date'.".into());
    }

    goal.updated_at = now;
    let title = goal.title.clone();
    save_goals(&base, &goals);

    Ok(format!(
        "Updated goal '{}' ({}): {}",
        title,
        goal_id,
        changes.join(", ")
    ))
}

/// List goals filtered by status.
pub fn list(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let status_filter = args["status"].as_str();
    let goals = load_goals(&base);

    let filtered: Vec<&Goal> = goals
        .iter()
        .filter(|g| status_filter.is_none() || Some(g.status.as_str()) == status_filter)
        .collect();

    if filtered.is_empty() {
        let filter_msg = status_filter
            .map(|s| format!(" with status '{}'", s))
            .unwrap_or_default();
        return Ok(format!("No goals found{}", filter_msg));
    }

    let mut output = format!("Goals ({}):\n\n", filtered.len());

    for goal in &filtered {
        let due = goal
            .due_date
            .as_deref()
            .map(|d| format!(" (due: {})", d))
            .unwrap_or_default();
        let status_badge = match goal.status.as_str() {
            "active" => "[ACTIVE]",
            "paused" => "[PAUSED]",
            "completed" => "[DONE]",
            _ => "[?]",
        };

        output.push_str(&format!(
            "{} **{}**{}\n  ID: {}\n",
            status_badge, goal.title, due, goal.id
        ));

        if !goal.description.is_empty() {
            output.push_str(&format!("  {}\n", truncate(&goal.description, 200)));
        }

        if let Some(last) = goal.progress.last() {
            output.push_str(&format!(
                "  Last progress: {} ({})\n",
                truncate(&last.note, 100),
                &last.timestamp[..10] // Just the date
            ));
        }

        output.push_str(&format!(
            "  Progress entries: {}\n\n",
            goal.progress.len()
        ));
    }

    Ok(output)
}

// ---------------------------------------------------------------------------
// System prompt injection
// ---------------------------------------------------------------------------

/// Generate a section for the system prompt listing active goals.
/// Returns empty string if no active goals exist.
pub fn generate_prompt_section(base: &Path) -> String {
    let goals = load_goals(base);
    let active: Vec<&Goal> = goals.iter().filter(|g| g.status == "active").collect();

    if active.is_empty() {
        return String::new();
    }

    let mut lines = Vec::new();
    lines.push(format!(
        "## Active Goals ({})\nYou have ongoing goals. Consider progress and next steps.\n",
        active.len()
    ));

    for (i, goal) in active.iter().enumerate() {
        let due = goal
            .due_date
            .as_deref()
            .map(|d| format!(" (due: {})", d))
            .unwrap_or_default();
        lines.push(format!("{}. **{}**{}", i + 1, goal.title, due));

        if !goal.description.is_empty() {
            lines.push(format!("   {}", truncate(&goal.description, 150)));
        }

        if let Some(last) = goal.progress.last() {
            lines.push(format!(
                "   Last progress: {} ({})",
                truncate(&last.note, 100),
                &last.timestamp[..10]
            ));
        }
        lines.push(String::new());
    }

    lines.join("\n")
}

/// CLI display of active goals.
pub fn format_goals_summary(base: &Path) -> String {
    let goals = load_goals(base);
    let active: Vec<&Goal> = goals.iter().filter(|g| g.status == "active").collect();

    if active.is_empty() {
        return "No active goals.".into();
    }

    let mut output = format!("Active goals ({}):\n\n", active.len());
    for (i, goal) in active.iter().enumerate() {
        let due = goal
            .due_date
            .as_deref()
            .map(|d| format!(" — due: {}", d))
            .unwrap_or_default();
        let last = goal
            .progress
            .last()
            .map(|p| format!("\n     Last: {}", truncate(&p.note, 80)))
            .unwrap_or_default();
        output.push_str(&format!(
            "  {}. {} [{}]{}{}\n",
            i + 1,
            goal.title,
            goal.id,
            due,
            last
        ));
    }
    output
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
