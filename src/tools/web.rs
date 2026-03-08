use crate::error::{AgentError, Result};

pub async fn search(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let query = args["query"].as_str().unwrap_or_default();
    let num = args["num_results"].as_u64().unwrap_or(5).min(10);

    let api_key = std::env::var("TAVILY_API_KEY").map_err(|_| AgentError::Tool {
        tool: "web_search".into(),
        message: "TAVILY_API_KEY not set in .env".into(),
    })?;

    let payload = serde_json::json!({
        "api_key": api_key,
        "query": query,
        "search_depth": "basic",
        "max_results": num,
        "include_answer": true,
        "include_raw_content": false,
    });

    let client = reqwest::Client::new();
    let response = client
        .post("https://api.tavily.com/search")
        .header("Content-Type", "application/json")
        .json(&payload)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "web_search".into(),
            message: format!("HTTP error: {e}"),
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Ok(format!("Tavily error {status}: {body}"));
    }

    let body: serde_json::Value = response.json().await.map_err(|e| AgentError::Tool {
        tool: "web_search".into(),
        message: format!("Parse error: {e}"),
    })?;

    let mut output = String::new();

    if let Some(answer) = body["answer"].as_str() {
        if !answer.is_empty() {
            output.push_str(&format!("Answer: {answer}\n\n"));
        }
    }

    if let Some(results) = body["results"].as_array() {
        for (i, r) in results.iter().enumerate() {
            let title = r["title"].as_str().unwrap_or("");
            let url = r["url"].as_str().unwrap_or("");
            let snippet = r["content"].as_str().unwrap_or("");
            output.push_str(&format!("{}. {}\n   {}\n   {}\n\n", i + 1, title, url, snippet));
        }
    }

    if output.is_empty() {
        Ok(format!("No results found for: {query}"))
    } else {
        Ok(output.trim().to_string())
    }
}

pub async fn fetch(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let url = args["url"].as_str().unwrap_or_default();
    let extract = args["extract"].as_str().unwrap_or("text");

    if extract == "text" {
        if let Ok(api_key) = std::env::var("TAVILY_API_KEY") {
            if !api_key.is_empty() {
                if let Ok(result) = tavily_extract(url, &api_key).await {
                    if !result.is_empty() {
                        return Ok(result);
                    }
                }
            }
        }
    }

    direct_fetch(url, extract).await
}

async fn tavily_extract(url: &str, api_key: &str) -> Result<String> {
    let payload = serde_json::json!({
        "api_key": api_key,
        "urls": [url],
    });

    let client = reqwest::Client::new();
    let response = client
        .post("https://api.tavily.com/extract")
        .header("Content-Type", "application/json")
        .json(&payload)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "web_fetch".into(),
            message: format!("HTTP error: {e}"),
        })?;

    if !response.status().is_success() {
        return direct_fetch(url, "text").await;
    }

    let body: serde_json::Value = response.json().await.map_err(|e| AgentError::Tool {
        tool: "web_fetch".into(),
        message: format!("Parse error: {e}"),
    })?;

    if let Some(results) = body["results"].as_array() {
        if let Some(first) = results.first() {
            let text = first["raw_content"]
                .as_str()
                .or_else(|| first["content"].as_str())
                .unwrap_or("");
            if !text.is_empty() {
                return Ok(truncate_output(text));
            }
        }
    }

    direct_fetch(url, "text").await
}

async fn direct_fetch(url: &str, extract: &str) -> Result<String> {
    const MAX_BODY_SIZE: usize = 1_024 * 1_024;

    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| AgentError::Tool {
            tool: "web_fetch".into(),
            message: format!("Client error: {e}"),
        })?;

    let response = client
        .get(url)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "web_fetch".into(),
            message: format!("HTTP error: {e}"),
        })?;

    if !response.status().is_success() {
        let status = response.status();
        return Ok(format!("HTTP {status} for {url}"));
    }

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let bytes = response.bytes().await.map_err(|e| AgentError::Tool {
        tool: "web_fetch".into(),
        message: format!("Read error: {e}"),
    })?;

    let truncated_body = if bytes.len() > MAX_BODY_SIZE {
        String::from_utf8_lossy(&bytes[..MAX_BODY_SIZE]).to_string()
    } else {
        String::from_utf8_lossy(&bytes).to_string()
    };

    if content_type.contains("json") || content_type.contains("text/plain") || content_type.contains("text/csv") {
        return Ok(truncate_output(&truncated_body));
    }

    match extract {
        "html" => Ok(truncate_output(&truncated_body)),
        "links" => {
            let links = extract_links(&truncated_body);
            if links.is_empty() {
                Ok("No links found.".into())
            } else {
                Ok(links.join("\n"))
            }
        }
        _ => {
            let title = extract_title(&truncated_body);
            let text = strip_html_to_text(&truncated_body);
            let mut output = String::new();
            if !title.is_empty() {
                output.push_str(&format!("Title: {title}\n\n"));
            }
            output.push_str(&text);
            Ok(truncate_output(&output))
        }
    }
}

// === HTML helpers ===

fn truncate_output(text: &str) -> String {
    const MAX_OUTPUT: usize = 15_000;
    if text.len() > MAX_OUTPUT {
        let end = find_char_boundary(text, MAX_OUTPUT);
        format!("{}...\n\n(truncated, {} chars total)", &text[..end], text.len())
    } else {
        text.to_string()
    }
}

fn extract_title(html: &str) -> String {
    let lower = html.to_lowercase();
    if let Some(start) = lower.find("<title") {
        if let Some(tag_end) = lower[start..].find('>') {
            let content_start = start + tag_end + 1;
            if let Some(end) = lower[content_start..].find("</title>") {
                let title = &html[content_start..content_start + end];
                return title.trim().to_string();
            }
        }
    }
    String::new()
}

fn extract_links(html: &str) -> Vec<String> {
    let mut links = Vec::new();
    let lower = html.to_lowercase();
    let mut pos = 0;
    while let Some(href_pos) = lower[pos..].find("href=\"") {
        let start = pos + href_pos + 6;
        if let Some(end) = html[start..].find('"') {
            let link = &html[start..start + end];
            if link.starts_with("http://") || link.starts_with("https://") {
                if !links.contains(&link.to_string()) {
                    links.push(link.to_string());
                }
            }
        }
        pos = start;
    }
    links
}

fn strip_html_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(c);
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

fn strip_html_to_text(html: &str) -> String {
    let mut cleaned = html.to_string();
    for tag in &["script", "style", "noscript", "iframe"] {
        while let Some(start) = cleaned.find(&format!("<{tag}")) {
            if let Some(end) = cleaned[start..].find(&format!("</{tag}>")) {
                let end = start + end + tag.len() + 3;
                cleaned.replace_range(start..end, " ");
            } else {
                break;
            }
        }
    }

    let block_tags = ["<br", "<p", "<div", "<h1", "<h2", "<h3", "<h4", "<h5", "<h6", "<li", "<tr"];
    for tag in &block_tags {
        cleaned = cleaned.replace(tag, &format!("\n{tag}"));
    }

    let text = strip_html_tags(&cleaned);

    let mut result = String::new();
    let mut prev_blank = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                result.push('\n');
                prev_blank = true;
            }
        } else {
            result.push_str(trimmed);
            result.push('\n');
            prev_blank = false;
        }
    }

    result
}

fn find_char_boundary(s: &str, pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    let mut end = pos;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}
