//! Event ingestion — webhook listener and file system watcher.
//!
//! Two subsystems that feed external events into the agent loop:
//!
//! 1. **Webhook listener**: Lightweight HTTP server accepting POST requests
//!    on `/webhook/{channel}`. Each channel maps to a command template that
//!    gets executed as a headless agent run.
//!
//! 2. **File watcher**: Monitors configured directories for file changes
//!    (create/modify) matching glob patterns. Triggers agent runs with
//!    debouncing to avoid rapid-fire execution.
//!
//! Both run alongside the scheduler daemon (activated via `--daemon` flag).
//! Events are logged to `~/.maven-runtime/logs/`.

use crate::config::Config;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

// ---------------------------------------------------------------------------
// Webhook configuration
// ---------------------------------------------------------------------------

/// A configured webhook channel that triggers agent runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookChannel {
    /// Channel name — used in the URL path: POST /webhook/{name}
    pub name: String,
    /// Command to execute when the webhook fires.
    /// Use `{{payload}}` to inject the webhook body.
    pub command: String,
    /// Optional auth token — if set, requests must include
    /// `Authorization: Bearer <token>` header.
    #[serde(default)]
    pub auth_token: Option<String>,
    /// Whether this channel is active.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// Load webhook channels from `<base>/webhooks.json`.
pub fn load_webhooks(base: &Path) -> Vec<WebhookChannel> {
    let path = base.join("webhooks.json");
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str(&content).unwrap_or_default()
}

/// Save webhook channels to `<base>/webhooks.json`.
pub fn save_webhooks(base: &Path, webhooks: &[WebhookChannel]) {
    let path = base.join("webhooks.json");
    if let Ok(json) = serde_json::to_string_pretty(webhooks) {
        let _ = std::fs::write(&path, json);
    }
}

// ---------------------------------------------------------------------------
// File watcher configuration
// ---------------------------------------------------------------------------

/// A configured file watcher that triggers agent runs on file changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatcherConfig {
    /// Unique identifier.
    pub id: String,
    /// Directory to watch.
    pub directory: String,
    /// Glob pattern to match (e.g. "*.csv", "**/*.json").
    pub glob: String,
    /// Command to execute when a matching file changes.
    /// Use `{{file}}` to inject the changed file path.
    pub command: String,
    /// Minimum seconds between triggers (debounce).
    #[serde(default = "default_debounce")]
    pub debounce_secs: u64,
    /// Whether this watcher is active.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_debounce() -> u64 {
    5
}

/// Load watcher configs from `<base>/watchers.json`.
pub fn load_watchers(base: &Path) -> Vec<WatcherConfig> {
    let path = base.join("watchers.json");
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str(&content).unwrap_or_default()
}

/// Save watcher configs to `<base>/watchers.json`.
pub fn save_watchers(base: &Path, watchers: &[WatcherConfig]) {
    let path = base.join("watchers.json");
    if let Ok(json) = serde_json::to_string_pretty(watchers) {
        let _ = std::fs::write(&path, json);
    }
}

// ---------------------------------------------------------------------------
// Webhook server
// ---------------------------------------------------------------------------

