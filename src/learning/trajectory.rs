//! Phase 1: Trajectory logging and reward scoring.
//!
//! Every agent run produces a Trajectory — a structured record of what happened,
//! what tools were used, and how well it went. Trajectories are scored with
//! composite reward signals and saved to disk for experience retrieval.

use crate::config::Config;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tracing::debug;

/// A single tool call record within a trajectory
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolRecord {
    pub tool: String,
    pub args_summary: String,
    pub duration_ms: u128,
    pub success: bool,
    pub output_len: usize,
}

/// Reward signals for a trajectory
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rewards {
    pub completion: f64,   // 1.0 if finished without error
    pub no_retry: f64,     // 1.0 if user didn't retry/undo (set retroactively)
    pub no_errors: f64,    // ratio of successful tool calls
    pub efficiency: f64,   // normalized efficiency score
    pub self_score: f64,   // from agent's own reflect assessment
    #[serde(default)]
    pub implicit: f64,     // implicit signal from user behavior (Phase 4)
    pub total: f64,        // weighted composite
}

/// Implicit reward signals detected from user behavior (Phase 4).
///
/// These signals are extracted by examining the user's next message after
/// an agent response, without requiring explicit feedback.
#[derive(Debug, Clone, Default)]
pub struct ImplicitSignals {
    /// User indicated something was wrong ("wrong", "no", "fix", "actually")
    pub correction: bool,
    /// User expressed satisfaction ("thanks", "perfect", "great", "exactly")
    pub satisfaction: bool,
    /// User asked a related follow-up (same topic — task was useful)
    pub follow_up: bool,
    /// User changed topic entirely without acknowledgment (abandoned)
    pub abandonment: bool,
}

impl ImplicitSignals {
    /// Detect implicit signals from the user's next message.
    ///
    /// Called in main.rs between turns — examines the new user message
    /// in the context of whether the previous turn had agent output.
    pub fn detect(user_message: &str) -> Self {
        let lower = user_message.to_lowercase();

        let correction_words = [
            "wrong", "incorrect", "no that's", "no, that", "fix this",
            "actually", "instead", "not what i", "that's not right",
            "you missed", "you forgot",
        ];
        let satisfaction_words = [
            "thanks", "thank you", "perfect", "great", "exactly",
            "excellent", "awesome", "nice", "good job", "well done",
            "that's right", "correct",
        ];

        let correction = correction_words.iter().any(|w| lower.contains(w));
        let satisfaction = satisfaction_words.iter().any(|w| lower.contains(w));

        ImplicitSignals {
            correction,
            satisfaction,
            follow_up: false,  // Detected by comparing request_types across turns
            abandonment: false, // Detected by comparing request_types across turns
            }
    }

    /// Convert signals to a reward adjustment value.
    ///
    /// Returns a value in [-0.15, +0.10] that gets added to the implicit
    /// reward component.
    pub fn to_reward(&self) -> f64 {
        let mut reward: f64 = 0.5; // neutral baseline

        if self.correction {
            reward -= 0.3; // significant penalty
        }
        if self.satisfaction {
            reward += 0.2; // boost
        }
        if self.follow_up {
            reward += 0.1; // slight positive
        }
        if self.abandonment {
            reward -= 0.1; // slight negative
        }

        reward.clamp(0.0, 1.0)
    }
}

/// A complete trajectory record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trajectory {
    pub id: String,
    pub timestamp: String,
    pub request: String,
    pub request_type: String,
    pub tool_calls: Vec<ToolRecord>,
    pub tool_count: usize,
    pub tokens_used: u64,
    pub cost: f64,
    pub duration_secs: f64,
    pub sub_agents_spawned: usize,
    pub skills_loaded: Vec<String>,
    pub outcome: String, // "completed", "error", "cancelled", "max_turns"
    pub rewards: Rewards,
}

/// Builder that accumulates tool calls during an agent run
pub struct TrajectoryBuilder {
    request: String,
    request_type: String,
    tool_calls: Vec<ToolRecord>,
    sub_agents_spawned: usize,
    skills_loaded: Vec<String>,
    last_reflect_assessment: Option<String>,
    error_count: usize,
}

impl TrajectoryBuilder {
    pub fn new(request: &str, request_type: &str) -> Self {
        Self {
            request: request.to_string(),
            request_type: request_type.to_string(),
            tool_calls: Vec::new(),
            sub_agents_spawned: 0,
            skills_loaded: Vec::new(),
            last_reflect_assessment: None,
            error_count: 0,
        }
    }

