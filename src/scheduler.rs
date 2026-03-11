//! Scheduler for recurring tasks.
//!
//! Schedules are defined in `~/.maven-runtime/schedule.json` — each entry
//! has a cron expression and a command (skill name or freeform prompt).
//!
//! In daemon mode (`--daemon`), the runtime checks every 60 seconds which
//! schedules are due and executes them as headless agent runs. Output is
//! logged to `~/.maven-runtime/logs/`.
//!
//! Cron expressions use standard 5-field format (minute hour dom month dow).
//! Internally converted to 7-field for the `cron` crate by prepending
//! seconds=0 and appending year=*.

use crate::config::Config;
use chrono::Utc;
use cron::Schedule;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

/// A single scheduled task definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleEntry {
    /// Unique identifier for this schedule.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Cron expression (5-field: min hour dom month dow).
    pub cron: String,
    /// Command to execute — a skill name (e.g. "/briefing") or freeform prompt.
    pub command: String,
    /// Whether this schedule is active.
    pub enabled: bool,
    /// ISO 8601 timestamp of the last successful run.
    #[serde(default)]
    pub last_run: Option<String>,
}

/// Load schedules from `<base>/schedule.json`.
pub fn load_schedules(base: &Path) -> Vec<ScheduleEntry> {
    let path = base.join("schedule.json");
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str(&content).unwrap_or_default()
}

/// Save schedules back to `<base>/schedule.json`.
pub fn save_schedules(base: &Path, schedules: &[ScheduleEntry]) {
    let path = base.join("schedule.json");
    if let Ok(json) = serde_json::to_string_pretty(schedules) {
        let _ = std::fs::write(&path, json);
    }
}

/// Check if a schedule is due right now. A schedule is due if:
/// 1. It is enabled
/// 2. The current minute matches the cron expression
/// 3. It hasn't already run in the current minute
fn is_due(entry: &ScheduleEntry) -> bool {
    if !entry.enabled {
        return false;
    }

    // Convert 5-field cron to 7-field (add seconds=0, year=*)
    let cron_7 = format!("0 {} *", entry.cron);
    let schedule = match Schedule::from_str(&cron_7) {
        Ok(s) => s,
        Err(e) => {
            tracing::debug!(id = entry.id, error = %e, "Invalid cron expression");
            return false;
        }
    };

    let now = Utc::now();

    // Check if current time matches the schedule (within the current minute)
    // by seeing if the most recent scheduled time is within the last 60 seconds
    if let Some(prev) = schedule.after(&(now - chrono::Duration::seconds(60))).next() {
        if prev <= now {
            // Check if we already ran in this window
            if let Some(ref last_run_str) = entry.last_run {
                if let Ok(last_run) = chrono::DateTime::parse_from_rfc3339(last_run_str) {
                    if last_run >= prev {
                        return false; // Already ran for this occurrence
                    }
                }
            }
            return true;
        }
    }

    false
}

