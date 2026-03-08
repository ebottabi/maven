//! Phase 2: Experience retrieval and context injection.
//!
//! Finds similar past successful trajectories and extracts tool-use patterns
//! to inject as context, teaching the agent from its own history.
//! Now also incorporates bandit recommendations for spawn/skill/test-first decisions.

use super::bandit::{BanditStore, RequestFeatures};
use super::trajectory::{self, Trajectory};
use std::collections::HashMap;
use std::path::Path;

/// A distilled tool-use pattern from past trajectories
struct ToolPattern {
    #[allow(dead_code)]
    tools_sequence: Vec<String>,
    avg_score: f64,
    count: usize,
}

/// Generate experience context with optional bandit recommendations.
/// Accepts a pre-classified request_type and optional features for contextual bandits.
pub fn generate_context_with_bandits(
    base: &Path,
    request_type: &str,
    bandits: Option<&BanditStore>,
    features: Option<&RequestFeatures>,
) -> String {

    // Find high-scoring trajectories of the same type
    let similar = trajectory::load_by_type(base, &request_type, 0.7, 20);

    let mut sections = Vec::new();

    // === Phase A: Distilled insights (Training-Free GRPO) ===
    let insights = super::distill::load_insights(base, request_type);
    if !insights.is_empty() {
        let mut text = String::from("**Distilled strategies (from trajectory analysis):**\n");
        for insight in &insights {
            text.push_str(&format!("- {insight}\n"));
        }
        sections.push(text);
    }

    // === Phase B: Reflexion — past failure reflections ===
    let reflections = super::distill::load_reflections(base, request_type);
    if !reflections.is_empty() {
        let mut text = String::from("**Past failures to avoid:**\n");
        for r in &reflections {
            text.push_str(&format!(
                "- ⚠ {} → Fix: {}\n",
                r.what_went_wrong, r.what_to_do_instead
            ));
        }
        sections.push(text);
    }

    // === Bandit-driven recommendations ===
    if let Some(bandits) = bandits {
        if let Some(bandit_text) = format_bandit_recommendations(bandits, request_type, features) {
            sections.push(bandit_text);
        }
    }

    if !similar.is_empty() {
        // === Section 1: Tool-use patterns ===
        if let Some(pattern_text) = extract_tool_patterns(&similar, &request_type) {
            sections.push(pattern_text);
        }

        // === Section 2: Common successful queries ===
        if let Some(query_text) = extract_successful_queries(&similar) {
            sections.push(query_text);
        }

        // === Section 3: Skills that worked ===
        if let Some(skill_text) = extract_skill_recommendations(&similar) {
            sections.push(skill_text);
        }

        // === Section 4: Sub-agent effectiveness (trajectory-based) ===
        if let Some(spawn_text) = extract_spawn_insights(&similar) {
            sections.push(spawn_text);
        }
    }

    if sections.is_empty() {
        return String::new();
    }

    let count = similar.len();
    let mut output = if count > 0 {
        format!(
            "## Learned Patterns (from {} past {} analyses)\n\n",
            count, request_type
        )
    } else {
        "## Experience-Based Recommendations\n\n".to_string()
    };
    output.push_str(&sections.join("\n"));
    output
}

