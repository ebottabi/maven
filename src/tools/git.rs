use crate::error::Result;
use std::process::Command;

/// Blocked destructive git operations
const BLOCKED_PATTERNS: &[&str] = &[
    "push --force",
    "push -f ",
    "reset --hard",
    "clean -f",
    "clean -fd",
    "clean -fx",
    "branch -D",
    "checkout -- .",
    "restore .",
];

pub fn execute(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let git_cmd = args["command"].as_str().unwrap_or_default();

    if git_cmd.is_empty() {
        return Ok("Error: 'command' is required (e.g. 'status', 'log --oneline -20')".into());
    }

    // Safety: block destructive operations
    let lower = git_cmd.to_lowercase();
    for pattern in BLOCKED_PATTERNS {
        if lower.contains(pattern) {
            return Ok(format!(
                "Blocked: 'git {git_cmd}' is a destructive operation. Use bash if you need to run this with user confirmation."
            ));
        }
    }

    let output = Command::new("git")
        .args(git_cmd.split_whitespace())
        .output()?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let mut result = String::new();
    if !stdout.is_empty() {
        result.push_str(&stdout);
    }
    if !stderr.is_empty() {
        if !result.is_empty() {
            result.push('\n');
        }
        // git writes non-error info to stderr (e.g. "Already up to date.")
        // Only prefix with [stderr] if the exit code was non-zero
        if !output.status.success() {
            result.push_str("[error] ");
        }
        result.push_str(&stderr);
    }
    if result.is_empty() {
        result = "(no output)".into();
    }

    // Truncate if very long (e.g. large diffs)
    if result.len() > 50_000 {
        result.truncate(50_000);
        result.push_str("\n... (truncated at 50KB)");
    }

    Ok(result)
}
