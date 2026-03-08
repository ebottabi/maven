//! Phase A: Training-Free GRPO — Insight distillation from trajectories.
//! Phase B: Reflexion — Verbal RL from failures.
//!
//! Phase A: Inspired by DeepSeek's GRPO but adapted for a frozen-LLM runtime.
//! Instead of updating model parameters, we distill trajectory groups
//! into verbal strategies (actionable rules) stored on disk.
//!
//! Phase B: When a run fails (score < 0.5), we send the trajectory to the
//! LLM and ask what went wrong. The reflection is stored and injected into
//! future similar tasks so the agent avoids repeating mistakes.

use crate::config::Config;
use super::trajectory::{self, Trajectory};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tracing::debug;

/// Stored insights for a request type
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsightStore {
    pub request_type: String,
    pub insights: Vec<String>,
    pub trajectory_count: usize,
    pub avg_score: f64,
    pub distilled_at: String,
}

/// Check if distillation is needed for a request type.
/// Returns true if there are 5+ trajectories since last distillation.
pub fn should_distill(base: &Path, request_type: &str) -> bool {
    let current_count = trajectory::load_by_type(base, request_type, 0.0, 200).len();
    if current_count < 5 {
        return false;
    }

    // Check how many trajectories were in the last distillation
    let last_count = load_store(base, request_type)
        .map(|s| s.trajectory_count)
        .unwrap_or(0);

    // Distill when we have 5+ new trajectories since last time
    current_count >= last_count + 5
}

/// Distill insights from trajectories of a given type.
/// Makes a non-streaming LLM call to extract patterns.
pub async fn distill_insights(
    config: &Config,
    base: &Path,
    request_type: &str,
) -> Option<Vec<String>> {
    let trajectories = trajectory::load_by_type(base, request_type, 0.0, 30);
    if trajectories.len() < 5 {
        return None;
    }

    debug!(request_type, count = trajectories.len(), "Distilling insights");

    // Build the distillation prompt
    let prompt = build_distillation_prompt(&trajectories, request_type);

    // Make a non-streaming LLM call
    let response = call_llm(config, &prompt).await?;

    // Parse insights from the response
    let insights = parse_insights(&response);
    if insights.is_empty() {
        return None;
    }

    // Save to disk
    let store = InsightStore {
        request_type: request_type.to_string(),
        insights: insights.clone(),
        trajectory_count: trajectories.len(),
        avg_score: trajectories.iter().map(|t| t.rewards.total).sum::<f64>()
            / trajectories.len() as f64,
        distilled_at: chrono::Utc::now().to_rfc3339(),
    };
    save_store(base, &store);

    Some(insights)
}

/// Load stored insights for a request type
pub fn load_insights(base: &Path, request_type: &str) -> Vec<String> {
    load_store(base, request_type)
        .map(|s| s.insights)
        .unwrap_or_default()
}

// === Internal helpers ===

fn load_store(base: &Path, request_type: &str) -> Option<InsightStore> {
    let path = base.join(format!("memory/learned/insights_{request_type}.json"));
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

fn save_store(base: &Path, store: &InsightStore) {
    let dir = base.join("memory/learned");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let _ = std::fs::write(
            dir.join(format!("insights_{}.json", store.request_type)),
            json,
        );
    }
}

