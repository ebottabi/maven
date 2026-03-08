//! General-purpose probe system for tool execution.
//!
//! "Probe first, then execute" — a lightweight validation step before
//! committing to the full tool action. The probe catches errors early
//! (bad SQL, missing files, unreachable URLs) without the cost of a
//! full execution.
//!
//! Probing is domain-agnostic: each probeable tool defines its own
//! probe strategy. The bandit system learns whether probing improves
//! outcomes per request_type.

use std::time::Instant;

/// Result of a probe attempt
#[derive(Debug)]
pub enum ProbeResult {
    /// Probe passed — safe to proceed with full execution
    Pass {
        detail: String,
        duration_ms: u128,
    },
    /// Probe failed — skip full execution, return error to LLM
    Fail {
        detail: String,
        duration_ms: u128,
    },
    /// This tool/invocation doesn't support probing
    NotApplicable,
}

/// List of tools that support probing
const PROBEABLE_TOOLS: &[&str] = &[
    "clickhouse_query",
    "bash",
    "write_file",
    "code_edit",
    "git",
    "http_request",
    "web_fetch",
];

/// Check if a tool supports probing
pub fn is_probeable(tool: &str) -> bool {
    PROBEABLE_TOOLS.contains(&tool)
}

/// Run a probe for the given tool and arguments.
/// Returns None if the tool doesn't support probing.
pub async fn probe(tool: &str, arguments: &str) -> Option<ProbeResult> {
    match tool {
        "clickhouse_query" => Some(probe_clickhouse(arguments).await),
        "bash" => Some(probe_bash(arguments)),
        "write_file" => Some(probe_write_file(arguments)),
        "code_edit" => Some(probe_code_edit(arguments)),
        "git" => Some(probe_git(arguments)),
        "http_request" => Some(probe_http_request(arguments).await),
        "web_fetch" => Some(probe_web_fetch(arguments).await),
        _ => None,
    }
}

// ── clickhouse_query ──────────────────────────────────────────────
// Run the query with LIMIT 10 to validate syntax and schema.

async fn probe_clickhouse(arguments: &str) -> ProbeResult {
    let args: serde_json::Value = match serde_json::from_str(arguments) {
        Ok(v) => v,
        Err(_) => return ProbeResult::NotApplicable,
    };
    let sql = match args["sql"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };

    // Skip probe if query already has a small LIMIT (≤10)
    let upper = sql.to_uppercase();
    if let Some(pos) = upper.rfind("LIMIT") {
        let after = sql[pos + 5..].trim();
        if let Some(n) = after
            .split_whitespace()
            .next()
            .and_then(|s| s.trim_matches(|c: char| !c.is_ascii_digit()).parse::<usize>().ok())
        {
            if n <= 10 {
                return ProbeResult::NotApplicable;
            }
        }
    }

    let start = Instant::now();
    match super::clickhouse_test_query(sql).await {
        Ok((rows, ms)) => ProbeResult::Pass {
            detail: format!("{rows} rows in probe query"),
            duration_ms: ms.max(start.elapsed().as_millis()),
        },
        Err(err) => ProbeResult::Fail {
            detail: format!("Query probe (LIMIT 10) failed: {err}"),
            duration_ms: start.elapsed().as_millis(),
        },
    }
}

// ── bash ──────────────────────────────────────────────────────────
// Check command targets: file existence for rm/mv/cp, basic validation.

fn probe_bash(arguments: &str) -> ProbeResult {
    let args: serde_json::Value = match serde_json::from_str(arguments) {
        Ok(v) => v,
        Err(_) => return ProbeResult::NotApplicable,
    };
    let cmd = match args["command"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };

    let start = Instant::now();
    let lower = cmd.to_lowercase();

    // Check file-targeting commands: rm, mv, cp — verify targets exist
    for prefix in &["rm ", "rm -", "mv ", "cp "] {
        if lower.starts_with(prefix) || lower.contains(&format!(" && {prefix}")) || lower.contains(&format!("; {prefix}")) {
            // Extract file arguments (skip flags starting with -)
            let parts: Vec<&str> = cmd.split_whitespace().collect();
            let files: Vec<&str> = parts.iter()
                .skip(1) // skip the command itself
                .filter(|p| !p.starts_with('-'))
                .copied()
                .collect();

            for file in &files {
                // Skip globs and special patterns
                if file.contains('*') || file.contains('?') || file.contains('{') {
                    continue;
                }
                let path = std::path::Path::new(file);
                if !path.exists() {
                    return ProbeResult::Fail {
                        detail: format!("Target does not exist: {file}"),
                        duration_ms: start.elapsed().as_millis(),
                    };
                }
            }

            if !files.is_empty() {
                return ProbeResult::Pass {
                    detail: format!("All targets exist ({} files)", files.len()),
                    duration_ms: start.elapsed().as_millis(),
                };
            }
        }
    }

    // No specific probe strategy for this bash command
    ProbeResult::NotApplicable
}

