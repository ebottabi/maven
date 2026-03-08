//! Currency conversion tool via ExchangeRate-API.
//!
//! `currency_convert` — converts an amount between two currencies using live
//! exchange rates. Returns the converted amount, rate, and last update time.
//!
//! Authentication: `EXCHANGERATE_API_KEY` environment variable.
//! Free tier: 1500 requests/month.

use crate::error::{AgentError, Result};

fn get_api_key() -> std::result::Result<String, AgentError> {
    std::env::var("EXCHANGERATE_API_KEY").map_err(|_| AgentError::Tool {
        tool: "currency_convert".into(),
        message: "EXCHANGERATE_API_KEY not set in .env".into(),
    })
}

/// Convert an amount from one currency to another.
pub async fn convert(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let key = get_api_key()?;

    let from = args["from"]
        .as_str()
        .unwrap_or_default()
        .to_uppercase();
    let to = args["to"]
        .as_str()
        .unwrap_or_default()
        .to_uppercase();
    let amount = args["amount"].as_f64().unwrap_or(1.0);

    if from.is_empty() || to.is_empty() {
        return Ok("Error: 'from' and 'to' currency codes are required (e.g. USD, EUR, NGN)".into());
    }

    let url = format!(
        "https://v6.exchangerate-api.com/v6/{}/pair/{}/{}/{}",
        key, from, to, amount
    );

    let client = reqwest::Client::new();
    let resp = client.get(&url).send().await.map_err(|e| AgentError::Tool {
        tool: "currency_convert".into(),
        message: format!("ExchangeRate API error: {e}"),
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("ExchangeRate API error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let result = body["result"].as_str().unwrap_or("");

    if result != "success" {
        let error = body["error-type"].as_str().unwrap_or("unknown error");
        return Ok(format!("Currency conversion failed: {error}"));
    }

    let rate = body["conversion_rate"].as_f64().unwrap_or(0.0);
    let converted = body["conversion_result"].as_f64().unwrap_or(0.0);
    let last_update = body["time_last_update_utc"].as_str().unwrap_or("");

    Ok(format!(
        "**{:.2} {} = {:.2} {}**\n\nExchange rate: 1 {} = {:.6} {}\nLast updated: {}",
        amount, from, converted, to, from, rate, to, last_update
    ))
}
