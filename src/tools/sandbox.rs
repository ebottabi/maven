//! Code execution sandbox — run Python or JavaScript code safely.
//!
//! `code_execute` — takes source code and a language (python/javascript),
//! executes it in a subprocess with a timeout, and returns stdout/stderr.
//!
//! Safety measures:
//! - 30-second execution timeout (configurable)
//! - Output truncated to 50KB to prevent memory exhaustion
//! - Runs as a subprocess (not in-process)
//!
//! For stronger isolation, set `SANDBOX_DOCKER=true` in .env to run code
//! inside a Docker container with no network access.

use crate::error::{AgentError, Result};
use std::process::Stdio;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const MAX_OUTPUT_BYTES: usize = 50_000;

/// Execute code in a sandboxed subprocess.
pub async fn execute(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let code = args["code"].as_str().unwrap_or_default();
    let language = args["language"].as_str().unwrap_or("python");
    let timeout_secs = args["timeout"].as_u64().unwrap_or(DEFAULT_TIMEOUT_SECS).min(60);

    if code.is_empty() {
        return Ok("Error: 'code' is required".into());
    }

    let use_docker = std::env::var("SANDBOX_DOCKER")
        .map(|v| v == "true" || v == "1")
        .unwrap_or(false);

    if use_docker {
        execute_docker(code, language, timeout_secs).await
    } else {
        execute_local(code, language, timeout_secs).await
    }
}

/// Execute code directly via local interpreter with timeout.
async fn execute_local(code: &str, language: &str, timeout_secs: u64) -> Result<String> {
    let (cmd, args) = match language {
        "python" | "python3" => ("python3", vec!["-c", code]),
        "javascript" | "js" | "node" => ("node", vec!["-e", code]),
        other => return Ok(format!("Unsupported language: {other}. Use 'python' or 'javascript'.")),
    };

    let child = tokio::process::Command::new(cmd)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| AgentError::Tool {
            tool: "code_execute".into(),
            message: format!("Failed to spawn {cmd}: {e}. Is {cmd} installed?"),
        })?;

    let timeout = std::time::Duration::from_secs(timeout_secs);
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let exit_code = output.status.code().unwrap_or(-1);

            let mut result = String::new();
            if !stdout.is_empty() {
                result.push_str(&truncate(&stdout, MAX_OUTPUT_BYTES));
            }
            if !stderr.is_empty() {
                if !result.is_empty() {
                    result.push_str("\n--- stderr ---\n");
                }
                result.push_str(&truncate(&stderr, MAX_OUTPUT_BYTES));
            }
            if result.is_empty() {
                result = format!("(no output, exit code: {exit_code})");
            } else if exit_code != 0 {
                result.push_str(&format!("\n\nExit code: {exit_code}"));
            }

            Ok(result)
        }
        Ok(Err(e)) => Ok(format!("Execution error: {e}")),
        Err(_) => Ok(format!(
            "Execution timed out after {timeout_secs} seconds. \
             Consider optimizing the code or increasing the timeout."
        )),
    }
}

/// Execute code inside a Docker container with no network access.
async fn execute_docker(code: &str, language: &str, timeout_secs: u64) -> Result<String> {
    let (image, cmd_args) = match language {
        "python" | "python3" => ("python:3.12-slim", vec!["python3", "-c", code]),
        "javascript" | "js" | "node" => ("node:20-slim", vec!["node", "-e", code]),
        other => return Ok(format!("Unsupported language: {other}. Use 'python' or 'javascript'.")),
    };

    let mut docker_args = vec![
        "run",
        "--rm",
        "--network=none",        // No network access
        "--memory=256m",         // 256MB memory limit
        "--cpus=1",              // 1 CPU core
        "--read-only",           // Read-only filesystem
        "--tmpfs=/tmp:size=64m", // Writable /tmp
        image,
    ];
    docker_args.extend(cmd_args.iter().map(|s| *s));

    let child = tokio::process::Command::new("docker")
        .args(&docker_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| AgentError::Tool {
            tool: "code_execute".into(),
            message: format!("Failed to spawn docker: {e}. Is Docker installed and running?"),
        })?;

    let timeout = std::time::Duration::from_secs(timeout_secs + 10); // extra time for container startup
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let exit_code = output.status.code().unwrap_or(-1);

            let mut result = String::new();
            if !stdout.is_empty() {
                result.push_str(&truncate(&stdout, MAX_OUTPUT_BYTES));
            }
            if !stderr.is_empty() {
                if !result.is_empty() {
                    result.push_str("\n--- stderr ---\n");
                }
                result.push_str(&truncate(&stderr, MAX_OUTPUT_BYTES));
            }
            if result.is_empty() {
                result = format!("(no output, exit code: {exit_code})");
            } else if exit_code != 0 {
                result.push_str(&format!("\n\nExit code: {exit_code}"));
            }

            Ok(result)
        }
        Ok(Err(e)) => Ok(format!("Docker execution error: {e}")),
        Err(_) => Ok(format!(
            "Docker execution timed out after {} seconds.",
            timeout_secs + 10
        )),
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
        format!("{}...\n(output truncated at {} bytes)", &s[..end], max)
    }
}
