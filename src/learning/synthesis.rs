//! Tool and skill synthesis from trajectories and capability gaps.
//!
//! **Tool Synthesis** (4.2): When the agent identifies a capability gap, it can
//! propose a new tool implementation. The proposal is saved to
//! `~/.maven-runtime/synthesis/tools/` for user review. Approved tools are
//! made available as Python/JS scripts executed via `code_execute`.
//!
//! **Skill Synthesis** (4.3): When a request_type accumulates enough high-scoring
//! trajectories (≥5 with avg ≥0.8), the system auto-generates a reusable skill
//! `.md` file by distilling the successful patterns. Saved to
//! `prompts/skills/learned/`.

use crate::config::Config;
use crate::error::Result;
use crate::learning::trajectory::{self, Trajectory};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;

// ---------------------------------------------------------------------------
// Tool Synthesis (4.2)
// ---------------------------------------------------------------------------

/// A proposed tool implementation awaiting user review.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolProposal {
    /// Unique identifier for this proposal.
    pub id: String,
    /// Tool name (snake_case, e.g. "slack_send").
    pub name: String,
    /// Human-readable description of what the tool does.
    pub description: String,
    /// Implementation language — "python" or "javascript".
    pub language: String,
    /// Source code for the tool implementation.
    pub code: String,
    /// JSON schema for the tool parameters (same format as ToolDef.parameters).
    pub parameters_schema: serde_json::Value,
    /// How this tool should be invoked (maps to code_execute internally).
    pub invocation_template: String,
    /// pending, approved, rejected
    pub status: String,
    pub created_at: String,
    #[serde(default)]
    pub resolved_at: Option<String>,
}

/// Directory for synthesized tool proposals.
fn synth_tools_dir(base: &Path) -> std::path::PathBuf {
    let dir = base.join("synthesis/tools");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Agent tool: propose a new tool implementation.
///
/// The agent describes what tool is needed and provides an implementation.
/// The proposal is saved for user review via `/synth list` and `/synth approve`.
pub fn propose_tool(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let name = args["name"].as_str().unwrap_or_default();
    let description = args["description"].as_str().unwrap_or_default();
    let language = args["language"].as_str().unwrap_or("python");
    let code = args["code"].as_str().unwrap_or_default();
    let parameters = &args["parameters"];

    if name.is_empty() || description.is_empty() || code.is_empty() {
        return Ok("Error: 'name', 'description', and 'code' are required".into());
    }

    // Validate name: alphanumeric + underscores only
    if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Ok(format!("Error: tool name must be alphanumeric with underscores, got '{name}'"));
    }

    // Check for duplicates
    let dir = synth_tools_dir(&base);
    let path = dir.join(format!("{name}.json"));
    if path.exists() {
        return Ok(format!("Tool '{name}' already has a proposal. Remove it first with /synth reject {name}"));
    }

    let now = Utc::now();
    let id = format!("synth_{}", &uuid::Uuid::new_v4().to_string()[..8]);

    // Build invocation template — wraps the code in a code_execute call
    let invocation = format!(
        r#"{{"code": "<user_args_injected>", "language": "{}"}}"#,
        language
    );

    let proposal = ToolProposal {
        id: id.clone(),
        name: name.to_string(),
        description: description.to_string(),
        language: language.to_string(),
        code: code.to_string(),
        parameters_schema: if parameters.is_object() {
            parameters.clone()
        } else {
            serde_json::json!({"type": "object", "properties": {}, "required": []})
        },
        invocation_template: invocation,
        status: "pending".into(),
        created_at: now.to_rfc3339(),
        resolved_at: None,
    };

    if let Ok(json) = serde_json::to_string_pretty(&proposal) {
        let _ = std::fs::write(&path, json);
    }

    Ok(format!(
        "Tool '{}' proposed (id: {}).\\n\
         Language: {}\\n\
         Description: {}\\n\
         Review with /synth list, approve with /synth approve {}",
        name, id, language, description, name
    ))
}

/// Agent tool: list all synthesized tool proposals.
pub fn list_synthesized(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let status_filter = args["status"].as_str();
    let base = crate::config::runtime_dir();
    Ok(format_synth_list(&base, status_filter))
}