// ── write_file ────────────────────────────────────────────────────
// Check if target file already exists (overwrite warning).

fn probe_write_file(arguments: &str) -> ProbeResult {
    let args: serde_json::Value = match serde_json::from_str(arguments) {
        Ok(v) => v,
        Err(_) => return ProbeResult::NotApplicable,
    };
    let path = match args["path"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };

    let start = Instant::now();
    let target = std::path::Path::new(path);

    if target.exists() {
        let size = std::fs::metadata(target)
            .map(|m| m.len())
            .unwrap_or(0);
        ProbeResult::Pass {
            detail: format!("File exists ({} bytes), will overwrite", size),
            duration_ms: start.elapsed().as_millis(),
        }
    } else {
        // Check parent directory
        if let Some(parent) = target.parent() {
            if !parent.exists() {
                ProbeResult::Pass {
                    detail: format!("Parent directory will be created: {}", parent.display()),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else {
                ProbeResult::Pass {
                    detail: "New file, parent directory exists".into(),
                    duration_ms: start.elapsed().as_millis(),
                }
            }
        } else {
            ProbeResult::NotApplicable
        }
    }
}

// ── code_edit ─────────────────────────────────────────────────────
// Verify old_text exists in the file and is unique before replacing.

fn probe_code_edit(arguments: &str) -> ProbeResult {
    let args: serde_json::Value = match serde_json::from_str(arguments) {
        Ok(v) => v,
        Err(_) => return ProbeResult::NotApplicable,
    };
    let path = match args["path"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };
    let old_text = match args["old_text"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };
    let replace_all = args["replace_all"].as_bool().unwrap_or(false);

    let start = Instant::now();

    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            return ProbeResult::Fail {
                detail: format!("Cannot read {path}: {e}"),
                duration_ms: start.elapsed().as_millis(),
            }
        }
    };

    if !content.contains(old_text) {
        return ProbeResult::Fail {
            detail: format!("old_text not found in {path}"),
            duration_ms: start.elapsed().as_millis(),
        };
    }

    let count = content.matches(old_text).count();
    if count > 1 && !replace_all {
        return ProbeResult::Fail {
            detail: format!("old_text appears {count} times in {path} (need unique match or replace_all=true)"),
            duration_ms: start.elapsed().as_millis(),
        };
    }

    ProbeResult::Pass {
        detail: format!("{count} match(es) found in {path}"),
        duration_ms: start.elapsed().as_millis(),
    }
}

// ── git ───────────────────────────────────────────────────────────
// Validate refs/branches exist for checkout/diff/show/merge operations.

fn probe_git(arguments: &str) -> ProbeResult {
    let args: serde_json::Value = match serde_json::from_str(arguments) {
        Ok(v) => v,
        Err(_) => return ProbeResult::NotApplicable,
    };
    let git_cmd = match args["command"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };

    let start = Instant::now();
    let parts: Vec<&str> = git_cmd.split_whitespace().collect();
    let subcmd = match parts.first() {
        Some(s) => *s,
        None => return ProbeResult::NotApplicable,
    };

    // For checkout, diff <ref>, show <ref>, merge <ref> — verify ref exists
    match subcmd {
        "checkout" | "switch" | "merge" | "rebase" => {
            // Find the branch/ref argument (skip flags)
            let ref_arg = parts.iter()
                .skip(1)
                .find(|p| !p.starts_with('-'));

            if let Some(ref_name) = ref_arg {
                let output = std::process::Command::new("git")
                    .args(["rev-parse", "--verify", ref_name])
                    .output();

                match output {
                    Ok(o) if o.status.success() => ProbeResult::Pass {
                        detail: format!("Ref '{ref_name}' exists"),
                        duration_ms: start.elapsed().as_millis(),
                    },
                    _ => ProbeResult::Fail {
                        detail: format!("Ref '{ref_name}' not found"),
                        duration_ms: start.elapsed().as_millis(),
                    },
                }
            } else {
                ProbeResult::NotApplicable
            }
        }
        "show" => {
            // Verify the ref in `git show <ref>`
            if let Some(ref_name) = parts.get(1) {
                if !ref_name.starts_with('-') {
                    let output = std::process::Command::new("git")
                        .args(["rev-parse", "--verify", ref_name])
                        .output();

                    match output {
                        Ok(o) if o.status.success() => ProbeResult::Pass {
                            detail: format!("Ref '{ref_name}' exists"),
                            duration_ms: start.elapsed().as_millis(),
                        },
                        _ => ProbeResult::Fail {
                            detail: format!("Ref '{ref_name}' not found"),
                            duration_ms: start.elapsed().as_millis(),
                        },
                    }
                } else {
                    ProbeResult::NotApplicable
                }
            } else {
                ProbeResult::NotApplicable
            }
        }
        _ => ProbeResult::NotApplicable,
    }
}

