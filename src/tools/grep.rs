use crate::error::Result;
use std::path::Path;

pub fn search(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let pattern = args["pattern"].as_str().unwrap_or_default();
    let search_path = args["path"].as_str().unwrap_or(".");
    let file_glob = args["file_glob"].as_str();
    let max_results = args["max_results"].as_u64().unwrap_or(50) as usize;

    if pattern.is_empty() {
        return Ok("Error: 'pattern' is required".into());
    }

    let re = match regex::Regex::new(pattern) {
        Ok(r) => r,
        Err(e) => return Ok(format!("Invalid regex pattern: {e}")),
    };

    let glob_pattern = file_glob.map(|g| {
        let full = if g.contains('/') || g.starts_with("**") {
            format!("{search_path}/{g}")
        } else {
            format!("{search_path}/**/{g}")
        };
        glob::Pattern::new(&full).ok()
    });

    let mut matches = Vec::new();
    search_dir(Path::new(search_path), &re, &glob_pattern, &mut matches, max_results);

    if matches.is_empty() {
        return Ok(format!("No matches for '{pattern}' in {search_path}"));
    }

    let total = matches.len();
    let header = if total >= max_results {
        format!("Found {total}+ matches (showing first {max_results}):\n")
    } else {
        format!("Found {total} match(es):\n")
    };

    Ok(format!("{header}{}", matches.join("\n")))
}

fn search_dir(
    dir: &Path,
    re: &regex::Regex,
    glob_pattern: &Option<Option<glob::Pattern>>,
    matches: &mut Vec<String>,
    max: usize,
) {
    if matches.len() >= max {
        return;
    }

    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        if matches.len() >= max {
            return;
        }

        let path = entry.path();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();

        // Skip hidden dirs and common noise
        if name.starts_with('.') || name == "node_modules" || name == "target" || name == "__pycache__" {
            continue;
        }

        if path.is_dir() {
            search_dir(&path, re, glob_pattern, matches, max);
        } else if path.is_file() {
            // Check glob filter
            if let Some(Some(pat)) = glob_pattern {
                if !pat.matches_path(&path) {
                    continue;
                }
            }

            // Skip binary files (check first 512 bytes)
            if is_likely_binary(&path) {
                continue;
            }

            if let Ok(content) = std::fs::read_to_string(&path) {
                for (line_num, line) in content.lines().enumerate() {
                    if matches.len() >= max {
                        return;
                    }
                    if re.is_match(line) {
                        let display_path = path.display();
                        matches.push(format!("{display_path}:{}: {}", line_num + 1, line.trim()));
                    }
                }
            }
        }
    }
}

fn is_likely_binary(path: &Path) -> bool {
    // Skip by extension
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let binary_exts = [
        "png", "jpg", "jpeg", "gif", "ico", "bmp", "webp", "svg",
        "woff", "woff2", "ttf", "eot", "otf",
        "zip", "tar", "gz", "bz2", "xz", "7z", "rar",
        "exe", "dll", "so", "dylib", "o", "a",
        "pdf", "doc", "docx", "xls", "xlsx",
        "db", "sqlite", "rdb",
        "pyc", "class", "wasm",
    ];
    if binary_exts.contains(&ext.to_lowercase().as_str()) {
        return true;
    }

    // Check first 512 bytes for null bytes
    if let Ok(file) = std::fs::File::open(path) {
        use std::io::Read;
        let mut buf = [0u8; 512];
        let mut reader = std::io::BufReader::new(file);
        if let Ok(n) = reader.read(&mut buf) {
            return buf[..n].contains(&0);
        }
    }
    false
}