/// Format synthesized tools for display.
pub fn format_synth_list(base: &Path, status_filter: Option<&str>) -> String {
    let dir = synth_tools_dir(base);
    let proposals = load_proposals(&dir);

    let filtered: Vec<&ToolProposal> = proposals
        .iter()
        .filter(|p| status_filter.is_none() || Some(p.status.as_str()) == status_filter)
        .collect();

    if filtered.is_empty() {
        let filter_msg = status_filter
            .map(|s| format!(" with status '{s}'"))
            .unwrap_or_default();
        return format!("No synthesized tools{filter_msg}.");
    }

    let mut output = format!("Synthesized tools ({}):\n\n", filtered.len());
    for p in &filtered {
        let status_badge = match p.status.as_str() {
            "pending" => "[PENDING]",
            "approved" => "[APPROVED]",
            "rejected" => "[REJECTED]",
            _ => "[?]",
        };
        output.push_str(&format!(
            "  {} {} — {}\n    Language: {} | Created: {}\n\n",
            status_badge,
            p.name,
            p.description,
            p.language,
            &p.created_at[..19],
        ));
    }
    output
}

/// Approve a synthesized tool — marks it as approved.
/// The tool becomes available as a code_execute wrapper.
pub fn approve_synth(base: &Path, name: &str) -> String {
    let dir = synth_tools_dir(base);
    let path = dir.join(format!("{name}.json"));

    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return format!("No synthesized tool found with name '{name}'"),
    };

    let mut proposal: ToolProposal = match serde_json::from_str(&content) {
        Ok(p) => p,
        Err(_) => return "Failed to parse proposal file.".into(),
    };

    if proposal.status != "pending" {
        return format!("Tool '{}' is already {}", name, proposal.status);
    }

    proposal.status = "approved".into();
    proposal.resolved_at = Some(Utc::now().to_rfc3339());

    if let Ok(json) = serde_json::to_string_pretty(&proposal) {
        let _ = std::fs::write(&path, json);
    }

    format!(
        "Tool '{}' approved. It will be available as a code_execute wrapper in future runs.",
        name
    )
}

/// Reject a synthesized tool.
pub fn reject_synth(base: &Path, name: &str) -> String {
    let dir = synth_tools_dir(base);
    let path = dir.join(format!("{name}.json"));

    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return format!("No synthesized tool found with name '{name}'"),
    };

    let mut proposal: ToolProposal = match serde_json::from_str(&content) {
        Ok(p) => p,
        Err(_) => return "Failed to parse proposal file.".into(),
    };

    proposal.status = "rejected".into();
    proposal.resolved_at = Some(Utc::now().to_rfc3339());

    if let Ok(json) = serde_json::to_string_pretty(&proposal) {
        let _ = std::fs::write(&path, json);
    }

    format!("Tool '{}' rejected.", name)
}

/// Load all approved tools — used for injecting into tool definitions at runtime.
pub fn load_approved_tools(base: &Path) -> Vec<ToolProposal> {
    let dir = synth_tools_dir(base);
    load_proposals(&dir)
        .into_iter()
        .filter(|p| p.status == "approved")
        .collect()
}

/// Execute an approved synthesized tool by wrapping it in code_execute.
///
/// Injects the user's arguments into the tool's code template and runs it
/// via the sandbox. Returns the execution output.
pub async fn execute_synth_tool(base: &Path, name: &str, arguments: &str) -> Result<String> {
    let dir = synth_tools_dir(base);
    let path = dir.join(format!("{name}.json"));

    let content = std::fs::read_to_string(&path)
        .map_err(|_| crate::error::AgentError::Tool {
            tool: name.to_string(),
            message: format!("Synthesized tool '{name}' not found"),
        })?;

    let proposal: ToolProposal = serde_json::from_str(&content)?;

    if proposal.status != "approved" {
        return Ok(format!("Tool '{name}' is not approved (status: {})", proposal.status));
    }

    // Parse user arguments
    let user_args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();

    // Inject arguments into the code as a JSON variable at the top
    let args_json = serde_json::to_string(&user_args).unwrap_or_else(|_| "{}".into());
    let full_code = match proposal.language.as_str() {
        "python" => format!(
            "import json\nARGS = json.loads('{}')\n\n{}",
            args_json.replace('\'', "\\'"),
            proposal.code
        ),
        "javascript" => format!(
            "const ARGS = JSON.parse('{}');\n\n{}",
            args_json.replace('\'', "\\'"),
            proposal.code
        ),
        _ => proposal.code.clone(),
    };

    // Execute via code sandbox
    let exec_args = serde_json::json!({
        "code": full_code,
        "language": proposal.language,
        "timeout": 30,
    });

    crate::tools::sandbox::execute(&exec_args.to_string()).await
}

fn load_proposals(dir: &Path) -> Vec<ToolProposal> {
    let mut proposals = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(proposal) = serde_json::from_str::<ToolProposal>(&content) {
                        proposals.push(proposal);
                    }
                }
            }
        }
    }
    proposals.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    proposals
}

// ---------------------------------------------------------------------------
// Skill Synthesis (4.3)
// ---------------------------------------------------------------------------

/// System prompt for the LLM that distills trajectories into a skill file.
const SKILL_SYNTH_SYSTEM: &str = r#"You are a skill synthesis engine. Given a set of successful agent trajectories for a task type, distill them into a reusable skill methodology document.

