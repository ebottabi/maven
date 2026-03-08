//! Weather forecast tool via OpenWeatherMap API.
//!
//! `weather_forecast` — returns current conditions and 5-day/3-hour forecast
//! for a city. Shows temperature, humidity, wind, conditions, and precipitation.
//!
//! Authentication: `OPENWEATHERMAP_API_KEY` environment variable.

use crate::error::{AgentError, Result};

fn get_api_key() -> std::result::Result<String, AgentError> {
    std::env::var("OPENWEATHERMAP_API_KEY").map_err(|_| AgentError::Tool {
        tool: "weather_forecast".into(),
        message: "OPENWEATHERMAP_API_KEY not set in .env".into(),
    })
}

/// Get weather forecast for a city.
pub async fn forecast(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let key = get_api_key()?;

    let city = args["city"].as_str().unwrap_or_default();
    if city.is_empty() {
        return Ok("Error: 'city' is required (e.g. 'Lagos,NG' or 'London,UK')".into());
    }

    let units = args["units"].as_str().unwrap_or("metric");
    let client = reqwest::Client::new();

    // Current weather
    let current_url = format!(
        "https://api.openweathermap.org/data/2.5/weather?q={}&appid={}&units={}",
        urlencod(city),
        key,
        units
    );
    let current_resp = client.get(&current_url).send().await.map_err(|e| {
        AgentError::Tool {
            tool: "weather_forecast".into(),
            message: format!("OpenWeatherMap API error: {e}"),
        }
    })?;

    if !current_resp.status().is_success() {
        let status = current_resp.status();
        let body = current_resp.text().await.unwrap_or_default();
        return Ok(format!("Weather API error ({status}): {body}"));
    }

    let current: serde_json::Value = current_resp.json().await.unwrap_or_default();
    let unit_label = match units {
        "imperial" => "F",
        _ => "C",
    };

    let city_name = current["name"].as_str().unwrap_or(city);
    let country = current["sys"]["country"].as_str().unwrap_or("");
    let temp = current["main"]["temp"].as_f64().unwrap_or(0.0);
    let feels_like = current["main"]["feels_like"].as_f64().unwrap_or(0.0);
    let humidity = current["main"]["humidity"].as_u64().unwrap_or(0);
    let wind_speed = current["wind"]["speed"].as_f64().unwrap_or(0.0);
    let description = current["weather"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|w| w["description"].as_str())
        .unwrap_or("");

    let mut output = format!(
        "## Weather for {}, {}\n\n**Current:** {}\n\
         Temperature: {:.1}°{} (feels like {:.1}°{})\n\
         Humidity: {}% | Wind: {:.1} m/s\n\n",
        city_name, country, description, temp, unit_label, feels_like, unit_label, humidity, wind_speed
    );

    // 5-day forecast
    let forecast_url = format!(
        "https://api.openweathermap.org/data/2.5/forecast?q={}&appid={}&units={}&cnt=16",
        urlencod(city),
        key,
        units
    );
    let forecast_resp = client.get(&forecast_url).send().await;

    if let Ok(resp) = forecast_resp {
        if let Ok(forecast) = resp.json::<serde_json::Value>().await {
            if let Some(list) = forecast["list"].as_array() {
                output.push_str("**Forecast (next 48h):**\n\n");
                output.push_str("| Time | Temp | Conditions | Humidity | Wind |\n");
                output.push_str("|------|------|------------|----------|------|\n");

                for entry in list.iter().take(16) {
                    let dt = entry["dt_txt"].as_str().unwrap_or("");
                    let t = entry["main"]["temp"].as_f64().unwrap_or(0.0);
                    let h = entry["main"]["humidity"].as_u64().unwrap_or(0);
                    let w = entry["wind"]["speed"].as_f64().unwrap_or(0.0);
                    let desc = entry["weather"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|w| w["description"].as_str())
                        .unwrap_or("");

                    output.push_str(&format!(
                        "| {} | {:.1}°{} | {} | {}% | {:.1} m/s |\n",
                        dt, t, unit_label, desc, h, w
                    ));
                }
            }
        }
    }

    Ok(output)
}

fn urlencod(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' | ',' => r.push(c),
            _ => {
                for b in c.to_string().as_bytes() {
                    r.push_str(&format!("%{:02X}", b));
                }
            }
        }
    }
    r
}