    /// Record a tool call
    pub fn record_tool(&mut self, tool: &str, args_summary: &str, duration_ms: u128, success: bool, output_len: usize) {
        self.tool_calls.push(ToolRecord {
            tool: tool.to_string(),
            args_summary: args_summary.chars().take(200).collect(),
            duration_ms,
            success,
            output_len,
        });
        if !success {
            self.error_count += 1;
        }
    }

    /// Record a sub-agent spawn
    pub fn record_spawn(&mut self) {
        self.sub_agents_spawned += 1;
    }

    /// Record a skill load
    pub fn record_skill(&mut self, skill: &str) {
        self.skills_loaded.push(skill.to_string());
    }

    /// Record the agent's self-assessment from reflect tool
    pub fn record_reflect(&mut self, assessment: &str) {
        self.last_reflect_assessment = Some(assessment.to_string());
    }

    /// Finalize into a scored Trajectory
    pub fn finish(self, tokens_used: u64, cost: f64, duration_secs: f64, outcome: &str) -> Trajectory {
        let tool_count = self.tool_calls.len();

        // === Compute reward signals ===
        let completion = if outcome == "completed" { 1.0 } else { 0.0 };

        let no_retry = 1.0; // default to 1.0, updated retroactively by main loop

        let no_errors = if tool_count == 0 {
            1.0
        } else {
            1.0 - (self.error_count as f64 / tool_count as f64)
        };

        // Efficiency: fewer tools and tokens for the request type is better
        // Normalized against typical ranges per request type
        let expected_tools = expected_tool_count(&self.request_type);
        let efficiency = if tool_count == 0 {
            1.0
        } else {
            (expected_tools as f64 / tool_count.max(1) as f64).min(1.0)
        };

        let self_score = match self.last_reflect_assessment.as_deref() {
            Some("continue") => 0.9,
            Some("adjust") => 0.5,
            Some("escalate") => 0.3,
            _ => 0.7, // no reflect used — neutral
        };

        // Weighted composite (Phase 4: base reduced from 0.20 to 0.10,
        // implicit signal gets 0.10 weight — updated retroactively)
        let implicit = 0.5; // neutral default, updated by apply_implicit_signals()
        let total = completion * 0.20
            + no_retry * 0.20
            + no_errors * 0.10
            + efficiency * 0.15
            + self_score * 0.15
            + implicit * 0.10
            + 0.10; // base score for attempting

        let total = (total * 100.0).round() / 100.0;

        Trajectory {
            id: format!("tr_{}", uuid::Uuid::new_v4().to_string().split('-').next().unwrap_or("000")),
            timestamp: Utc::now().to_rfc3339(),
            request: self.request,
            request_type: self.request_type,
            tool_calls: self.tool_calls,
            tool_count,
            tokens_used,
            cost,
            duration_secs,
            sub_agents_spawned: self.sub_agents_spawned,
            skills_loaded: self.skills_loaded,
            outcome: outcome.to_string(),
            rewards: Rewards {
                completion,
                no_retry,
                no_errors,
                efficiency,
                self_score,
                implicit,
                total,
            },
        }
    }
}

/// Save a trajectory to disk
pub fn save(trajectory: &Trajectory, base: &Path) {
    let dir = base.join("memory/trajectories");
    let _ = std::fs::create_dir_all(&dir);

    let filename = format!("{}_{}.json",
        Utc::now().format("%Y%m%d_%H%M%S"),
        &trajectory.id
    );
    let path = dir.join(filename);

    if let Ok(json) = serde_json::to_string_pretty(trajectory) {
        let _ = std::fs::write(&path, json);
    }
}

/// Load recent trajectories from disk (most recent first)
pub fn load_recent(base: &Path, limit: usize) -> Vec<Trajectory> {
    let dir = base.join("memory/trajectories");
    if !dir.exists() {
        return Vec::new();
    }

    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .collect();

    // Sort by filename descending (newest first since filenames are timestamped)
    entries.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    entries.truncate(limit);

    entries
        .into_iter()
        .filter_map(|e| {
            let content = std::fs::read_to_string(e.path()).ok()?;
            serde_json::from_str(&content).ok()
        })
        .collect()
}

/// Load all trajectories of a specific request type with score above threshold
pub fn load_by_type(base: &Path, request_type: &str, min_score: f64, limit: usize) -> Vec<Trajectory> {
    load_recent(base, 200)
        .into_iter()
        .filter(|t| t.request_type == request_type && t.rewards.total >= min_score)
        .take(limit)
        .collect()
}

