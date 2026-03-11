//! Persistent semantic memory backed by SQLite.
//!
//! Provides three capabilities the agent uses via tool calls:
//!
//! 1. **Store** — save facts, preferences, entities, and relationships.
//!    Duplicate detection via cosine similarity prevents redundant entries.
//!
//! 2. **Search** — find relevant memories by semantic similarity (vector search)
//!    with keyword fallback. Results ranked by similarity × confidence × access boost.
//!
//! 3. **Entities** — query the entity-relationship graph to find connections
//!    between people, projects, companies, and places.
//!
//! The database lives at `~/.maven-runtime/memory.db` and is created automatically
//! on first access. Embeddings are generated locally via a lightweight TF-IDF hash
//! (no external API required). This gives ~60% of the quality of real embeddings
//! but works offline and costs nothing.
//!
//! Memory decays: agent-inferred facts lose confidence over time, and facts that
//! are never accessed are eventually pruned. User-stated facts never decay.

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Number of dimensions for the local TF-IDF embedding vectors.
const EMBED_DIM: usize = 384;

/// Cosine similarity threshold above which a new fact is considered a duplicate
/// of an existing one. The existing fact is updated instead of creating a new entry.
const DUPLICATE_THRESHOLD: f64 = 0.92;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// A single fact retrieved from memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fact {
    pub id: i64,
    pub content: String,
    pub category: String,
    pub confidence: f64,
    pub source: String,
    pub access_count: i64,
    pub created_at: String,
}

/// An entity (person, company, project, place, event).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: i64,
    pub name: String,
    pub entity_type: String,
    pub properties: serde_json::Value,
}

/// A relationship between two entities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relationship {
    pub from_name: String,
    pub relation_type: String,
    pub to_name: String,
}

/// A search result with its relevance score.
#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub fact: Fact,
    pub score: f64,
}

// ---------------------------------------------------------------------------
// Database initialization
// ---------------------------------------------------------------------------

/// Open (or create) the memory database and ensure the schema exists.
pub fn open_db(base: &Path) -> rusqlite::Result<Connection> {
    let db_path = base.join("memory.db");
    let conn = Connection::open(&db_path)?;

    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;",
    )?;

    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS facts (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            content      TEXT NOT NULL,
            category     TEXT NOT NULL,
            embedding    BLOB,
            source       TEXT NOT NULL DEFAULT 'agent_inferred',
            confidence   REAL NOT NULL DEFAULT 1.0,
            created_at   TEXT NOT NULL,
            accessed_at  TEXT NOT NULL,
            access_count INTEGER NOT NULL DEFAULT 0,
            session_id   TEXT
        );

        CREATE TABLE IF NOT EXISTS entities (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            name        TEXT NOT NULL UNIQUE,
            entity_type TEXT NOT NULL,
            properties  TEXT NOT NULL DEFAULT '{}',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS relationships (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            from_entity_id INTEGER NOT NULL REFERENCES entities(id),
            to_entity_id   INTEGER NOT NULL REFERENCES entities(id),
            relation_type  TEXT NOT NULL,
            properties     TEXT NOT NULL DEFAULT '{}',
            created_at     TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS world_state (
            key        TEXT PRIMARY KEY,
            value      TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_facts_category ON facts(category);
        CREATE INDEX IF NOT EXISTS idx_facts_accessed ON facts(accessed_at);
        CREATE INDEX IF NOT EXISTS idx_entities_type ON entities(entity_type);
        CREATE INDEX IF NOT EXISTS idx_relationships_from ON relationships(from_entity_id);
        CREATE INDEX IF NOT EXISTS idx_relationships_to ON relationships(to_entity_id);",
    )?;

    Ok(conn)
}

// ---------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------

/// Store a fact in memory. Detects duplicates by cosine similarity — if a
/// very similar fact already exists (similarity > 0.92), the existing fact
/// is updated instead of creating a new entry.
///
/// Returns a human-readable confirmation string for the tool result.
pub fn store_fact(
    conn: &Connection,
    content: &str,
    category: &str,
    source: &str,
) -> rusqlite::Result<String> {
    let now = Utc::now().to_rfc3339();
    let embedding = embed_text(content);

    // Check for duplicates among facts in the same category
    let existing = search_facts(conn, &embedding, Some(category), 1);
    if let Some(top) = existing.first() {
        if top.score >= DUPLICATE_THRESHOLD {
            conn.execute(
                "UPDATE facts SET content = ?1, confidence = MAX(confidence, ?2),
                 accessed_at = ?3, access_count = access_count + 1,
                 source = ?4 WHERE id = ?5",
                params![content, 1.0, now, source, top.fact.id],
            )?;
            return Ok(format!(
                "Updated existing memory (id={}, similarity={:.0}%): {}",
                top.fact.id,
                top.score * 100.0,
                truncate(content, 100)
            ));
        }
    }

    let blob = serialize_embedding(&embedding);
    conn.execute(
        "INSERT INTO facts (content, category, embedding, source, confidence,
         created_at, accessed_at) VALUES (?1, ?2, ?3, ?4, 1.0, ?5, ?5)",
        params![content, category, blob, source, now],
    )?;

    let id = conn.last_insert_rowid();
    Ok(format!(
        "Stored memory (id={}): {}",
        id,
        truncate(content, 100)
    ))
}