fn build_distillation_prompt(trajectories: &[Trajectory], request_type: &str) -> String {
    // Sort by score to show contrast between good and bad runs
    let mut sorted: Vec<&Trajectory> = trajectories.iter().collect();
    sorted.sort_by(|a, b| b.rewards.total.partial_cmp(&a.rewards.total).unwrap_or(std::cmp::Ordering::Equal));

    let mut prompt = format!(
        "You are analyzing execution trajectories for '{request_type}' tasks to extract actionable patterns.\n\n\
         Below are {} trajectory summaries, sorted from highest to lowest score.\n\
         Each shows: the request, tools used, outcome, and reward score (0-1).\n\n",
        sorted.len()
    );

    for (i, traj) in sorted.iter().enumerate().take(20) {
        let tools: Vec<&str> = traj.tool_calls.iter().map(|tc| tc.tool.as_str()).collect();
        let skills = if traj.skills_loaded.is_empty() {
            "none".to_string()
        } else {
            traj.skills_loaded.join(", ")
        };
        let errors: usize = traj.tool_calls.iter().filter(|tc| !tc.success).count();

        prompt.push_str(&format!(
            "--- Trajectory {} (score: {:.2}) ---\n\
             Request: {}\n\
             Tools: {}\n\
             Skills loaded: {}\n\
             Tool calls: {}, Errors: {}, Sub-agents: {}\n\
             Outcome: {}\n\n",
            i + 1,
            traj.rewards.total,
            truncate(&traj.request, 150),
            tools.join(" → "),
            skills,
            traj.tool_count,
            errors,
            traj.sub_agents_spawned,
            traj.outcome,
        ));
    }

    prompt.push_str(
        "Based on these trajectories, extract 3-7 actionable rules that distinguish \
         high-scoring runs from low-scoring ones. Focus on:\n\
         1. Which tool sequences work best for this task type\n\
         2. Whether skills/sub-agents help or hurt\n\
         3. Common failure patterns to avoid\n\
         4. Optimal number of tool calls\n\n\
         Format each rule as a single line starting with '- '. \
         Be specific and actionable. No preamble, just the rules."
    );

    prompt
}

fn parse_insights(response: &str) -> Vec<String> {
    response
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
                Some(trimmed[2..].trim().to_string())
            } else {
                None
            }
        })
        .filter(|s| !s.is_empty() && s.len() > 10)
        .take(7)
        .collect()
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

/// Make a non-streaming LLM call for distillation.
/// Uses the configured utility model (cheap/fast) via OpenRouter.
async fn call_llm(config: &Config, prompt: &str) -> Option<String> {
    let payload = serde_json::json!({
        "model": config.utility_model,
        "messages": [
            {
                "role": "system",
                "content": "You extract actionable patterns from execution trajectory data. Be concise and specific."
            },
            {
                "role": "user",
                "content": prompt
            }
        ],
        "max_tokens": 1024,
        "temperature": 0.3,
    });

    let client = reqwest::Client::new();
    let response = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", config.openrouter_api_key))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://agentic.bitnob.com")
        .header("X-Title", "Agentic Distill")
        .json(&payload)
        .send()
        .await
        .ok()?;

    if !response.status().is_success() {
        debug!(status = %response.status(), "Distillation LLM call failed");
        return None;
    }

    let body: serde_json::Value = response.json().await.ok()?;
    body["choices"][0]["message"]["content"]
        .as_str()
        .map(String::from)
}

// ============================================================
// Phase B: Reflexion — Verbal RL from failures
// ============================================================

/// A single reflection on a failed run
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reflection {
    pub request_summary: String,
    pub what_went_wrong: String,
    pub what_to_do_instead: String,
    pub score: f64,
    pub reflected_at: String,
}

/// Stored reflections for a request type (max 5, oldest dropped)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReflectionStore {
    pub request_type: String,
    pub reflections: Vec<Reflection>,
}

const MAX_REFLECTIONS: usize = 5;
const FAILURE_THRESHOLD: f64 = 0.5;

/// Check if a trajectory warrants reflection (low score = failure)
pub fn should_reflect(trajectory: &Trajectory) -> bool {
    trajectory.rewards.total < FAILURE_THRESHOLD && trajectory.outcome != "cancelled"
}

