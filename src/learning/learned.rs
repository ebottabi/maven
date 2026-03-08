//! Phase 3: Adaptive prompt generation from aggregated trajectory data.
//!
//! Periodically aggregates insights from all trajectories into a compact
//! "learned patterns" file. This is injected into the system prompt to give
//! the agent accumulated knowledge from past runs.

use super::trajectory::{self, Trajectory};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Aggregated learned patterns
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnedPatterns {
    pub total_trajectories: usize,
    pub avg_score: f64,
    pub tool_preferences: Vec<ToolPreference>,
    pub common_mistakes: Vec<String>,
    pub skill_rankings: Vec<SkillRanking>,
    pub spawn_recommendations: HashMap<String, SpawnRecommendation>,
    pub query_tips: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPreference {
    pub request_type: String,
    pub preferred_tools: Vec<String>,
    pub avg_tool_count: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRanking {
    pub skill: String,
    pub avg_score: f64,
    pub use_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnRecommendation {
    pub request_type: String,
    pub recommend_spawn: bool,
    pub avg_score_with: f64,
    pub avg_score_without: f64,
    pub sample_size: usize,
}

/// Aggregate patterns from all trajectories and save to disk
pub fn aggregate(base: &Path) {
    let trajectories = trajectory::load_recent(base, 500);
    if trajectories.len() < 5 {
        return; // not enough data to learn from
    }

    let total = trajectories.len();
    let avg_score: f64 = trajectories.iter().map(|t| t.rewards.total).sum::<f64>() / total as f64;

    let tool_preferences = compute_tool_preferences(&trajectories);
    let common_mistakes = find_common_mistakes(&trajectories);
    let skill_rankings = rank_skills(&trajectories);
    let spawn_recommendations = compute_spawn_recommendations(&trajectories);
    let query_tips = extract_query_tips(&trajectories);

    let patterns = LearnedPatterns {
        total_trajectories: total,
        avg_score,
        tool_preferences,
        common_mistakes,
        skill_rankings,
        spawn_recommendations,
        query_tips,
        updated_at: chrono::Utc::now().to_rfc3339(),
    };

    let dir = base.join("memory/learned");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(&patterns) {
        let _ = std::fs::write(dir.join("patterns.json"), json);
    }
}

/// Load learned patterns from disk
pub fn load(base: &Path) -> Option<LearnedPatterns> {
    let path = base.join("memory/learned/patterns.json");
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

/// Generate a context string from learned patterns for system prompt injection
pub fn generate_prompt_section(base: &Path) -> String {
    let patterns = match load(base) {
        Some(p) => p,
        None => return String::new(),
    };

    if patterns.total_trajectories < 5 {
        return String::new();
    }

    let mut output = format!(
        "## Learned Patterns (from {} past analyses, avg score {:.0}%)\n\n",
        patterns.total_trajectories,
        patterns.avg_score * 100.0
    );

    // Tool preferences by request type
    if !patterns.tool_preferences.is_empty() {
        output.push_str("**Tool preferences by task type:**\n");
        for pref in patterns.tool_preferences.iter().take(8) {
            let tools = pref.preferred_tools.join(", ");
            output.push_str(&format!(
                "- {}: {} (avg {:.1} tools)\n",
                pref.request_type, tools, pref.avg_tool_count
            ));
        }
        output.push('\n');
    }

    // Skill rankings
    if !patterns.skill_rankings.is_empty() {
        output.push_str("**Skill effectiveness:**\n");
        for skill in patterns.skill_rankings.iter().take(6) {
            output.push_str(&format!(
                "- {} — {:.0}% avg score ({} uses)\n",
                skill.skill,
                skill.avg_score * 100.0,
                skill.use_count
            ));
        }
        output.push('\n');
    }

    // Spawn recommendations
    if !patterns.spawn_recommendations.is_empty() {
        output.push_str("**Sub-agent strategy:**\n");
        for (rtype, rec) in &patterns.spawn_recommendations {
            let advice = if rec.recommend_spawn { "recommended" } else { "not recommended" };
            output.push_str(&format!(
                "- {}: sub-agents {} ({:.0}% with vs {:.0}% without, n={})\n",
                rtype, advice,
                rec.avg_score_with * 100.0,
                rec.avg_score_without * 100.0,
                rec.sample_size
            ));
        }
        output.push('\n');
    }

    // Common mistakes
    if !patterns.common_mistakes.is_empty() {
        output.push_str("**Avoid these past mistakes:**\n");
        for mistake in patterns.common_mistakes.iter().take(5) {
            output.push_str(&format!("- {}\n", mistake));
        }
        output.push('\n');
    }

    // Query tips
    if !patterns.query_tips.is_empty() {
        output.push_str("**Query tips from experience:**\n");
        for tip in patterns.query_tips.iter().take(5) {
            output.push_str(&format!("- {}\n", tip));
        }
        output.push('\n');
    }

    output
}

// === Aggregation helpers ===

fn compute_tool_preferences(trajectories: &[Trajectory]) -> Vec<ToolPreference> {
    let mut by_type: HashMap<String, Vec<&Trajectory>> = HashMap::new();
    for t in trajectories {
        by_type.entry(t.request_type.clone()).or_default().push(t);
    }

    let mut prefs = Vec::new();
    for (rtype, trajs) in &by_type {
        if trajs.len() < 3 {
            continue;
        }

        // Only use high-scoring trajectories to learn preferences
        let good: Vec<&&Trajectory> = trajs.iter().filter(|t| t.rewards.total >= 0.7).collect();
        if good.is_empty() {
            continue;
        }

        // Count tool usage frequency
        let mut tool_counts: HashMap<String, usize> = HashMap::new();
        let mut total_tools = 0usize;
        for t in &good {
            for tc in &t.tool_calls {
                *tool_counts.entry(tc.tool.clone()).or_insert(0) += 1;
                total_tools += 1;
            }
        }

        // Top tools by frequency
        let mut ranked: Vec<_> = tool_counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1));
        let preferred: Vec<String> = ranked.into_iter()
            .take(4)
            .map(|(name, _)| name)
            .collect();

        let avg_tool_count = total_tools as f64 / good.len() as f64;

        prefs.push(ToolPreference {
            request_type: rtype.clone(),
            preferred_tools: preferred,
            avg_tool_count,
        });
    }

    prefs.sort_by(|a, b| a.request_type.cmp(&b.request_type));
    prefs
}

fn find_common_mistakes(trajectories: &[Trajectory]) -> Vec<String> {
    let mut mistakes = Vec::new();

    // Find tool calls that frequently fail
    let mut fail_counts: HashMap<String, (usize, usize)> = HashMap::new(); // tool -> (fails, total)
    for t in trajectories {
        for tc in &t.tool_calls {
            let entry = fail_counts.entry(tc.tool.clone()).or_insert((0, 0));
            if !tc.success {
                entry.0 += 1;
            }
            entry.1 += 1;
        }
    }

    for (tool, (fails, total)) in &fail_counts {
        if *total >= 5 && (*fails as f64 / *total as f64) > 0.3 {
            mistakes.push(format!(
                "{} fails {:.0}% of the time ({}/{}) — check arguments carefully",
                tool,
                *fails as f64 / *total as f64 * 100.0,
                fails,
                total
            ));
        }
    }

    // Find trajectories with low scores that were retried
    let retried: Vec<&Trajectory> = trajectories.iter()
        .filter(|t| t.rewards.no_retry < 0.5 && t.rewards.total < 0.6)
        .collect();

    if retried.len() >= 3 {
        // Find common request types that get retried
        let mut retry_types: HashMap<String, usize> = HashMap::new();
        for t in &retried {
            *retry_types.entry(t.request_type.clone()).or_insert(0) += 1;
        }
        for (rtype, count) in retry_types {
            if count >= 2 {
                mistakes.push(format!(
                    "{} tasks are frequently retried ({} times) — be more thorough",
                    rtype, count
                ));
            }
        }
    }

    mistakes
}

fn rank_skills(trajectories: &[Trajectory]) -> Vec<SkillRanking> {
    let mut skill_data: HashMap<String, (f64, usize)> = HashMap::new();

    for t in trajectories {
        for skill in &t.skills_loaded {
            let entry = skill_data.entry(skill.clone()).or_insert((0.0, 0));
            entry.0 += t.rewards.total;
            entry.1 += 1;
        }
    }

    let mut rankings: Vec<SkillRanking> = skill_data
        .into_iter()
        .filter(|(_, (_, count))| *count >= 2)
        .map(|(skill, (total, count))| SkillRanking {
            skill,
            avg_score: total / count as f64,
            use_count: count,
        })
        .collect();

    rankings.sort_by(|a, b| b.avg_score.partial_cmp(&a.avg_score).unwrap_or(std::cmp::Ordering::Equal));
    rankings
}

fn compute_spawn_recommendations(trajectories: &[Trajectory]) -> HashMap<String, SpawnRecommendation> {
    let mut by_type: HashMap<String, Vec<&Trajectory>> = HashMap::new();
    for t in trajectories {
        by_type.entry(t.request_type.clone()).or_default().push(t);
    }

    let mut recommendations = HashMap::new();

    for (rtype, trajs) in &by_type {
        let with: Vec<f64> = trajs.iter()
            .filter(|t| t.sub_agents_spawned > 0)
            .map(|t| t.rewards.total)
            .collect();
        let without: Vec<f64> = trajs.iter()
            .filter(|t| t.sub_agents_spawned == 0)
            .map(|t| t.rewards.total)
            .collect();

        if with.len() < 2 || without.len() < 2 {
            continue;
        }

        let avg_with = with.iter().sum::<f64>() / with.len() as f64;
        let avg_without = without.iter().sum::<f64>() / without.len() as f64;

        recommendations.insert(rtype.clone(), SpawnRecommendation {
            request_type: rtype.clone(),
            recommend_spawn: avg_with > avg_without + 0.03,
            avg_score_with: avg_with,
            avg_score_without: avg_without,
            sample_size: with.len() + without.len(),
        });
    }

    recommendations
}

fn extract_query_tips(trajectories: &[Trajectory]) -> Vec<String> {
    let mut tips = Vec::new();

    // Find query patterns that appear in high-scoring runs
    let good_queries: Vec<&str> = trajectories.iter()
        .filter(|t| t.rewards.total >= 0.85)
        .flat_map(|t| t.tool_calls.iter())
        .filter(|tc| tc.tool == "clickhouse_query" && tc.success)
        .map(|tc| tc.args_summary.as_str())
        .collect();

    // Check for common SQL patterns in successful queries
    let patterns = [
        ("status", "Filter by status (e.g. status='completed') in transaction queries"),
        ("toStartOf", "Use toStartOfDay/Week/Month for time aggregation"),
        ("FORMAT CSVWithNames", "Use CSVWithNames format for readable output"),
        ("LIMIT", "Always include LIMIT clause"),
    ];

    for (pattern, tip) in &patterns {
        let count = good_queries.iter().filter(|q| q.contains(pattern)).count();
        if count >= 3 {
            tips.push(tip.to_string());
        }
    }

    tips
}