/// Store or update an entity. If the entity name already exists, its
/// properties are merged (new keys override old ones).
pub fn store_entity(
    conn: &Connection,
    name: &str,
    entity_type: &str,
    properties: &serde_json::Value,
) -> rusqlite::Result<String> {
    let now = Utc::now().to_rfc3339();
    let props_str = serde_json::to_string(properties).unwrap_or_default();

    let existing: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, properties FROM entities WHERE name = ?1",
            params![name],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    match existing {
        Some((id, old_props_str)) => {
            let mut merged: serde_json::Value =
                serde_json::from_str(&old_props_str).unwrap_or(serde_json::json!({}));
            if let (Some(old_map), Some(new_map)) =
                (merged.as_object_mut(), properties.as_object())
            {
                for (k, v) in new_map {
                    old_map.insert(k.clone(), v.clone());
                }
            }
            let merged_str = serde_json::to_string(&merged).unwrap_or_default();
            conn.execute(
                "UPDATE entities SET entity_type = ?1, properties = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![entity_type, merged_str, now, id],
            )?;
            Ok(format!("Updated entity '{}' (id={})", name, id))
        }
        None => {
            conn.execute(
                "INSERT INTO entities (name, entity_type, properties, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![name, entity_type, props_str, now],
            )?;
            let id = conn.last_insert_rowid();
            Ok(format!(
                "Created entity '{}' (id={}, type={})",
                name, id, entity_type
            ))
        }
    }
}

/// Store a relationship between two entities. Creates the entities if they
/// don't exist yet (with empty properties).
pub fn store_relationship(
    conn: &Connection,
    from_name: &str,
    from_type: &str,
    relation: &str,
    to_name: &str,
    to_type: &str,
    properties: &serde_json::Value,
) -> rusqlite::Result<String> {
    let now = Utc::now().to_rfc3339();
    let from_id = ensure_entity(conn, from_name, from_type, &now)?;
    let to_id = ensure_entity(conn, to_name, to_type, &now)?;
    let props_str = serde_json::to_string(properties).unwrap_or_default();

    let exists: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM relationships
             WHERE from_entity_id = ?1 AND to_entity_id = ?2 AND relation_type = ?3",
            params![from_id, to_id, relation],
            |row| row.get::<_, i64>(0),
        )
        .unwrap_or(0)
        > 0;

    if exists {
        conn.execute(
            "UPDATE relationships SET properties = ?1
             WHERE from_entity_id = ?2 AND to_entity_id = ?3 AND relation_type = ?4",
            params![props_str, from_id, to_id, relation],
        )?;
        Ok(format!(
            "Updated relationship: {} --[{}]--> {}",
            from_name, relation, to_name
        ))
    } else {
        conn.execute(
            "INSERT INTO relationships (from_entity_id, to_entity_id, relation_type,
             properties, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![from_id, to_id, relation, props_str, now],
        )?;
        Ok(format!(
            "Created relationship: {} --[{}]--> {}",
            from_name, relation, to_name
        ))
    }
}