/// Start the webhook listener on the configured port.
///
/// Runs as a background task alongside the scheduler. Accepts POST requests
/// at `/webhook/{channel}` and triggers headless agent runs.
pub async fn start_webhook_server(config: Arc<Config>, base_path: std::path::PathBuf) {
    let port: u16 = std::env::var("WEBHOOK_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(9123);

    let webhooks = load_webhooks(&base_path);
    if webhooks.is_empty() {
        println!("No webhook channels configured. Webhook server not started.");
        println!("  Add channels to ~/.maven-runtime/webhooks.json or use /webhook add");
        return;
    }

    let enabled_count = webhooks.iter().filter(|w| w.enabled).count();
    println!(
        "Webhook server starting on port {} ({} channels, {} enabled)",
        port,
        webhooks.len(),
        enabled_count
    );

    let logs_dir = base_path.join("logs");
    let _ = std::fs::create_dir_all(&logs_dir);

    // Simple TCP listener — handles connections sequentially since agent runs
    // involve non-Send futures (stream_chat closures).
    let listener = match tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await {
        Ok(l) => l,
        Err(e) => {
            println!("Failed to start webhook server on port {port}: {e}");
            return;
        }
    };

    println!("Webhook server listening on http://0.0.0.0:{port}");

    loop {
        let (stream, addr) = match listener.accept().await {
            Ok(conn) => conn,
            Err(_) => continue,
        };

        // Handle sequentially — agent runs use non-Send closures
        handle_webhook_connection(stream, addr, &config, &base_path, &logs_dir).await;
    }
}

/// Handle a single webhook HTTP connection.
///
/// Parses the HTTP request manually (minimal parser — no framework dependency).
async fn handle_webhook_connection(
    mut stream: tokio::net::TcpStream,
    _addr: std::net::SocketAddr,
    config: &Config,
    base: &Path,
    logs_dir: &Path,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut buf = vec![0u8; 8192];
    let n = match stream.read(&mut buf).await {
        Ok(n) if n > 0 => n,
        _ => return,
    };

    let request_str = String::from_utf8_lossy(&buf[..n]);

    // Parse HTTP request line: POST /webhook/{channel} HTTP/1.1
    let first_line = request_str.lines().next().unwrap_or("");
    let parts: Vec<&str> = first_line.split_whitespace().collect();

    if parts.len() < 2 || parts[0] != "POST" {
        let response = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(response.as_bytes()).await;
        return;
    }

    let path = parts[1];
    let channel_name = match path.strip_prefix("/webhook/") {
        Some(name) if !name.is_empty() => name,
        _ => {
            let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            return;
        }
    };

    // Find the channel
    let webhooks = load_webhooks(base);
    let channel = match webhooks.iter().find(|w| w.name == channel_name && w.enabled) {
        Some(c) => c.clone(),
        None => {
            let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            return;
        }
    };

    // Check auth token if configured
    if let Some(ref expected_token) = channel.auth_token {
        let auth_header = request_str
            .lines()
            .find(|l| l.to_lowercase().starts_with("authorization:"))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string());

        let provided_token = auth_header
            .as_deref()
            .and_then(|h| h.strip_prefix("Bearer "))
            .unwrap_or("");

        if provided_token != expected_token {
            let response = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            return;
        }
    }

    // Extract body (everything after the blank line)
    let body = request_str
        .split("\r\n\r\n")
        .nth(1)
        .unwrap_or("")
        .trim()
        .to_string();

    // Send 202 Accepted immediately
    let response = "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n";
    let _ = stream.write_all(response.as_bytes()).await;

    // Build the command with payload injection
    let command = channel.command.replace("{{payload}}", &body);

    let now = Utc::now();
    println!(
        "[{}] Webhook received: {} — executing: {}",
        now.format("%H:%M:%S"),
        channel_name,
        &command[..command.len().min(80)]
    );

    // Execute as headless agent run
    match crate::agent::run_headless(config, &command).await {
        Ok((output, stats)) => {
            let log_name = format!(
                "webhook_{}_{}.log",
                channel_name,
                now.format("%Y%m%d_%H%M%S")
            );
            let log_content = format!(
                "Webhook: {} ({})\nPayload: {}\nTime: {}\nTokens: {} sent + {} received\nCost: ${:.4}\n\n---\n\n{}",
                channel_name,
                channel.command,
                &body[..body.len().min(500)],
                now.to_rfc3339(),
                stats.tokens_sent,
                stats.tokens_received,
                stats.cost,
                output
            );
            let _ = std::fs::write(logs_dir.join(&log_name), &log_content);
            println!(
                "  Webhook completed: {} tokens, ${:.4}",
                stats.tokens_sent + stats.tokens_received,
                stats.cost
            );
        }
        Err(e) => {
            println!("  Webhook error: {e}");
            let log_name = format!(
                "webhook_{}_{}_error.log",
                channel_name,
                now.format("%Y%m%d_%H%M%S")
            );
            let _ = std::fs::write(
                logs_dir.join(&log_name),
                format!("Error: {e}"),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// File watcher
// ---------------------------------------------------------------------------

/// Start file watchers for all configured directories.
///
/// Uses polling-based approach (checks every `debounce_secs` seconds) since
/// the `notify` crate adds significant complexity. For daemon mode, polling
/// is acceptable — watchers check modification times against last-seen state.
pub async fn start_file_watchers(config: Arc<Config>, base_path: std::path::PathBuf) {
    let watchers = load_watchers(&base_path);
    if watchers.is_empty() {
        println!("No file watchers configured.");
        return;
    }

    let enabled: Vec<&WatcherConfig> = watchers.iter().filter(|w| w.enabled).collect();
    if enabled.is_empty() {
        println!("No enabled file watchers.");
        return;
    }

    println!("Starting {} file watcher(s):", enabled.len());
    for w in &enabled {
        println!("  {} — {} (glob: {}, debounce: {}s)", w.id, w.directory, w.glob, w.debounce_secs);
    }

    let logs_dir = base_path.join("logs");
    let _ = std::fs::create_dir_all(&logs_dir);

    // Track last modification times per watcher
    let last_seen: Arc<Mutex<std::collections::HashMap<String, std::time::SystemTime>>> =
        Arc::new(Mutex::new(std::collections::HashMap::new()));

    loop {
        let watchers = load_watchers(&base_path);

        for watcher in &watchers {
            if !watcher.enabled {
                continue;
            }

            let dir = std::path::Path::new(&watcher.directory);
            if !dir.exists() {
                continue;
            }

            // Find files matching the glob pattern
            let pattern = format!("{}/{}", watcher.directory, watcher.glob);
            let matches: Vec<_> = glob::glob(&pattern)
                .into_iter()
                .flatten()
                .flatten()
                .collect();

            for file_path in matches {
                let key = format!("{}:{}", watcher.id, file_path.display());

                let metadata = match std::fs::metadata(&file_path) {
                    Ok(m) => m,
                    Err(_) => continue,
                };

                let modified = match metadata.modified() {
                    Ok(t) => t,
                    Err(_) => continue,
                };

                let mut seen = last_seen.lock().await;
                let is_new = match seen.get(&key) {
                    Some(last) => modified > *last,
                    None => {
                        // First time seeing this file — record but don't trigger
                        seen.insert(key, modified);
                        continue;
                    }
                };

                if !is_new {
                    continue;
                }

                // File was modified — update last seen and trigger
                seen.insert(key, modified);
                drop(seen);

                let file_str = file_path.display().to_string();
                let command = watcher.command.replace("{{file}}", &file_str);

                let now = Utc::now();
                println!(
                    "[{}] File changed: {} — executing: {}",
                    now.format("%H:%M:%S"),
                    file_str,
                    &command[..command.len().min(80)]
                );

                match crate::agent::run_headless(&config, &command).await {
                    Ok((output, stats)) => {
                        let log_name = format!(
                            "watcher_{}_{}.log",
                            watcher.id,
                            now.format("%Y%m%d_%H%M%S")
                        );
                        let log_content = format!(
                            "Watcher: {} ({})\nFile: {}\nTime: {}\nTokens: {}\nCost: ${:.4}\n\n---\n\n{}",
                            watcher.id,
                            watcher.command,
                            file_str,
                            now.to_rfc3339(),
                            stats.tokens_sent + stats.tokens_received,
                            stats.cost,
                            output
                        );
                        let _ = std::fs::write(logs_dir.join(&log_name), &log_content);
                        println!(
                            "  Watcher completed: {} tokens, ${:.4}",
                            stats.tokens_sent + stats.tokens_received,
                            stats.cost
                        );
                    }
                    Err(e) => {
                        println!("  Watcher error: {e}");
                    }
                }
            }
        }

        // Check interval — use the minimum debounce across all watchers, floor at 5s
        let min_debounce = watchers
            .iter()
            .filter(|w| w.enabled)
            .map(|w| w.debounce_secs)
            .min()
            .unwrap_or(5)
            .max(5);

        tokio::time::sleep(std::time::Duration::from_secs(min_debounce)).await;
    }
}

// ---------------------------------------------------------------------------
// CLI helpers
// ---------------------------------------------------------------------------

/// Format webhook channels for display.
pub fn format_webhook_list(base: &Path) -> String {
    let webhooks = load_webhooks(base);
    if webhooks.is_empty() {
        return "No webhook channels configured. Add one to ~/.maven-runtime/webhooks.json".into();
    }

    let mut output = format!("Webhook channels ({}):\n\n", webhooks.len());
    for w in &webhooks {
        let status = if w.enabled { "ON " } else { "OFF" };
        let auth = if w.auth_token.is_some() { " [AUTH]" } else { "" };
        output.push_str(&format!(
            "  [{}] {}{}\n    URL: POST /webhook/{}\n    Command: {}\n\n",
            status, w.name, auth, w.name, w.command
        ));
    }

    let port: u16 = std::env::var("WEBHOOK_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(9123);
    output.push_str(&format!("  Server port: {} (set WEBHOOK_PORT in .env)\n", port));
    output
}

/// Format file watchers for display.
pub fn format_watcher_list(base: &Path) -> String {
    let watchers = load_watchers(base);
    if watchers.is_empty() {
        return "No file watchers configured. Add one to ~/.maven-runtime/watchers.json".into();
    }

    let mut output = format!("File watchers ({}):\n\n", watchers.len());
    for w in &watchers {
        let status = if w.enabled { "ON " } else { "OFF" };
        output.push_str(&format!(
            "  [{}] {} — {}/{}\n    Command: {} | Debounce: {}s\n\n",
            status, w.id, w.directory, w.glob, w.command, w.debounce_secs
        ));
    }
    output
}

/// Add a webhook channel.
#[allow(dead_code)]
pub fn add_webhook(base: &Path, name: &str, command: &str) -> String {
    let mut webhooks = load_webhooks(base);

    if webhooks.iter().any(|w| w.name == name) {
        return format!("Webhook channel '{}' already exists.", name);
    }

    webhooks.push(WebhookChannel {
        name: name.to_string(),
        command: command.to_string(),
        auth_token: None,
        enabled: true,
    });

    save_webhooks(base, &webhooks);
    format!("Webhook channel '{}' added. POST to /webhook/{} to trigger.", name, name)
}

/// Remove a webhook channel.
pub fn remove_webhook(base: &Path, name: &str) -> String {
    let mut webhooks = load_webhooks(base);
    let before = webhooks.len();
    webhooks.retain(|w| w.name != name);

    if webhooks.len() == before {
        return format!("No webhook channel found with name '{}'", name);
    }

    save_webhooks(base, &webhooks);
    format!("Webhook channel '{}' removed.", name)
}

/// Add a file watcher.
#[allow(dead_code)]
pub fn add_watcher(base: &Path, id: &str, directory: &str, glob_pattern: &str, command: &str) -> String {
    let mut watchers = load_watchers(base);

    if watchers.iter().any(|w| w.id == id) {
        return format!("Watcher '{}' already exists.", id);
    }

    watchers.push(WatcherConfig {
        id: id.to_string(),
        directory: directory.to_string(),
        glob: glob_pattern.to_string(),
        command: command.to_string(),
        debounce_secs: 5,
        enabled: true,
    });

    save_watchers(base, &watchers);
    format!("File watcher '{}' added: {}/{} → {}", id, directory, glob_pattern, command)
}

/// Remove a file watcher.
pub fn remove_watcher(base: &Path, id: &str) -> String {
    let mut watchers = load_watchers(base);
    let before = watchers.len();
    watchers.retain(|w| w.id != id);

    if watchers.len() == before {
        return format!("No watcher found with id '{}'", id);
    }

    save_watchers(base, &watchers);
    format!("Watcher '{}' removed.", id)
}
