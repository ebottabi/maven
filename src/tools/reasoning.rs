use crate::error::Result;

pub fn think(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let thought = args["thought"].as_str().unwrap_or_default();
    Ok(thought.to_string())
}

pub fn reflect(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let observation = args["observation"].as_str().unwrap_or_default();
    let assessment = args["assessment"].as_str().unwrap_or("continue");
    Ok(format!("[observation] {observation}\n[assessment] {assessment}"))
}