/// Mark the most recent trajectory as retried (lowers its no_retry reward)
pub fn mark_retried(base: &Path) {
    let dir = base.join("memory/trajectories");
    if !dir.exists() {
        return;
    }

    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .collect();

    entries.sort_by(|a, b| b.file_name().cmp(&a.file_name()));

    if let Some(entry) = entries.first() {
        if let Ok(content) = std::fs::read_to_string(entry.path()) {
            if let Ok(mut traj) = serde_json::from_str::<Trajectory>(&content) {
                traj.rewards.no_retry = 0.0;
                // Recompute total
                traj.rewards.total = traj.rewards.completion * 0.20
                    + traj.rewards.no_retry * 0.20
                    + traj.rewards.no_errors * 0.10
                    + traj.rewards.efficiency * 0.15
                    + traj.rewards.self_score * 0.15
                    + traj.rewards.implicit * 0.10
                    + 0.10;
                traj.rewards.total = (traj.rewards.total * 100.0).round() / 100.0;

                if let Ok(json) = serde_json::to_string_pretty(&traj) {
                    let _ = std::fs::write(entry.path(), json);
                }
            }
        }
    }
}

/// Apply implicit signals to the most recent trajectory retroactively.
///
/// Called from main.rs when the user sends their next message — we detect
/// implicit feedback (corrections, satisfaction, etc.) and update the
/// previous trajectory's reward.
pub fn apply_implicit_signals(base: &Path, signals: &ImplicitSignals) {
    let dir = base.join("memory/trajectories");
    if !dir.exists() {
        return;
    }

    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .collect();

    entries.sort_by(|a, b| b.file_name().cmp(&a.file_name()));

    if let Some(entry) = entries.first() {
        if let Ok(content) = std::fs::read_to_string(entry.path()) {
            if let Ok(mut traj) = serde_json::from_str::<Trajectory>(&content) {
                let implicit_reward = signals.to_reward();
                traj.rewards.implicit = implicit_reward;
                traj.rewards.total = recompute_total(&traj.rewards);

                if let Ok(json) = serde_json::to_string_pretty(&traj) {
                    let _ = std::fs::write(entry.path(), json);
                }
            }
        }
    }
}

/// Recompute the weighted total from individual reward components.
fn recompute_total(rewards: &Rewards) -> f64 {
    let total = rewards.completion * 0.20
        + rewards.no_retry * 0.20
        + rewards.no_errors * 0.10
        + rewards.efficiency * 0.15
        + rewards.self_score * 0.15
        + rewards.implicit * 0.10
        + 0.10;
    (total * 100.0).round() / 100.0
}

// === Request classification ===

const VALID_CATEGORIES: &[&str] = &[
    "code_debug", "code_build", "code_review", "code_test",
    "ops_deploy", "ops_automate", "ops_incident",
    "research", "investigation", "report", "kpi", "comparison",
    "trend", "cohort", "forecast", "segment", "funnel",
    "schema", "explain", "general",
];

const CLASSIFIER_SYSTEM: &str = r#"Classify this user request into exactly one task category.

Categories:
- code_debug: fixing bugs, errors, crashes, failing tests, stack traces
- code_build: implementing features, writing new code, refactoring
- code_review: reviewing PRs, code quality assessment
- code_test: writing or running tests, coverage
- ops_deploy: deployment, releases, CI/CD, containers
- ops_automate: scripting, cron jobs, workflow automation, migrations
- ops_incident: monitoring, alerts, outages, incident response
- research: market research, benchmarks, competitors, looking things up
- investigation: root cause analysis, why something changed, anomalies
- report: executive summaries, board reports, overviews
- kpi: metrics snapshots, dashboards, health checks
- comparison: period-over-period (WoW, MoM, YoY), A vs B
- trend: time-series patterns, growth, direction over time
- cohort: retention, LTV, churn, cohort-based analysis
- forecast: predictions, projections, future estimates
- segment: user/data grouping, clustering, breakdowns
- funnel: conversion analysis, drop-off between stages
- schema: database structure, table/column discovery
- explain: explaining concepts, metrics, or past work
- general: anything that doesn't fit above

Reply with ONLY the category name. Nothing else."#;

