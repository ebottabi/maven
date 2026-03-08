//! Document reading tool — read files from Google Drive or Microsoft OneDrive.
//!
//! `document_read` — searches for a document by name, then downloads and
//! returns its text content. Supports Google Docs (exported as plain text),
//! plain text files, and other formats via download.
//!
//! Auto-detects available OAuth provider (Google or Microsoft).

use crate::auth::{self, Provider};
use crate::error::{AgentError, Result};

const NO_AUTH: &str =
    "No document credentials found. Run /auth google or /auth microsoft first.";

/// Search for and read a document by name or ID.
pub async fn read(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "document_read".into(),
            message: NO_AUTH.into(),
        })?;

    let query = args["query"].as_str().unwrap_or_default();
    let file_id = args["file_id"].as_str().unwrap_or("");
    let max_results = args["max_results"].as_u64().unwrap_or(5).min(20);

    if query.is_empty() && file_id.is_empty() {
        return Ok("Error: 'query' or 'file_id' is required".into());
    }

    match provider {
        Provider::Google => {
            if !file_id.is_empty() {
                read_google_file(&token, file_id).await
            } else {
                search_google(&token, query, max_results).await
            }
        }
        Provider::Microsoft => {
            if !file_id.is_empty() {
                read_onedrive_file(&token, file_id).await
            } else {
                search_onedrive(&token, query, max_results).await
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Google Drive
// ---------------------------------------------------------------------------

async fn search_google(token: &str, query: &str, max_results: u64) -> Result<String> {
    let client = reqwest::Client::new();

    // Search for files matching the query
    let search_query = format!("name contains '{}' and trashed = false", query.replace('\'', "\\'"));
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?\
         q={}&fields=files(id,name,mimeType,modifiedTime,size)&pageSize={}",
        urlencod(&search_query),
        max_results
    );

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "document_read".into(),
            message: format!("Google Drive API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Google Drive error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let files = body["files"].as_array();

    if files.is_none() || files.unwrap().is_empty() {
        return Ok(format!("No documents found matching '{query}'"));
    }

    let files = files.unwrap();
    let mut output = format!("Found {} documents:\n\n", files.len());

    for (i, file) in files.iter().enumerate() {
        let name = file["name"].as_str().unwrap_or("(unnamed)");
        let mime = file["mimeType"].as_str().unwrap_or("");
        let modified = file["modifiedTime"].as_str().unwrap_or("");
        let id = file["id"].as_str().unwrap_or("");

        output.push_str(&format!(
            "{}. **{}** ({})\n   Modified: {} | ID: {}\n\n",
            i + 1, name, mime, modified, id
        ));
    }

    // Auto-read the first result if it's a text-compatible document
    if let Some(first) = files.first() {
        let id = first["id"].as_str().unwrap_or("");
        let mime = first["mimeType"].as_str().unwrap_or("");
        if !id.is_empty() && is_readable_mime(mime) {
            output.push_str("--- Content of first result ---\n\n");
            match read_google_file(token, id).await {
                Ok(content) => output.push_str(&content),
                Err(e) => output.push_str(&format!("(Could not read content: {})", e)),
            }
        } else {
            output.push_str("Use document_read with file_id to read a specific document.");
        }
    }

    Ok(output)
}

async fn read_google_file(token: &str, file_id: &str) -> Result<String> {
    let client = reqwest::Client::new();

    // First get the file metadata to determine type
    let meta_url = format!(
        "https://www.googleapis.com/drive/v3/files/{}?fields=name,mimeType",
        file_id
    );
    let meta_resp = client.get(&meta_url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "document_read".into(),
            message: format!("Google Drive metadata error: {e}"),
        }
    })?;

    let meta: serde_json::Value = meta_resp.json().await.unwrap_or_default();
    let mime = meta["mimeType"].as_str().unwrap_or("");
    let name = meta["name"].as_str().unwrap_or("");

    // Google Docs/Sheets/Slides need export; other files use direct download
    let content_url = if mime.starts_with("application/vnd.google-apps") {
        let export_mime = match mime {
            "application/vnd.google-apps.document" => "text/plain",
            "application/vnd.google-apps.spreadsheet" => "text/csv",
            "application/vnd.google-apps.presentation" => "text/plain",
            _ => "text/plain",
        };
        format!(
            "https://www.googleapis.com/drive/v3/files/{}?alt=media&mimeType={}",
            file_id,
            urlencod(export_mime)
        )
    } else {
        format!(
            "https://www.googleapis.com/drive/v3/files/{}?alt=media",
            file_id
        )
    };

    // For Google Docs, use the export endpoint
    let download_url = if mime == "application/vnd.google-apps.document" {
        format!(
            "https://www.googleapis.com/drive/v3/files/{}/export?mimeType=text/plain",
            file_id
        )
    } else if mime == "application/vnd.google-apps.spreadsheet" {
        format!(
            "https://www.googleapis.com/drive/v3/files/{}/export?mimeType=text/csv",
            file_id
        )
    } else {
        content_url
    };

    let resp = client.get(&download_url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "document_read".into(),
            message: format!("Google Drive download error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Download failed ({status}): {body}"));
    }

    let content = resp.text().await.unwrap_or_default();
    let truncated = truncate(&content, 10_000);
    Ok(format!("**{}** ({})\n\n{}", name, mime, truncated))
}

