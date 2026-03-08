//! Contacts lookup tool — search contacts via Google People API or Microsoft Graph.
//!
//! Returns name, email addresses, phone numbers, and organization for each
//! matching contact. Auto-detects available OAuth provider.

use crate::auth::{self, Provider};
use crate::error::{AgentError, Result};

const NO_AUTH: &str =
    "No contacts credentials found. Run /auth google or /auth microsoft first.";

/// Search contacts by name, email, or phone number.
pub async fn lookup(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let base = crate::config::runtime_dir();

    let (token, provider) = auth::get_available_token(&base)
        .await
        .ok_or_else(|| AgentError::Tool {
            tool: "contacts_lookup".into(),
            message: NO_AUTH.into(),
        })?;

    let query = args["query"].as_str().unwrap_or_default();
    let max_results = args["max_results"].as_u64().unwrap_or(10).min(50);

    if query.is_empty() {
        return Ok("Error: 'query' is required".into());
    }

    match provider {
        Provider::Google => search_google(&token, query, max_results).await,
        Provider::Microsoft => search_microsoft(&token, query, max_results).await,
    }
}

async fn search_google(token: &str, query: &str, max_results: u64) -> Result<String> {
    let client = reqwest::Client::new();
    let url = format!(
        "https://people.googleapis.com/v1/people:searchContacts?\
         query={}&readMask=names,emailAddresses,phoneNumbers,organizations&pageSize={}",
        urlencod(query),
        max_results
    );

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "contacts_lookup".into(),
            message: format!("Google People API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Google People API error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let results = body["results"].as_array();

    if results.is_none() || results.unwrap().is_empty() {
        return Ok(format!("No contacts found matching '{query}'"));
    }

    let contacts = results.unwrap();
    let mut output = format!("Found {} contacts:\n\n", contacts.len());

    for (i, result) in contacts.iter().enumerate() {
        let person = &result["person"];
        let name = person["names"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|n| n["displayName"].as_str())
            .unwrap_or("(unnamed)");

        output.push_str(&format!("{}. **{}**\n", i + 1, name));

        if let Some(emails) = person["emailAddresses"].as_array() {
            for email in emails {
                let addr = email["value"].as_str().unwrap_or("");
                let label = email["type"].as_str().unwrap_or("other");
                if !addr.is_empty() {
                    output.push_str(&format!("   Email ({}): {}\n", label, addr));
                }
            }
        }

        if let Some(phones) = person["phoneNumbers"].as_array() {
            for phone in phones {
                let number = phone["value"].as_str().unwrap_or("");
                let label = phone["type"].as_str().unwrap_or("other");
                if !number.is_empty() {
                    output.push_str(&format!("   Phone ({}): {}\n", label, number));
                }
            }
        }

        if let Some(orgs) = person["organizations"].as_array() {
            for org in orgs {
                let name = org["name"].as_str().unwrap_or("");
                let title = org["title"].as_str().unwrap_or("");
                if !name.is_empty() || !title.is_empty() {
                    output.push_str(&format!("   Organization: {} — {}\n", name, title));
                }
            }
        }

        output.push('\n');
    }

    Ok(output)
}

async fn search_microsoft(token: &str, query: &str, max_results: u64) -> Result<String> {
    let client = reqwest::Client::new();
    let url = format!(
        "https://graph.microsoft.com/v1.0/me/contacts?\
         $search=\"{query}\"&$top={max_results}&\
         $select=displayName,emailAddresses,mobilePhone,businessPhones,companyName,jobTitle",
    );

    let resp = client.get(&url).bearer_auth(token).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "contacts_lookup".into(),
            message: format!("Microsoft Contacts API error: {e}"),
        }
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Microsoft Contacts error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let contacts = body["value"].as_array();

    if contacts.is_none() || contacts.unwrap().is_empty() {
        return Ok(format!("No contacts found matching '{query}'"));
    }

    let contacts = contacts.unwrap();
    let mut output = format!("Found {} contacts:\n\n", contacts.len());

    for (i, contact) in contacts.iter().enumerate() {
        let name = contact["displayName"].as_str().unwrap_or("(unnamed)");
        output.push_str(&format!("{}. **{}**\n", i + 1, name));

        if let Some(emails) = contact["emailAddresses"].as_array() {
            for email in emails {
                let addr = email["address"].as_str().unwrap_or("");
                if !addr.is_empty() {
                    output.push_str(&format!("   Email: {}\n", addr));
                }
            }
        }

        let mobile = contact["mobilePhone"].as_str().unwrap_or("");
        if !mobile.is_empty() {
            output.push_str(&format!("   Mobile: {}\n", mobile));
        }

        if let Some(phones) = contact["businessPhones"].as_array() {
            for phone in phones {
                if let Some(p) = phone.as_str() {
                    output.push_str(&format!("   Phone: {}\n", p));
                }
            }
        }

        let company = contact["companyName"].as_str().unwrap_or("");
        let job = contact["jobTitle"].as_str().unwrap_or("");
        if !company.is_empty() || !job.is_empty() {
            output.push_str(&format!("   Organization: {} — {}\n", company, job));
        }

        output.push('\n');
    }

    Ok(output)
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
