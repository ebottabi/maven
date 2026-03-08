use crate::error::Result;
use std::collections::HashMap;

pub async fn request(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let method = args["method"].as_str().unwrap_or("GET").to_uppercase();
    let url = args["url"].as_str().unwrap_or_default();
    let headers: HashMap<String, String> = args["headers"]
        .as_object()
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let body = args["body"].as_str();

    if url.is_empty() {
        return Ok("Error: 'url' is required".into());
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| crate::error::AgentError::Tool { tool: "http_request".into(), message: format!("HTTP client error: {e}") })?;

    let mut req = match method.as_str() {
        "GET" => client.get(url),
        "POST" => client.post(url),
        "PUT" => client.put(url),
        "DELETE" => client.delete(url),
        "PATCH" => client.patch(url),
        "HEAD" => client.head(url),
        other => return Ok(format!("Unsupported HTTP method: {other}")),
    };

    for (key, value) in &headers {
        req = req.header(key.as_str(), value.as_str());
    }

    if let Some(body_str) = body {
        req = req.body(body_str.to_string());
    }

    let response = req
        .send()
        .await
        .map_err(|e| crate::error::AgentError::Tool { tool: "http_request".into(), message: format!("HTTP request failed: {e}") })?;

    let status = response.status();
    let resp_headers: Vec<String> = response
        .headers()
        .iter()
        .filter(|(k, _)| {
            let name = k.as_str().to_lowercase();
            name == "content-type" || name == "content-length" || name == "location"
        })
        .map(|(k, v)| format!("{}: {}", k, v.to_str().unwrap_or("?")))
        .collect();

    let body_text = response
        .text()
        .await
        .unwrap_or_else(|e| format!("(failed to read body: {e})"));

    // Truncate large responses
    let max_body = 10_000;
    let (body_display, truncated) = if body_text.len() > max_body {
        (&body_text[..max_body], true)
    } else {
        (body_text.as_str(), false)
    };

    let mut result = format!("HTTP {status}\n");
    if !resp_headers.is_empty() {
        result.push_str(&resp_headers.join("\n"));
        result.push('\n');
    }
    result.push('\n');
    result.push_str(body_display);
    if truncated {
        result.push_str(&format!(
            "\n... (truncated at {}KB, total {}KB)",
            max_body / 1000,
            body_text.len() / 1000
        ));
    }

    Ok(result)
}