/// LLM-based request classification — sends to a cheap model for accurate categorization.
/// Falls back to keyword matching on any error.
pub async fn classify_request_llm(config: &Config, request: &str) -> String {
    // Skip LLM for very short requests — keywords are fine
    if request.split_whitespace().count() <= 3 {
        return classify_request_fast(request);
    }

    match call_classifier(config, request).await {
        Some(category) => {
            debug!(request = &request[..request.len().min(80)], category, "LLM classified");
            category
        }
        None => {
            let fallback = classify_request_fast(request);
            debug!(request = &request[..request.len().min(80)], category = fallback, "Keyword fallback");
            fallback
        }
    }
}

async fn call_classifier(config: &Config, request: &str) -> Option<String> {
    let payload = serde_json::json!({
        "model": config.utility_model,
        "messages": [
            {"role": "system", "content": CLASSIFIER_SYSTEM},
            {"role": "user", "content": request}
        ],
        "max_tokens": 16,
        "temperature": 0.0,
    });

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .ok()?;

    let response = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", config.openrouter_api_key))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://agentic.bitnob.com")
        .header("X-Title", "Agentic Classify")
        .json(&payload)
        .send()
        .await
        .ok()?;

    if !response.status().is_success() {
        debug!(status = %response.status(), "Classifier LLM call failed");
        return None;
    }

    let body: serde_json::Value = response.json().await.ok()?;
    let raw = body["choices"][0]["message"]["content"].as_str()?;
    let category = raw.trim().to_lowercase();

    // Validate it's a known category
    if VALID_CATEGORIES.contains(&category.as_str()) {
        Some(category)
    } else {
        debug!(raw_response = raw, "Invalid category from LLM, falling back");
        None
    }
}

/// Fast keyword-based classification — no API calls
pub fn classify_request_fast(request: &str) -> String {
    let lower = request.to_lowercase();

    let patterns: &[(&[&str], &str)] = &[
        // Code & Engineering
        (&["debug", "fix", "bug", "error", "failing test", "stack trace", "compile", "build fail"], "code_debug"),
        (&["implement", "build", "create", "write code", "add feature", "new function", "refactor"], "code_build"),
        (&["code review", "pr review", "pull request"], "code_review"),
        (&["test", "unit test", "integration test", "coverage", "spec"], "code_test"),
        (&["deploy", "release", "ci/cd", "pipeline", "docker", "kubernetes"], "ops_deploy"),
        // Research
        (&["research", "find out", "look up", "search for", "what is the latest", "market", "benchmark", "competitor"], "research"),
        // Operations
        (&["automate", "script", "cron", "schedule", "workflow", "migrate"], "ops_automate"),
        (&["monitor", "alert", "incident", "outage", "downtime", "on-call"], "ops_incident"),
        // Data & Analytics
        (&["why", "drop", "increase", "spike", "anomaly", "investigate", "root cause", "wrong", "broken", "issue"], "investigation"),
        (&["report", "summary", "board", "executive", "brief", "overview"], "report"),
        (&["kpi", "dashboard", "metrics", "numbers", "snapshot", "health"], "kpi"),
        (&["compare", "vs", "versus", "week over week", "wow", "mom", "yoy", "month over", "period"], "comparison"),
        (&["trend", "over time", "growth", "trajectory", "direction", "time series"], "trend"),
        (&["cohort", "retention", "ltv", "lifetime", "churn"], "cohort"),
        (&["forecast", "predict", "projection", "future", "estimate"], "forecast"),
        (&["segment", "cluster", "group", "breakdown", "split"], "segment"),
        (&["funnel", "conversion", "drop off", "step"], "funnel"),
        (&["schema", "table", "column", "structure", "describe"], "schema"),
        (&["explain", "what is", "what does", "how does", "meaning"], "explain"),
    ];

    for (keywords, category) in patterns {
        if keywords.iter().any(|kw| lower.contains(kw)) {
            return category.to_string();
        }
    }

    "general".to_string()
}

/// Expected tool count for a request type (for efficiency scoring)
fn expected_tool_count(request_type: &str) -> usize {
    match request_type {
        "kpi" | "schema" | "explain" => 2,
        "comparison" | "trend" | "code_test" => 4,
        "analysis" | "segment" | "funnel" | "code_debug" | "research" => 5,
        "investigation" | "ops_incident" => 6,
        "cohort" | "forecast" | "code_build" | "code_review" => 7,
        "report" | "ops_deploy" | "ops_automate" => 10,
        "general" => 4,
        _ => 4,
    }
}