Output a markdown document following this exact structure:

# [Skill Title]

[One-sentence description of what this skill does]

## Methodology

### Step 1: [First Step Name]
[Description of what to do in this step, including which tools to use]

### Step 2: [Second Step Name]
[Continue with all steps...]

## Output Format

[Describe the expected output format — tables, reports, CSV, etc.]

## Rules
- [Key constraint or rule]
- [Another rule]
- [Include 3-7 rules]

Guidelines:
- Extract the common successful patterns from all trajectories
- Note which tools were most effective and in what order
- Include specific techniques that led to high scores
- Be concrete and actionable, not vague
- The skill should be reusable for any similar request"#;

/// Check if a request_type is ready for skill synthesis.
///
/// Conditions:
/// 1. At least 5 trajectories with score ≥ 0.8
/// 2. No existing skill already covers this type
/// 3. No previously synthesized skill for this type
pub fn should_synthesize_skill(base: &Path, request_type: &str) -> bool {
    // Check if we already have a synthesized skill
    let learned_dir = base.join("prompts/skills/learned");
    let skill_path = learned_dir.join(format!("{request_type}.md"));
    if skill_path.exists() {
        return false;
    }

    // Check trajectory count and quality
    let trajectories = trajectory::load_by_type(base, request_type, 0.8, 10);
    trajectories.len() >= 5
}

/// Synthesize a skill from high-scoring trajectories of a given type.
///
/// Sends trajectory summaries to the utility LLM and receives a structured
/// skill markdown document. Saves to `prompts/skills/learned/{type}.md`.
pub async fn synthesize_skill(
    config: &Config,
    base: &Path,
    request_type: &str,
) -> Option<String> {
    let trajectories = trajectory::load_by_type(base, request_type, 0.8, 10);
    if trajectories.len() < 5 {
        return None;
    }

    // Build trajectory summaries for the LLM
    let summaries = format_trajectory_summaries(&trajectories);

    let prompt = format!(
        "Task type: {request_type}\n\n\
         Here are {} successful trajectories for this task type. \
         Distill them into a reusable skill methodology.\n\n{summaries}",
        trajectories.len()
    );

    // Call the utility LLM
    let payload = serde_json::json!({
        "model": config.utility_model,
        "messages": [
            {"role": "system", "content": SKILL_SYNTH_SYSTEM},
            {"role": "user", "content": prompt}
        ],
        "max_tokens": 2000,
        "temperature": 0.3,
    });

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .ok()?;

    let response = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", config.openrouter_api_key))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://agentic.bitnob.com")
        .header("X-Title", "Agentic Skill Synthesis")
        .json(&payload)
        .send()
        .await
        .ok()?;

    if !response.status().is_success() {
        return None;
    }

    let body: serde_json::Value = response.json().await.ok()?;
    let skill_content = body["choices"][0]["message"]["content"].as_str()?;

    // Save to prompts/skills/learned/
    let learned_dir = base.join("prompts/skills/learned");
    let _ = std::fs::create_dir_all(&learned_dir);
    let skill_path = learned_dir.join(format!("{request_type}.md"));
    let _ = std::fs::write(&skill_path, skill_content);

    tracing::info!(
        request_type,
        path = %skill_path.display(),
        "Synthesized new skill from trajectories"
    );

    Some(skill_content.to_string())
}

/// Format trajectory summaries for the skill synthesis prompt.
fn format_trajectory_summaries(trajectories: &[Trajectory]) -> String {
    let mut output = String::new();

    for (i, traj) in trajectories.iter().enumerate() {
        output.push_str(&format!(
            "### Trajectory {} (score: {:.2})\n",
            i + 1,
            traj.rewards.total
        ));
        output.push_str(&format!(
            "Request: {}\n",
            &traj.request[..traj.request.len().min(200)]
        ));
        output.push_str(&format!(
            "Tools used ({}):\n",
            traj.tool_count
        ));
        for tc in &traj.tool_calls {
            let status = if tc.success { "ok" } else { "FAIL" };
            output.push_str(&format!(
                "  - {} [{}] {}ms — {}\n",
                tc.tool,
                status,
                tc.duration_ms,
                &tc.args_summary[..tc.args_summary.len().min(80)]
            ));
        }
        if !traj.skills_loaded.is_empty() {
            output.push_str(&format!(
                "Skills loaded: {}\n",
                traj.skills_loaded.join(", ")
            ));
        }
        output.push_str(&format!(
            "Outcome: {} | Duration: {:.1}s | Tokens: {}\n\n",
            traj.outcome, traj.duration_secs, traj.tokens_used
        ));
    }

    output
}
