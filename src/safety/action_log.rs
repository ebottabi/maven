//! Append-only action log for external side effects.
//!
//! Every tool call that produces an external side effect (sends an email,
//! pushes a notification, makes a mutating HTTP request, etc.) is logged
//! here as a JSON-lines entry in `~/.maven-runtime/actions.log`.
//!
//! The log is append-only — entries are never modified or deleted. This
//! provides an immutable audit trail of everything the agent has done
//! to the outside world.

use chrono::Utc;
use serde::Serialize;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Tools that produce external side effects and should be logged.
/// This list grows as new tools are added in Phase 2+.
const SIDE_EFFECT_TOOLS: &[&str] = &[
    "bash",              // Can do anything — always log
    "http_request",      // Outbound HTTP
    "git",               // Repository mutations
    "write_file",        // Filesystem writes
    "code_edit",         // Filesystem edits
    "email_send",        // Sends real emails
    "calendar_write",    // Creates calendar events
    "task_create",       // Creates tasks
    "notification_send", // Sends push notifications
    "code_execute",      // Executes arbitrary code
    "file_generate",     // Creates output files
    "browser_open",      // Opens URLs in headless browser
    "browser_action",    // Interacts with browser pages
];

/// A single log entry in the action log.
#[derive(Debug, Serialize)]
struct ActionEntry {
    /// ISO 8601 timestamp.
    timestamp: String,
    /// Tool that was called.
    tool: String,
    /// Abbreviated summary of the arguments (max 200 chars).
    args_summary: String,
    /// Whether the tool call succeeded.
    success: bool,
    /// Brief result or error message (max 200 chars).
    result_summary: String,
}

/// Logger that appends to the actions.log file.
pub struct ActionLogger {
    log_path: PathBuf,
}

impl ActionLogger {
    /// Create a logger pointing at `<base>/actions.log`.
    pub fn new(base: &Path) -> Self {
        Self {
            log_path: base.join("actions.log"),
        }
    }

    /// Returns true if the given tool name is a side-effect tool that should
    /// be logged. Call this to decide whether to log a tool invocation.
    pub fn is_side_effect_tool(tool_name: &str) -> bool {
        SIDE_EFFECT_TOOLS.contains(&tool_name)
    }

    /// Append a log entry for a completed tool call. Silently ignores write
    /// errors — logging should never break the agent loop.
    pub fn log(
        &self,
        tool: &str,
        args_summary: &str,
        success: bool,
        result_summary: &str,
    ) {
        let entry = ActionEntry {
            timestamp: Utc::now().to_rfc3339(),
            tool: tool.to_string(),
            args_summary: truncate(args_summary, 200),
            success,
            result_summary: truncate(result_summary, 200),
        };

        let line = match serde_json::to_string(&entry) {
            Ok(json) => json,
            Err(_) => return,
        };

        let result = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
            .and_then(|mut f| writeln!(f, "{}", line));

        if let Err(e) = result {
            tracing::debug!(error = %e, "Failed to write action log");
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &s[..end])
    }
}
