//! Tool implementations for the memory system.
//!
//! Three tools:
//! - `memory_store`    — save a fact, preference, entity, or relationship
//! - `memory_search`   — semantic search over stored knowledge
//! - `memory_entities` — query entity relationships

use crate::error::Result;
use crate::memory;

/// Execute `memory_store` — save content to persistent memory.
pub fn store(arguments: &str) -> Result<String> {
    let base = crate::config::runtime_dir();
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let conn = memory::open_db(&base).map_err(|e| crate::error::AgentError::Tool {
        tool: "memory_store".into(),
        message: format!("Failed to open memory database: {e}"),
    })?;

    let content = args["content"].as_str().unwrap_or_default();
    if content.is_empty() {
        return Ok("Error: 'content' is required".into());
    }

    let category = args["category"].as_str().unwrap_or("fact");
    let source = args["source"].as_str().unwrap_or("agent_inferred");

    let mut results = Vec::new();

    // Store the fact
    match memory::store_fact(&conn, content, category, source) {
        Ok(msg) => results.push(msg),
        Err(e) => results.push(format!("Error storing fact: {e}")),
    }

    // If entities are provided, store them
    if let Some(entities) = args["entities"].as_array() {
        for entity in entities {
            let name = entity["name"].as_str().unwrap_or_default();
            let etype = entity["type"].as_str().unwrap_or("unknown");
            let props = entity
                .get("properties")
                .cloned()
                .unwrap_or(serde_json::json!({}));
            if !name.is_empty() {
                match memory::store_entity(&conn, name, etype, &props) {
                    Ok(msg) => results.push(msg),
                    Err(e) => results.push(format!("Error storing entity '{name}': {e}")),
                }
            }
        }
    }

    // If relationships are provided, store them
    if let Some(rels) = args["relationships"].as_array() {
        for rel in rels {
            let from = rel["from"].as_str().unwrap_or_default();
            let from_type = rel["from_type"].as_str().unwrap_or("unknown");
            let to = rel["to"].as_str().unwrap_or_default();
            let to_type = rel["to_type"].as_str().unwrap_or("unknown");
            let relation = rel["type"].as_str().unwrap_or("related_to");
            let props = rel
                .get("properties")
                .cloned()
                .unwrap_or(serde_json::json!({}));
            if !from.is_empty() && !to.is_empty() {
                match memory::store_relationship(
                    &conn, from, from_type, relation, to, to_type, &props,
                ) {
                    Ok(msg) => results.push(msg),
                    Err(e) => results.push(format!("Error storing relationship: {e}")),
                }
            }
        }
    }

    Ok(results.join("\n"))
}

/// Execute `memory_search` — find relevant facts by semantic similarity.
pub fn search(arguments: &str) -> Result<String> {
    let base = crate::config::runtime_dir();
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let conn = memory::open_db(&base).map_err(|e| crate::error::AgentError::Tool {
        tool: "memory_search".into(),
        message: format!("Failed to open memory database: {e}"),
    })?;

    let query = args["query"].as_str().unwrap_or_default();
    if query.is_empty() {
        return Ok("Error: 'query' is required".into());
    }

    let category = args["category"].as_str();
    let limit = args["limit"].as_u64().unwrap_or(5) as usize;

    let results = memory::search(&conn, query, category, limit);

    if results.is_empty() {
        return Ok(format!("No memories found matching '{query}'"));
    }

    let mut output = format!("Found {} memories:\n\n", results.len());
    for (i, r) in results.iter().enumerate() {
        output.push_str(&format!(
            "{}. [{}] (confidence: {:.0}%, relevance: {:.0}%, accessed {}x)\n   {}\n\n",
            i + 1,
            r.fact.category,
            r.fact.confidence * 100.0,
            r.score * 100.0,
            r.fact.access_count,
            r.fact.content,
        ));
    }

    Ok(output)
}

/// Execute `memory_entities` — query the entity-relationship graph.
pub fn entities(arguments: &str) -> Result<String> {
    let base = crate::config::runtime_dir();
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let conn = memory::open_db(&base).map_err(|e| crate::error::AgentError::Tool {
        tool: "memory_entities".into(),
        message: format!("Failed to open memory database: {e}"),
    })?;

    let entity = args["entity"].as_str().unwrap_or_default();
    if entity.is_empty() {
        return Ok("Error: 'entity' is required".into());
    }

    let entity_type = args["type"].as_str();
    let depth = args["depth"].as_u64().unwrap_or(1) as u32;

    let result = memory::query_entity(&conn, entity, entity_type, depth);
    Ok(result)
}
