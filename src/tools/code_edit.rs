use crate::error::Result;

pub fn execute(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let path = args["path"].as_str().unwrap_or_default();
    let old_text = args["old_text"].as_str().unwrap_or_default();
    let new_text = args["new_text"].as_str().unwrap_or_default();
    let replace_all = args["replace_all"].as_bool().unwrap_or(false);

    if path.is_empty() {
        return Ok("Error: 'path' is required".into());
    }
    if old_text.is_empty() {
        return Ok("Error: 'old_text' is required".into());
    }
    if old_text == new_text {
        return Ok("Error: old_text and new_text are identical".into());
    }

    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => return Ok(format!("Error reading {path}: {e}")),
    };

    if !content.contains(old_text) {
        return Ok(format!(
            "Error: old_text not found in {path}. Make sure the text matches exactly (including whitespace and indentation)."
        ));
    }

    if !replace_all {
        let count = content.matches(old_text).count();
        if count > 1 {
            return Ok(format!(
                "Error: old_text appears {count} times in {path}. Provide more context to make it unique, or set replace_all=true."
            ));
        }
    }

    let new_content = if replace_all {
        content.replace(old_text, new_text)
    } else {
        content.replacen(old_text, new_text, 1)
    };

    std::fs::write(path, &new_content)?;

    let replacements = if replace_all {
        content.matches(old_text).count()
    } else {
        1
    };
    Ok(format!("Edited {path}: {replacements} replacement(s) applied"))
}
