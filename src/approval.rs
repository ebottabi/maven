//! Approval queue for side-effect actions.
//!
//! When the agent wants to perform a high-stakes action (e.g. sending an email
//! to an external contact, creating a calendar event), it can propose the action
//! instead of executing it immediately. The proposal is saved as a JSON file in
//! `~/.maven-runtime/pending/` and the user reviews it via CLI commands.
//!
//! CLI: `/pending` (list), `/approve <id>` (execute), `/reject <id>` (discard)
//!
//! The agent uses the `propose_action` tool to queue actions.

use crate::error::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A queued action proposal awaiting user approval.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proposal {
    /// Unique proposal ID (e.g. "pending_abc12345").
    pub id: String,
    /// Tool that would be called.
    pub tool: String,
    /// JSON arguments for the tool call.
    pub arguments: String,
    /// Human-readable summary of what the action does.
    pub summary: String,
    /// Why the agent wants to perform this action.
    pub reason: String,
    /// pending, approved, rejected
    pub status: String,
    pub created_at: String,
    #[serde(default)]
    pub resolved_at: Option<String>,
}

/// Directory for pending proposals.
fn pending_dir(base: &Path) -> std::path::PathBuf {
    let dir = base.join("pending");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

// ---------------------------------------------------------------------------
// Tool implementation
// ---------------------------------------------------------------------------

/// Agent tool: propose an action for user approval instead of executing directly.
pub fn propose(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let tool = args["tool"].as_str().unwrap_or_default();
    let tool_arguments = args["arguments"]
        .as_str()
        .or_else(|| {
            // If arguments is an object, serialize it
            if args["arguments"].is_object() {
                None // handled below
            } else {
                None
            }
        })
        .unwrap_or_default();

    // Handle arguments as either string or object
    let tool_arguments = if tool_arguments.is_empty() && args["arguments"].is_object() {
        serde_json::to_string(&args["arguments"]).unwrap_or_default()
    } else {
        tool_arguments.to_string()
    };

    let summary = args["summary"].as_str().unwrap_or_default();
    let reason = args["reason"].as_str().unwrap_or("");

    if tool.is_empty() || summary.is_empty() {
        return Ok("Error: 'tool', and 'summary' are required".into());
    }

    let now = Utc::now();
    let id = format!("pending_{}", &uuid::Uuid::new_v4().to_string()[..8]);

    let proposal = Proposal {
        id: id.clone(),
        tool: tool.to_string(),
        arguments: tool_arguments,
        summary: summary.to_string(),
        reason: reason.to_string(),
        status: "pending".into(),
        created_at: now.to_rfc3339(),
        resolved_at: None,
    };

    let dir = pending_dir(&base);
    let path = dir.join(format!("{}.json", id));
    if let Ok(json) = serde_json::to_string_pretty(&proposal) {
        let _ = std::fs::write(&path, json);
    }

    Ok(format!(
        "Action proposed for approval (id: {}).\n\
         Tool: {}\n\
         Summary: {}\n\
         The user will review this via /pending and can /approve or /reject it.",
        id, tool, summary
    ))
}

// ---------------------------------------------------------------------------
// CLI operations
// ---------------------------------------------------------------------------

/// List all pending proposals.
pub fn list_pending(base: &Path) -> String {
    let proposals = load_pending(base);

    if proposals.is_empty() {
        return "No pending actions.".into();
    }

    let mut output = format!("Pending actions ({}):\n\n", proposals.len());
    for (i, p) in proposals.iter().enumerate() {
        output.push_str(&format!(
            "  {}. [{}] {}\n     Tool: {} | Created: {}\n",
            i + 1,
            p.id,
            p.summary,
            p.tool,
            &p.created_at[..19], // Trim timezone
        ));
        if !p.reason.is_empty() {
            output.push_str(&format!("     Reason: {}\n", p.reason));
        }
        output.push('\n');
    }
    output.push_str("  Use /approve <id> or /reject <id>\n");
    output
}

/// Approve a proposal and execute the tool call.
pub async fn approve(base: &Path, id: &str) -> String {
    let dir = pending_dir(base);
    let path = dir.join(format!("{}.json", id));

    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return format!("No pending action found with id '{}'", id),
    };

    let mut proposal: Proposal = match serde_json::from_str(&content) {
        Ok(p) => p,
        Err(_) => return "Failed to parse proposal file.".into(),
    };

    if proposal.status != "pending" {
        return format!("Action '{}' is already {}", id, proposal.status);
    }

    // Execute the tool call
    let result = crate::tools::execute(&proposal.tool, &proposal.arguments).await;

    let result_msg = match result {
        Ok(output) => {
            proposal.status = "approved".into();
            proposal.resolved_at = Some(Utc::now().to_rfc3339());
            format!("Approved and executed: {}\n\nResult:\n{}", proposal.summary, output)
        }
        Err(e) => {
            proposal.status = "approved".into();
            proposal.resolved_at = Some(Utc::now().to_rfc3339());
            format!("Approved but execution failed: {}", e)
        }
    };

    // Update the proposal file
    if let Ok(json) = serde_json::to_string_pretty(&proposal) {
        let _ = std::fs::write(&path, json);
    }

    result_msg
}

/// Reject a proposal.
pub fn reject(base: &Path, id: &str, reason: &str) -> String {
    let dir = pending_dir(base);
    let path = dir.join(format!("{}.json", id));

    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return format!("No pending action found with id '{}'", id),
    };

    let mut proposal: Proposal = match serde_json::from_str(&content) {
        Ok(p) => p,
        Err(_) => return "Failed to parse proposal file.".into(),
    };

    if proposal.status != "pending" {
        return format!("Action '{}' is already {}", id, proposal.status);
    }

    proposal.status = "rejected".into();
    proposal.resolved_at = Some(Utc::now().to_rfc3339());

    if let Ok(json) = serde_json::to_string_pretty(&proposal) {
        let _ = std::fs::write(&path, json);
    }

    let reason_msg = if reason.is_empty() {
        String::new()
    } else {
        format!(" Reason: {}", reason)
    };
    format!("Rejected: {}.{}", proposal.summary, reason_msg)
}

/// Approve all pending proposals.
pub async fn approve_all(base: &Path) -> String {
    let proposals = load_pending(base);
    if proposals.is_empty() {
        return "No pending actions to approve.".into();
    }

    let mut results = Vec::new();
    for p in &proposals {
        let result = approve(base, &p.id).await;
        results.push(result);
    }

    results.join("\n---\n")
}

/// Remove resolved proposals older than 7 days.
#[allow(dead_code)]
pub fn cleanup(base: &Path) {
    let dir = pending_dir(base);
    let cutoff = Utc::now() - chrono::Duration::days(7);

    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if let Ok(content) = std::fs::read_to_string(entry.path()) {
                if let Ok(proposal) = serde_json::from_str::<Proposal>(&content) {
                    if proposal.status != "pending" {
                        if let Some(ref resolved) = proposal.resolved_at {
                            if let Ok(resolved_time) =
                                chrono::DateTime::parse_from_rfc3339(resolved)
                            {
                                if resolved_time < cutoff {
                                    let _ = std::fs::remove_file(entry.path());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Load all pending (unresolved) proposals.
fn load_pending(base: &Path) -> Vec<Proposal> {
    let dir = pending_dir(base);
    let mut proposals = Vec::new();

    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(proposal) = serde_json::from_str::<Proposal>(&content) {
                        if proposal.status == "pending" {
                            proposals.push(proposal);
                        }
                    }
                }
            }
        }
    }

    proposals.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    proposals
}
