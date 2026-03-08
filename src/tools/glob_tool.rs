use crate::error::Result;

pub fn search(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let pattern = args["pattern"].as_str().unwrap_or_default();
    let base_path = args["path"].as_str().unwrap_or(".");

    if pattern.is_empty() {
        return Ok("Error: 'pattern' is required".into());
    }

    // Build full glob pattern
    let full_pattern = if pattern.starts_with('/') || pattern.starts_with("./") {
        pattern.to_string()
    } else {
        format!("{base_path}/{pattern}")
    };

    let paths = match glob::glob(&full_pattern) {
        Ok(p) => p,
        Err(e) => return Ok(format!("Invalid glob pattern: {e}")),
    };

    let max_results = 100;
    let mut results: Vec<String> = Vec::new();

    for entry in paths {
        if results.len() >= max_results {
            break;
        }
        match entry {
            Ok(path) => {
                let suffix = if path.is_dir() { "/" } else { "" };
                results.push(format!("{}{suffix}", path.display()));
            }
            Err(e) => {
                results.push(format!("(error: {e})"));
            }
        }
    }

    if results.is_empty() {
        return Ok(format!("No files matching '{pattern}' in {base_path}"));
    }

    let total = results.len();
    let header = if total >= max_results {
        format!("Found {total}+ files (showing first {max_results}):\n")
    } else {
        format!("Found {total} file(s):\n")
    };

    Ok(format!("{header}{}", results.join("\n")))
}