// ---------------------------------------------------------------------------
// Microsoft OneDrive
// ---------------------------------------------------------------------------

async fn search_onedrive(token: &str, query: &str, max_results: u64) -> Result<String> {
    let client = reqwest::Client::new();
    let url = format!(
        "https://graph.microsoft.com/v1.0/me/drive/root/search(q='{}')?\
         $top={}&$select=id,name,file,lastModifiedDateTime,size",
        query.replace('\'', ""),
        max_results
    );

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "document_read".into(),
            message: format!("OneDrive API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("OneDrive error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let files = body["value"].as_array();

    if files.is_none() || files.unwrap().is_empty() {
        return Ok(format!("No documents found matching '{query}'"));
    }

    let files = files.unwrap();
    let mut output = format!("Found {} documents:\n\n", files.len());

    for (i, file) in files.iter().enumerate() {
        let name = file["name"].as_str().unwrap_or("(unnamed)");
        let mime = file["file"]["mimeType"].as_str().unwrap_or("");
        let modified = file["lastModifiedDateTime"].as_str().unwrap_or("");
        let id = file["id"].as_str().unwrap_or("");
        let size = file["size"].as_u64().unwrap_or(0);

        output.push_str(&format!(
            "{}. **{}** ({}, {}KB)\n   Modified: {} | ID: {}\n\n",
            i + 1,
            name,
            mime,
            size / 1024,
            modified,
            id
        ));
    }

    output.push_str("Use document_read with file_id to read a specific document.");
    Ok(output)
}

async fn read_onedrive_file(token: &str, file_id: &str) -> Result<String> {
    let client = reqwest::Client::new();

    // Get file metadata
    let meta_url = format!(
        "https://graph.microsoft.com/v1.0/me/drive/items/{}?$select=name,file",
        file_id
    );
    let meta_resp = client.get(&meta_url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "document_read".into(),
            message: format!("OneDrive metadata error: {e}"),
        }
    })?;

    let meta: serde_json::Value = meta_resp.json().await.unwrap_or_default();
    let name = meta["name"].as_str().unwrap_or("");
    let mime = meta["file"]["mimeType"].as_str().unwrap_or("");

    // Download content
    let content_url = format!(
        "https://graph.microsoft.com/v1.0/me/drive/items/{}/content",
        file_id
    );
    let resp = client.get(&content_url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "document_read".into(),
            message: format!("OneDrive download error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Download failed ({status}): {body}"));
    }

    let content = resp.text().await.unwrap_or_default();
    let truncated = truncate(&content, 10_000);
    Ok(format!("**{}** ({})\n\n{}", name, mime, truncated))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn is_readable_mime(mime: &str) -> bool {
    mime.contains("text")
        || mime.contains("document")
        || mime.contains("spreadsheet")
        || mime.contains("json")
        || mime.contains("xml")
}

fn urlencod(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => r.push(c),
            _ => {
                for b in c.to_string().as_bytes() {
                    r.push_str(&format!("%{:02X}", b));
                }
            }
        }
    }
    r
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }
}
