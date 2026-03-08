//! Maps tools — place search and directions via Google Maps Platform.
//!
//! `maps_search` — find places by text query. Returns name, address, rating,
//! open status, and place ID for each result.
//!
//! `maps_directions` — get directions between two locations. Returns route
//! summary with distance, duration, and turn-by-turn steps.
//!
//! Authentication: `GOOGLE_MAPS_API_KEY` environment variable.

use crate::error::{AgentError, Result};

fn get_api_key() -> std::result::Result<String, AgentError> {
    std::env::var("GOOGLE_MAPS_API_KEY").map_err(|_| AgentError::Tool {
        tool: "maps".into(),
        message: "GOOGLE_MAPS_API_KEY not set in .env".into(),
    })
}

/// Search for places by text query (e.g. "restaurants near Lagos").
pub async fn search(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let key = get_api_key()?;

    let query = args["query"].as_str().unwrap_or_default();
    if query.is_empty() {
        return Ok("Error: 'query' is required".into());
    }

    let location = args["location"].as_str().unwrap_or("");
    let radius = args["radius"].as_u64().unwrap_or(5000); // meters

    let mut url = format!(
        "https://maps.googleapis.com/maps/api/place/textsearch/json?query={}&key={}",
        urlencod(query),
        key
    );
    if !location.is_empty() {
        url.push_str(&format!("&location={}&radius={}", urlencod(location), radius));
    }

    let client = reqwest::Client::new();
    let resp = client.get(&url).send().await.map_err(|e| AgentError::Tool {
        tool: "maps_search".into(),
        message: format!("Google Maps API error: {e}"),
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Maps API error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let status = body["status"].as_str().unwrap_or("");
    if status != "OK" && status != "ZERO_RESULTS" {
        return Ok(format!("Maps API status: {status}"));
    }

    let results = body["results"].as_array();
    if results.is_none() || results.unwrap().is_empty() {
        return Ok(format!("No places found for '{query}'"));
    }

    let places = results.unwrap();
    let mut output = format!("Found {} places:\n\n", places.len());

    for (i, place) in places.iter().take(10).enumerate() {
        let name = place["name"].as_str().unwrap_or("(unnamed)");
        let address = place["formatted_address"].as_str().unwrap_or("");
        let rating = place["rating"].as_f64().unwrap_or(0.0);
        let total_ratings = place["user_ratings_total"].as_u64().unwrap_or(0);
        let open = place["opening_hours"]["open_now"].as_bool();
        let place_id = place["place_id"].as_str().unwrap_or("");

        output.push_str(&format!("{}. **{}**\n", i + 1, name));
        output.push_str(&format!("   Address: {}\n", address));
        if rating > 0.0 {
            output.push_str(&format!(
                "   Rating: {:.1}/5 ({} reviews)\n",
                rating, total_ratings
            ));
        }
        if let Some(is_open) = open {
            output.push_str(&format!(
                "   Status: {}\n",
                if is_open { "Open now" } else { "Closed" }
            ));
        }
        output.push_str(&format!("   Place ID: {}\n\n", place_id));
    }

    Ok(output)
}

/// Get directions between two locations.
pub async fn directions(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let key = get_api_key()?;

    let origin = args["origin"].as_str().unwrap_or_default();
    let destination = args["destination"].as_str().unwrap_or_default();
    let mode = args["mode"].as_str().unwrap_or("driving");

    if origin.is_empty() || destination.is_empty() {
        return Ok("Error: 'origin' and 'destination' are required".into());
    }

    let url = format!(
        "https://maps.googleapis.com/maps/api/directions/json?\
         origin={}&destination={}&mode={}&key={}",
        urlencod(origin),
        urlencod(destination),
        mode,
        key
    );

    let client = reqwest::Client::new();
    let resp = client.get(&url).send().await.map_err(|e| AgentError::Tool {
        tool: "maps_directions".into(),
        message: format!("Google Maps Directions error: {e}"),
    })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Ok(format!("Directions API error ({status}): {body}"));
    }

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let status = body["status"].as_str().unwrap_or("");
    if status != "OK" {
        return Ok(format!("Directions API status: {status}"));
    }

    let routes = body["routes"].as_array();
    if routes.is_none() || routes.unwrap().is_empty() {
        return Ok("No routes found.".into());
    }

    let route = &routes.unwrap()[0];
    let leg = &route["legs"][0];

    let distance = leg["distance"]["text"].as_str().unwrap_or("");
    let duration = leg["duration"]["text"].as_str().unwrap_or("");
    let start_addr = leg["start_address"].as_str().unwrap_or("");
    let end_addr = leg["end_address"].as_str().unwrap_or("");

    let mut output = format!(
        "**Route: {} → {}**\nDistance: {} | Duration: {} | Mode: {}\n\n",
        start_addr, end_addr, distance, duration, mode
    );

    // Turn-by-turn steps
    if let Some(steps) = leg["steps"].as_array() {
        output.push_str("Steps:\n");
        for (i, step) in steps.iter().enumerate() {
            let instruction = step["html_instructions"].as_str().unwrap_or("");
            // Strip HTML tags from instructions
            let clean = strip_html(instruction);
            let step_dist = step["distance"]["text"].as_str().unwrap_or("");
            let step_dur = step["duration"]["text"].as_str().unwrap_or("");
            output.push_str(&format!(
                "  {}. {} ({}, {})\n",
                i + 1,
                clean,
                step_dist,
                step_dur
            ));
        }
    }

    Ok(output)
}

fn strip_html(s: &str) -> String {
    let mut result = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => result.push(c),
            _ => {}
        }
    }
    result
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
