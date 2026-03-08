use crate::error::Result;

/// Subdirectories to search for skills (after the flat prompts/skills/ dir)
const SKILL_SUBDIRS: &[&str] = &["data", "ml", "stats", "engineering", "shared", "code", "research", "ops", "learned"];

/// Resolve a skill name to its file path, searching flat then subdirectories.
/// Returns the full path if found, None otherwise.
pub fn resolve_skill_path(skill: &str) -> Option<std::path::PathBuf> {
    let base = crate::config::runtime_dir();
    let skills_dir = base.join("prompts/skills");

    // 1. Try flat: prompts/skills/{skill}.md
    let flat = skills_dir.join(format!("{skill}.md"));
    if flat.exists() {
        return Some(flat);
    }

    // 2. Try subdirectories: prompts/skills/{subdir}/{skill}.md
    for subdir in SKILL_SUBDIRS {
        let path = skills_dir.join(subdir).join(format!("{skill}.md"));
        if path.exists() {
            return Some(path);
        }
    }

    None
}

/// List all available skill names (flat + subdirectories).
pub fn list_available() -> Vec<String> {
    let base = crate::config::runtime_dir();
    let skills_dir = base.join("prompts/skills");
    let mut available = Vec::new();

    // Flat skills
    collect_skill_names(&skills_dir, &mut available);

    // Subdirectory skills
    for subdir in SKILL_SUBDIRS {
        let sub_path = skills_dir.join(subdir);
        if sub_path.is_dir() {
            collect_skill_names(&sub_path, &mut available);
        }
    }

    available.sort();
    available.dedup();
    available
}

fn collect_skill_names(dir: &std::path::Path, out: &mut Vec<String>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|e| e == "md") {
                if let Some(name) = path.file_stem() {
                    out.push(name.to_string_lossy().to_string());
                }
            }
        }
    }
}

/// Tool handler: load a skill by name
pub fn load(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let skill = args["skill"].as_str().unwrap_or_default().trim();

    if skill.is_empty() {
        return Ok("Error: skill name is required".into());
    }

    // Sanitize: only allow alphanumeric and hyphens to prevent path traversal
    if !skill.chars().all(|c| c.is_alphanumeric() || c == '-') {
        return Ok(format!("Error: invalid skill name '{skill}'"));
    }

    match resolve_skill_path(skill) {
        Some(path) => match std::fs::read_to_string(&path) {
            Ok(content) => Ok(content),
            Err(e) => Ok(format!("Error reading skill '{skill}': {e}")),
        },
        None => {
            let available = list_available();
            Ok(format!(
                "Error: skill '{skill}' not found.\nAvailable skills: {}",
                available.join(", ")
            ))
        }
    }
}