// ── http_request ──────────────────────────────────────────────────
// HEAD request before mutating methods (POST/PUT/DELETE/PATCH).

async fn probe_http_request(arguments: &str) -> ProbeResult {
    let args: serde_json::Value = match serde_json::from_str(arguments) {
        Ok(v) => v,
        Err(_) => return ProbeResult::NotApplicable,
    };
    let method = args["method"].as_str().unwrap_or("GET").to_uppercase();
    let url = match args["url"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };

    // Only probe before mutating methods
    if method == "GET" || method == "HEAD" {
        return ProbeResult::NotApplicable;
    }

    let start = Instant::now();
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
    {
        Ok(c) => c,
        Err(_) => return ProbeResult::NotApplicable,
    };

    match client.head(url).send().await {
        Ok(resp) => {
            let status = resp.status();
            if status.is_server_error() {
                ProbeResult::Fail {
                    detail: format!("Server error on HEAD probe: HTTP {status}"),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else {
                ProbeResult::Pass {
                    detail: format!("Endpoint reachable (HEAD → HTTP {status})"),
                    duration_ms: start.elapsed().as_millis(),
                }
            }
        }
        Err(e) => {
            if e.is_timeout() {
                ProbeResult::Fail {
                    detail: format!("Endpoint unreachable (timeout): {url}"),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else if e.is_connect() {
                ProbeResult::Fail {
                    detail: format!("Connection failed: {url}"),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else {
                // Some endpoints reject HEAD — don't block execution
                ProbeResult::Pass {
                    detail: format!("HEAD rejected ({e}), proceeding with {method}"),
                    duration_ms: start.elapsed().as_millis(),
                }
            }
        }
    }
}

// ── web_fetch ─────────────────────────────────────────────────────
// HEAD request to check URL is reachable and content-type is fetchable.

async fn probe_web_fetch(arguments: &str) -> ProbeResult {
    let args: serde_json::Value = match serde_json::from_str(arguments) {
        Ok(v) => v,
        Err(_) => return ProbeResult::NotApplicable,
    };
    let url = match args["url"].as_str() {
        Some(s) => s,
        None => return ProbeResult::NotApplicable,
    };

    let start = Instant::now();
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .user_agent("Mozilla/5.0")
        .redirect(reqwest::redirect::Policy::limited(3))
        .build()
    {
        Ok(c) => c,
        Err(_) => return ProbeResult::NotApplicable,
    };

    match client.head(url).send().await {
        Ok(resp) => {
            let status = resp.status();
            if status.is_success() || status.is_redirection() {
                let content_type = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("unknown");
                ProbeResult::Pass {
                    detail: format!("URL reachable (HTTP {status}, {content_type})"),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else if status.as_u16() == 405 {
                // Method Not Allowed for HEAD — still reachable
                ProbeResult::Pass {
                    detail: format!("URL reachable (HEAD not allowed, proceeding with GET)"),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else if status.is_client_error() {
                ProbeResult::Fail {
                    detail: format!("URL returned HTTP {status}"),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else {
                ProbeResult::Fail {
                    detail: format!("Server error: HTTP {status}"),
                    duration_ms: start.elapsed().as_millis(),
                }
            }
        }
        Err(e) => {
            if e.is_timeout() || e.is_connect() {
                ProbeResult::Fail {
                    detail: format!("URL unreachable: {e}"),
                    duration_ms: start.elapsed().as_millis(),
                }
            } else {
                // Don't block on ambiguous errors
                ProbeResult::Pass {
                    detail: format!("HEAD probe inconclusive ({e}), proceeding"),
                    duration_ms: start.elapsed().as_millis(),
                }
            }
        }
    }
}