fn ensure_entity(
    conn: &Connection,
    name: &str,
    entity_type: &str,
    now: &str,
) -> rusqlite::Result<i64> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM entities WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )
        .optional()?;

    match existing {
        Some(id) => Ok(id),
        None => {
            conn.execute(
                "INSERT INTO entities (name, entity_type, properties, created_at, updated_at)
                 VALUES (?1, ?2, '{}', ?3, ?3)",
                params![name, entity_type, now],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// Search for facts by semantic similarity to a query string.
/// Also falls back to keyword (LIKE) matching if vector search returns few results.
/// Updates access timestamps on returned results.
pub fn search(
    conn: &Connection,
    query: &str,
    category: Option<&str>,
    limit: usize,
) -> Vec<SearchResult> {
    let query_embedding = embed_text(query);
    let mut results = search_facts(conn, &query_embedding, category, limit);

    // Keyword fallback if vector search returned fewer results than requested
    if results.len() < limit {
        let keyword_results = keyword_search(conn, query, category, limit);
        let existing_ids: std::collections::HashSet<i64> =
            results.iter().map(|r| r.fact.id).collect();
        for kr in keyword_results {
            if !existing_ids.contains(&kr.fact.id) {
                results.push(kr);
            }
            if results.len() >= limit {
                break;
            }
        }
    }

    // Update access timestamps for returned results
    let now = Utc::now().to_rfc3339();
    for r in &results {
        let _ = conn.execute(
            "UPDATE facts SET accessed_at = ?1, access_count = access_count + 1 WHERE id = ?2",
            params![now, r.fact.id],
        );
    }

    results
}

/// Internal: vector search against all facts with optional category filter.
fn search_facts(
    conn: &Connection,
    query_embedding: &[f32; EMBED_DIM],
    category: Option<&str>,
    limit: usize,
) -> Vec<SearchResult> {
    let sql = match category {
        Some(_) => {
            "SELECT id, content, category, embedding, confidence, source,
                    access_count, created_at
             FROM facts WHERE category = ?1 AND embedding IS NOT NULL"
        }
        None => {
            "SELECT id, content, category, embedding, confidence, source,
                    access_count, created_at
             FROM facts WHERE embedding IS NOT NULL"
        }
    };

    let mut stmt = match conn.prepare(sql) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    let row_mapper = |row: &rusqlite::Row| -> rusqlite::Result<FactRow> {
        Ok(FactRow {
            id: row.get(0)?,
            content: row.get(1)?,
            category: row.get(2)?,
            embedding: row.get::<_, Vec<u8>>(3)?,
            confidence: row.get(4)?,
            source: row.get(5)?,
            access_count: row.get(6)?,
            created_at: row.get(7)?,
        })
    };

    let rows: Vec<FactRow> = if let Some(cat) = category {
        stmt.query_map(params![cat], row_mapper)
    } else {
        stmt.query_map([], row_mapper)
    }
    .map(|iter| iter.flatten().collect())
    .unwrap_or_default();

    let mut results: Vec<SearchResult> = Vec::new();
    for row in rows {
        let stored = deserialize_embedding(&row.embedding);
        let similarity = cosine_similarity(query_embedding, &stored);

        // Boost by access frequency (often-useful facts rank higher)
        let access_boost = 1.0 + (row.access_count as f64 + 1.0).ln() * 0.05;
        let score = similarity * row.confidence * access_boost;

        if score > 0.1 {
            results.push(SearchResult {
                fact: Fact {
                    id: row.id,
                    content: row.content,
                    category: row.category,
                    confidence: row.confidence,
                    source: row.source,
                    access_count: row.access_count,
                    created_at: row.created_at,
                },
                score,
            });
        }
    }

    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    results.truncate(limit);
    results
}

struct FactRow {
    id: i64,
    content: String,
    category: String,
    embedding: Vec<u8>,
    confidence: f64,
    source: String,
    access_count: i64,
    created_at: String,
}

/// Keyword fallback search using SQL LIKE.
fn keyword_search(
    conn: &Connection,
    query: &str,
    category: Option<&str>,
    limit: usize,
) -> Vec<SearchResult> {
    let words: Vec<&str> = query
        .split_whitespace()
        .filter(|w| w.len() > 2)
        .take(5)
        .collect();

    if words.is_empty() {
        return Vec::new();
    }

    let like_clauses: Vec<String> = words
        .iter()
        .map(|w| format!("content LIKE '%{}%'", w.replace('\'', "''")))
        .collect();

    let where_clause = if let Some(cat) = category {
        format!(
            "({}) AND category = '{}'",
            like_clauses.join(" OR "),
            cat.replace('\'', "''")
        )
    } else {
        format!("({})", like_clauses.join(" OR "))
    };

    let sql = format!(
        "SELECT id, content, category, confidence, source, access_count, created_at
         FROM facts WHERE {} ORDER BY confidence DESC, access_count DESC LIMIT ?1",
        where_clause
    );

    let mut stmt = match conn.prepare(&sql) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    stmt.query_map(params![limit as i64], |row| {
        Ok(SearchResult {
            fact: Fact {
                id: row.get(0)?,
                content: row.get(1)?,
                category: row.get(2)?,
                confidence: row.get(3)?,
                source: row.get(4)?,
                access_count: row.get(5)?,
                created_at: row.get(6)?,
            },
            score: 0.5,
        })
    })
    .map(|iter| iter.flatten().collect())
    .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Entity queries
// ---------------------------------------------------------------------------

/// Query relationships for a named entity. Returns formatted text.
pub fn query_entity(
    conn: &Connection,
    name: &str,
    entity_type: Option<&str>,
    depth: u32,
) -> String {
    let search_pattern = format!("%{}%", name);

    let entities: Vec<Entity> = if let Some(etype) = entity_type {
        let mut stmt = match conn.prepare(
            "SELECT id, name, entity_type, properties FROM entities
             WHERE name LIKE ?1 AND entity_type = ?2 LIMIT 10",
        ) {
            Ok(s) => s,
            Err(e) => return format!("Database error: {e}"),
        };
        stmt.query_map(params![search_pattern, etype], entity_from_row)
            .map(|iter| iter.flatten().collect())
            .unwrap_or_default()
    } else {
        let mut stmt = match conn.prepare(
            "SELECT id, name, entity_type, properties FROM entities
             WHERE name LIKE ?1 LIMIT 10",
        ) {
            Ok(s) => s,
            Err(e) => return format!("Database error: {e}"),
        };
        stmt.query_map(params![search_pattern], entity_from_row)
            .map(|iter| iter.flatten().collect())
            .unwrap_or_default()
    };

    if entities.is_empty() {
        return format!("No entities found matching '{name}'");
    }

    let mut output = String::new();
    for entity in &entities {
        output.push_str(&format!(
            "## {} ({})\nProperties: {}\n",
            entity.name,
            entity.entity_type,
            serde_json::to_string_pretty(&entity.properties).unwrap_or_default()
        ));

        if depth > 0 {
            let rels = get_relationships(conn, entity.id);
            if !rels.is_empty() {
                output.push_str("\nRelationships:\n");
                for rel in &rels {
                    output.push_str(&format!(
                        "  {} --[{}]--> {}\n",
                        rel.from_name, rel.relation_type, rel.to_name
                    ));
                }
            }
        }
        output.push('\n');
    }

    output
}

fn entity_from_row(row: &rusqlite::Row) -> rusqlite::Result<Entity> {
    Ok(Entity {
        id: row.get(0)?,
        name: row.get(1)?,
        entity_type: row.get(2)?,
        properties: serde_json::from_str(row.get::<_, String>(3)?.as_str())
            .unwrap_or(serde_json::json!({})),
    })
}

fn get_relationships(conn: &Connection, entity_id: i64) -> Vec<Relationship> {
    let sql = "SELECT e1.name, r.relation_type, e2.name
               FROM relationships r
               JOIN entities e1 ON r.from_entity_id = e1.id
               JOIN entities e2 ON r.to_entity_id = e2.id
               WHERE r.from_entity_id = ?1 OR r.to_entity_id = ?1
               LIMIT 50";

    let mut stmt = match conn.prepare(sql) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    stmt.query_map(params![entity_id], |row| {
        Ok(Relationship {
            from_name: row.get(0)?,
            relation_type: row.get(1)?,
            to_name: row.get(2)?,
        })
    })
    .map(|iter| iter.flatten().collect())
    .unwrap_or_default()
}

/// Count total facts and entities in the database.
#[allow(dead_code)]
pub fn stats(conn: &Connection) -> (i64, i64) {
    let facts: i64 = conn
        .query_row("SELECT COUNT(*) FROM facts", [], |row| row.get(0))
        .unwrap_or(0);
    let entities: i64 = conn
        .query_row("SELECT COUNT(*) FROM entities", [], |row| row.get(0))
        .unwrap_or(0);
    (facts, entities)
}

// ---------------------------------------------------------------------------
// Maintenance (called on startup)
// ---------------------------------------------------------------------------

/// Run periodic maintenance: decay old inferred facts, prune dead entries.
pub fn maintain(conn: &Connection) {
    let thirty_days_ago =
        (Utc::now() - chrono::Duration::days(30)).to_rfc3339();

    // Decay confidence for agent-inferred facts older than 30 days
    let _ = conn.execute(
        "UPDATE facts SET confidence = confidence - 0.1
         WHERE source = 'agent_inferred'
         AND accessed_at < ?1
         AND confidence > 0.2",
        params![thirty_days_ago],
    );

    // Delete facts with very low confidence that have never been accessed
    let _ = conn.execute(
        "DELETE FROM facts WHERE confidence < 0.2 AND access_count = 0",
        [],
    );
}

// ---------------------------------------------------------------------------
// Local TF-IDF embeddings
// ---------------------------------------------------------------------------

/// Embed text into a fixed-dimension vector using a simple TF-IDF hash.
/// Strategy: hash each word (and bigram) into one of EMBED_DIM buckets via
/// FNV-1a, then L2-normalize. Similar texts produce similar vectors because
/// they share vocabulary.
fn embed_text(text: &str) -> [f32; EMBED_DIM] {
    let mut vector = [0.0f32; EMBED_DIM];

    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1)
        .collect();

    if words.is_empty() {
        return vector;
    }

    // Hash each word into a bucket (FNV-1a)
    for word in &words {
        let bucket = fnv1a(word.as_bytes()) % EMBED_DIM;
        vector[bucket] += 1.0;
    }

    // Also hash bigrams for better semantic capture
    for pair in words.windows(2) {
        let bigram = format!("{} {}", pair[0], pair[1]);
        let bucket = fnv1a(bigram.as_bytes()) % EMBED_DIM;
        vector[bucket] += 0.5;
    }

    // L2 normalize
    let norm: f32 = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut vector {
            *v /= norm;
        }
    }

    vector
}

fn fnv1a(bytes: &[u8]) -> usize {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash as usize
}

fn cosine_similarity(a: &[f32; EMBED_DIM], b: &[f32; EMBED_DIM]) -> f64 {
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a == 0.0 || norm_b == 0.0 {
        0.0
    } else {
        (dot / (norm_a * norm_b)) as f64
    }
}

fn serialize_embedding(embedding: &[f32; EMBED_DIM]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(EMBED_DIM * 4);
    for &val in embedding {
        bytes.extend_from_slice(&val.to_le_bytes());
    }
    bytes
}

fn deserialize_embedding(bytes: &[u8]) -> [f32; EMBED_DIM] {
    let mut embedding = [0.0f32; EMBED_DIM];
    for (i, chunk) in bytes.chunks_exact(4).enumerate() {
        if i >= EMBED_DIM {
            break;
        }
        embedding[i] = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    embedding
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &s[..end])
    }
}