/// Reflect on a failed trajectory — ask the LLM what went wrong.
/// Stores the reflection for future context injection.
pub async fn reflect_on_failure(
    config: &Config,
    base: &Path,
    trajectory: &Trajectory,
) -> Option<Reflection> {
    if !should_reflect(trajectory) {
        return None;
    }

    debug!(
        request_type = trajectory.request_type,
        score = trajectory.rewards.total,
        "Reflecting on failure"
    );

    let prompt = build_reflection_prompt(trajectory);
    let response = call_llm(config, &prompt).await?;
    let reflection = parse_reflection(&response, trajectory)?;

    // Load existing reflections, append, trim to max
    let mut store = load_reflection_store(base, &trajectory.request_type)
        .unwrap_or_else(|| ReflectionStore {
            request_type: trajectory.request_type.clone(),
            reflections: Vec::new(),
        });

    store.reflections.push(reflection.clone());

    // Keep only the most recent MAX_REFLECTIONS
    if store.reflections.len() > MAX_REFLECTIONS {
        let drain_count = store.reflections.len() - MAX_REFLECTIONS;
        store.reflections.drain(..drain_count);
    }

    save_reflection_store(base, &store);

    Some(reflection)
}

/// Load stored reflections for a request type
pub fn load_reflections(base: &Path, request_type: &str) -> Vec<Reflection> {
    load_reflection_store(base, request_type)
        .map(|s| s.reflections)
        .unwrap_or_default()
}

fn load_reflection_store(base: &Path, request_type: &str) -> Option<ReflectionStore> {
    let path = base.join(format!("memory/learned/reflections_{request_type}.json"));
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

fn save_reflection_store(base: &Path, store: &ReflectionStore) {
    let dir = base.join("memory/learned");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let _ = std::fs::write(
            dir.join(format!("reflections_{}.json", store.request_type)),
            json,
        );
    }
}

fn build_reflection_prompt(trajectory: &Trajectory) -> String {
    let tools: Vec<&str> = trajectory.tool_calls.iter().map(|tc| tc.tool.as_str()).collect();
    let failed_tools: Vec<String> = trajectory.tool_calls.iter()
        .filter(|tc| !tc.success)
        .map(|tc| format!("{} (args: {})", tc.tool, truncate(&tc.args_summary, 80)))
        .collect();
    let skills = if trajectory.skills_loaded.is_empty() {
        "none".to_string()
    } else {
        trajectory.skills_loaded.join(", ")
    };

    format!(
        "An autonomous agent run failed. Analyze what went wrong and how to avoid it.\n\n\
         Request: {}\n\
         Request type: {}\n\
         Score: {:.2}/1.0\n\
         Tools used: {}\n\
         Failed tools: {}\n\
         Skills loaded: {}\n\
         Sub-agents spawned: {}\n\
         Total tool calls: {}\n\
         Outcome: {}\n\n\
         Reward breakdown:\n\
         - Completion: {:.2}\n\
         - No errors: {:.2}\n\
         - Efficiency: {:.2}\n\
         - Self-score: {:.2}\n\n\
         Respond with exactly two lines:\n\
         WRONG: <one sentence describing what went wrong>\n\
         FIX: <one sentence describing what to do instead next time>",
        truncate(&trajectory.request, 200),
        trajectory.request_type,
        trajectory.rewards.total,
        tools.join(" → "),
        if failed_tools.is_empty() { "none".to_string() } else { failed_tools.join(", ") },
        skills,
        trajectory.sub_agents_spawned,
        trajectory.tool_count,
        trajectory.outcome,
        trajectory.rewards.completion,
        trajectory.rewards.no_errors,
        trajectory.rewards.efficiency,
        trajectory.rewards.self_score,
    )
}

fn parse_reflection(response: &str, trajectory: &Trajectory) -> Option<Reflection> {
    let mut wrong = None;
    let mut fix = None;

    for line in response.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("WRONG:") {
            wrong = Some(rest.trim().to_string());
        } else if let Some(rest) = trimmed.strip_prefix("FIX:") {
            fix = Some(rest.trim().to_string());
        }
    }

    Some(Reflection {
        request_summary: truncate(&trajectory.request, 100),
        what_went_wrong: wrong.unwrap_or_else(|| response.lines().next().unwrap_or("Unknown failure").to_string()),
        what_to_do_instead: fix.unwrap_or_else(|| "Review approach before executing".to_string()),
        score: trajectory.rewards.total,
        reflected_at: chrono::Utc::now().to_rfc3339(),
    })
}