/// Run the full daemon — scheduler + webhook server + file watchers.
///
/// All three subsystems run concurrently via tokio::select!.
/// The scheduler loop checks every 60s, webhooks listen on a TCP port,
/// and file watchers poll at their configured debounce intervals.
pub async fn run_daemon(config: &Config) {
    let base = crate::config::runtime_dir();
    let logs_dir = base.join("logs");
    let _ = std::fs::create_dir_all(&logs_dir);

    println!("Maven Runtime daemon started.");
    println!("Logs: {}", logs_dir.display());

    let config_arc = Arc::new(config.clone());

    // Start webhook server as a background task on a LocalSet
    // (agent runs use non-Send closures, so we use spawn_local via a dedicated thread)
    let webhook_config = config_arc.clone();
    let webhook_base = base.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("Failed to create webhook runtime");
        let local = tokio::task::LocalSet::new();
        local.block_on(&rt, async move {
            crate::ingest::start_webhook_server(webhook_config, webhook_base).await;
        });
    });

    // Start file watchers on a separate thread with its own runtime
    let watcher_config = config_arc.clone();
    let watcher_base = base.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("Failed to create watcher runtime");
        let local = tokio::task::LocalSet::new();
        local.block_on(&rt, async move {
            crate::ingest::start_file_watchers(watcher_config, watcher_base).await;
        });
    });

    println!("Checking schedules every 60s.");

    loop {
        let mut schedules = load_schedules(&base);
        let mut any_updated = false;

        for entry in &mut schedules {
            if !is_due(entry) {
                continue;
            }

            let now = Utc::now();
            println!(
                "[{}] Running scheduled task: {} ({})",
                now.format("%H:%M:%S"),
                entry.name,
                entry.command
            );

            // Resolve the command — if it starts with /, load the skill
            let command = if entry.command.starts_with('/') {
                let skill_name = &entry.command[1..];
                match crate::tools::resolve_skill_path(skill_name) {
                    Some(path) => {
                        let content = std::fs::read_to_string(&path).unwrap_or_default();
                        format!("[SKILL: {}]\n{}", skill_name, content)
                    }
                    None => entry.command.clone(),
                }
            } else {
                entry.command.clone()
            };

            // Execute as a headless agent run
            match crate::agent::run_headless(config, &command).await {
                Ok((output, stats)) => {
                    // Log output to file
                    let log_name = format!(
                        "{}_{}.log",
                        entry.id,
                        now.format("%Y%m%d_%H%M%S")
                    );
                    let log_path = logs_dir.join(&log_name);
                    let log_content = format!(
                        "Schedule: {} ({})\nTime: {}\nTokens: {} sent + {} received\nCost: ${:.4}\n\n---\n\n{}",
                        entry.name,
                        entry.command,
                        now.to_rfc3339(),
                        stats.tokens_sent,
                        stats.tokens_received,
                        stats.cost,
                        output
                    );
                    let _ = std::fs::write(&log_path, &log_content);

                    println!(
                        "  Completed: {} tokens, ${:.4} — logged to {}",
                        stats.tokens_sent + stats.tokens_received,
                        stats.cost,
                        log_name
                    );
                }
                Err(e) => {
                    println!("  Error: {}", e);
                    let log_name = format!(
                        "{}_{}_error.log",
                        entry.id,
                        now.format("%Y%m%d_%H%M%S")
                    );
                    let _ = std::fs::write(
                        logs_dir.join(&log_name),
                        format!("Error running {}: {}", entry.name, e),
                    );
                }
            }

            entry.last_run = Some(now.to_rfc3339());
            any_updated = true;
        }

        if any_updated {
            save_schedules(&base, &schedules);
        }

        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    }
}

// ---------------------------------------------------------------------------
// CLI helpers
// ---------------------------------------------------------------------------

/// Format a list of schedules for display.
pub fn format_schedule_list(base: &Path) -> String {
    let schedules = load_schedules(base);
    if schedules.is_empty() {
        return "No schedules configured. Use /schedule add to create one.".into();
    }

    let mut output = format!("Schedules ({}):\n\n", schedules.len());
    for entry in &schedules {
        let status = if entry.enabled { "ON " } else { "OFF" };
        let last = entry
            .last_run
            .as_deref()
            .unwrap_or("never");
        output.push_str(&format!(
            "  [{}] {} — {}\n        Cron: {} | Last run: {}\n        Command: {}\n\n",
            status, entry.id, entry.name, entry.cron, last, entry.command
        ));
    }
    output
}

/// Add a new schedule entry.
#[allow(dead_code)]
pub fn add_schedule(base: &Path, id: &str, name: &str, cron: &str, command: &str) -> String {
    // Validate cron expression
    let cron_7 = format!("0 {} *", cron);
    if Schedule::from_str(&cron_7).is_err() {
        return format!("Invalid cron expression: '{}'. Use 5-field format: min hour dom month dow", cron);
    }

    let mut schedules = load_schedules(base);

    // Check for duplicate ID
    if schedules.iter().any(|s| s.id == id) {
        return format!("Schedule '{}' already exists. Remove it first.", id);
    }

    schedules.push(ScheduleEntry {
        id: id.to_string(),
        name: name.to_string(),
        cron: cron.to_string(),
        command: command.to_string(),
        enabled: true,
        last_run: None,
    });

    save_schedules(base, &schedules);
    format!("Schedule '{}' added: {} — {}", id, cron, command)
}

/// Remove a schedule by ID.
pub fn remove_schedule(base: &Path, id: &str) -> String {
    let mut schedules = load_schedules(base);
    let before = schedules.len();
    schedules.retain(|s| s.id != id);

    if schedules.len() == before {
        return format!("No schedule found with id '{}'", id);
    }

    save_schedules(base, &schedules);
    format!("Schedule '{}' removed.", id)
}

/// Enable or disable a schedule by ID.
pub fn toggle_schedule(base: &Path, id: &str, enabled: bool) -> String {
    let mut schedules = load_schedules(base);
    let mut found = false;

    for entry in &mut schedules {
        if entry.id == id {
            entry.enabled = enabled;
            found = true;
            break;
        }
    }

    if !found {
        return format!("No schedule found with id '{}'", id);
    }

    save_schedules(base, &schedules);
    let state = if enabled { "enabled" } else { "disabled" };
    format!("Schedule '{}' {}.", id, state)
}