/// Format bandit recommendations into advisory text.
/// Uses contextual bandits (LinUCB) when features are available, falls back to Thompson Sampling.
fn format_bandit_recommendations(
    bandits: &BanditStore,
    request_type: &str,
    features: Option<&RequestFeatures>,
) -> Option<String> {
    let mut lines = Vec::new();

    // Spawn recommendation — contextual if features available
    let spawn_rec = match features {
        Some(f) => bandits.should_spawn_contextual(request_type, f),
        None => bandits.should_spawn(request_type),
    };
    match spawn_rec {
        Some(true) => {
            let conf = bandits
                .spawn_confidence(request_type)
                .unwrap_or(0.0);
            lines.push(format!(
                "- **Sub-agents recommended** for {} tasks ({:.0}% confidence from bandit)",
                request_type,
                conf * 100.0
            ));
        }
        Some(false) => {
            let conf = bandits
                .spawn_confidence(request_type)
                .unwrap_or(0.0);
            lines.push(format!(
                "- **Direct execution preferred** for {} tasks ({:.0}% confidence — avoid sub-agents)",
                request_type,
                (1.0 - conf) * 100.0
            ));
        }
        None => {} // not enough data, stay silent
    }

    // Skill recommendation — contextual if features available
    let skill_rec = match features {
        Some(f) => bandits.should_load_skill_contextual(request_type, f),
        None => bandits.should_load_skill(request_type),
    };
    match skill_rec {
        Some(true) => {
            lines.push(format!(
                "- **Loading a skill is recommended** for {} tasks — check the skill catalog",
                request_type
            ));
        }
        Some(false) => {
            lines.push(format!(
                "- **Skills not needed** for {} tasks — direct execution has been more effective",
                request_type
            ));
        }
        None => {}
    }

    // Probe-first recommendation — contextual if features available
    let probe_rec = match features {
        Some(f) => bandits.should_probe_first_contextual(request_type, f),
        None => bandits.should_probe_first(request_type),
    };
    match probe_rec {
        Some(true) => {
            lines.push(
                "- **Probe before executing** — validate inputs (check files exist, test queries, verify URLs) before full execution. This has reduced errors.".to_string()
            );
        }
        Some(false) => {
            // Don't actively recommend skipping probes — just stay silent
        }
        None => {}
    }

    if lines.is_empty() {
        return None;
    }

    Some(format!(
        "**Data-driven recommendations (from bandit optimization):**\n{}\n",
        lines.join("\n")
    ))
}

/// Extract the most common successful tool-use sequences
fn extract_tool_patterns(trajectories: &[Trajectory], request_type: &str) -> Option<String> {
    if trajectories.len() < 2 {
        return None;
    }

    let mut patterns: HashMap<String, ToolPattern> = HashMap::new();

    for traj in trajectories {
        let mut tools: Vec<String> = traj.tool_calls.iter().map(|tc| tc.tool.clone()).collect();
        tools.dedup();
        let signature = tools.join(" → ");

        let entry = patterns.entry(signature).or_insert_with(|| ToolPattern {
            tools_sequence: tools.clone(),
            avg_score: 0.0,
            count: 0,
        });
        entry.avg_score = (entry.avg_score * entry.count as f64 + traj.rewards.total)
            / (entry.count + 1) as f64;
        entry.count += 1;
    }

    let mut ranked: Vec<_> = patterns
        .into_iter()
        .filter(|(_, p)| p.count >= 2)
        .collect();
    ranked.sort_by(|a, b| {
        b.1.avg_score
            .partial_cmp(&a.1.avg_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if ranked.is_empty() {
        return None;
    }

    let mut text = format!("**Effective tool patterns for {request_type}:**\n");
    for (sig, pattern) in ranked.iter().take(3) {
        text.push_str(&format!(
            "- {} (score: {:.0}%, used {}x)\n",
            sig,
            pattern.avg_score * 100.0,
            pattern.count
        ));
    }

    let avg_tools: f64 =
        trajectories.iter().map(|t| t.tool_count as f64).sum::<f64>() / trajectories.len() as f64;
    text.push_str(&format!("- Average tool calls: {:.1}\n", avg_tools));

    Some(text)
}

/// Extract SQL patterns that appeared in high-scoring trajectories
fn extract_successful_queries(trajectories: &[Trajectory]) -> Option<String> {
    let mut query_snippets: Vec<(String, f64)> = Vec::new();

    for traj in trajectories.iter().filter(|t| t.rewards.total >= 0.8) {
        for tc in &traj.tool_calls {
            if tc.tool == "clickhouse_query" && tc.success {
                let snippet: String = tc.args_summary.chars().take(150).collect();
                if !snippet.is_empty() {
                    query_snippets.push((snippet, traj.rewards.total));
                }
            }
        }
    }

    if query_snippets.is_empty() {
        return None;
    }

    let mut seen = std::collections::HashSet::new();
    let mut unique: Vec<(String, f64)> = Vec::new();
    for (q, score) in query_snippets {
        let key: String = q.chars().take(50).collect();
        if seen.insert(key) {
            unique.push((q, score));
        }
    }
    unique.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut text = String::from("**Successful query patterns:**\n");
    for (query, _) in unique.iter().take(3) {
        text.push_str(&format!("- `{}`\n", query));
    }

    Some(text)
}

/// Which skills were most effective
fn extract_skill_recommendations(trajectories: &[Trajectory]) -> Option<String> {
    let mut skill_scores: HashMap<String, (f64, usize)> = HashMap::new();

    for traj in trajectories {
        for skill in &traj.skills_loaded {
            let entry = skill_scores.entry(skill.clone()).or_insert((0.0, 0));
            entry.0 += traj.rewards.total;
            entry.1 += 1;
        }
    }

    if skill_scores.is_empty() {
        return None;
    }

    let mut ranked: Vec<_> = skill_scores
        .into_iter()
        .map(|(skill, (total_score, count))| (skill, total_score / count as f64, count))
        .collect();
    ranked.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut text = String::from("**Skill effectiveness:**\n");
    for (skill, avg_score, count) in ranked.iter().take(5) {
        text.push_str(&format!(
            "- {} — {:.0}% avg score ({} uses)\n",
            skill,
            avg_score * 100.0,
            count
        ));
    }

    Some(text)
}

/// Whether spawning sub-agents helped for this request type
fn extract_spawn_insights(trajectories: &[Trajectory]) -> Option<String> {
    let with_spawn: Vec<&Trajectory> = trajectories
        .iter()
        .filter(|t| t.sub_agents_spawned > 0)
        .collect();
    let without_spawn: Vec<&Trajectory> = trajectories
        .iter()
        .filter(|t| t.sub_agents_spawned == 0)
        .collect();

    if with_spawn.is_empty() || without_spawn.is_empty() {
        return None;
    }

    let avg_with: f64 =
        with_spawn.iter().map(|t| t.rewards.total).sum::<f64>() / with_spawn.len() as f64;
    let avg_without: f64 =
        without_spawn.iter().map(|t| t.rewards.total).sum::<f64>() / without_spawn.len() as f64;

    let recommendation = if avg_with > avg_without + 0.05 {
        format!(
            "Sub-agents improved outcomes ({:.0}% vs {:.0}%)",
            avg_with * 100.0,
            avg_without * 100.0
        )
    } else if avg_without > avg_with + 0.05 {
        format!(
            "Direct execution was more effective ({:.0}% vs {:.0}%)",
            avg_without * 100.0,
            avg_with * 100.0
        )
    } else {
        format!(
            "Sub-agents had similar effectiveness ({:.0}% vs {:.0}%)",
            avg_with * 100.0,
            avg_without * 100.0
        )
    };

    Some(format!("**Sub-agent history:** {}\n", recommendation))
}

/// Find the best skill for a given request type from learned patterns.
/// Returns (skill_name, avg_score) if a clear winner exists.
pub fn best_skill_for_type(base: &Path, request_type: &str) -> Option<(String, f64)> {
    let similar = trajectory::load_by_type(base, request_type, 0.7, 50);
    if similar.is_empty() {
        return None;
    }

    let mut skill_scores: HashMap<String, (f64, usize)> = HashMap::new();
    for traj in &similar {
        for skill in &traj.skills_loaded {
            let entry = skill_scores.entry(skill.clone()).or_insert((0.0, 0));
            entry.0 += traj.rewards.total;
            entry.1 += 1;
        }
    }

    // Find the highest-scoring skill with at least 2 uses
    skill_scores
        .into_iter()
        .filter(|(_, (_, count))| *count >= 2)
        .map(|(skill, (total, count))| (skill, total / count as f64))
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
}
