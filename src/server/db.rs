use serde::{Deserialize, Serialize};
use sqlx::mysql::MySqlPoolOptions;
use sqlx::{FromRow, MySqlPool, Row};

pub type DbPool = MySqlPool;

/// Initialize MySQL connection pool and run migrations.
pub async fn init(mysql_url: &str) -> DbPool {
    tracing::info!(url = %mask_password(mysql_url), "Connecting to MySQL");

    let pool = MySqlPoolOptions::new()
        .max_connections(20)
        .min_connections(2)
        .connect(mysql_url)
        .await
        .unwrap_or_else(|e| panic!("Failed to connect to MySQL: {e}"));

    // Run schema migrations
    migrate(&pool).await;

    tracing::info!("MySQL connected and schema initialized");
    pool
}

/// Create tables if they don't exist.
async fn migrate(pool: &MySqlPool) {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS conversations (
            id          VARCHAR(36) PRIMARY KEY,
            title       VARCHAR(255) NOT NULL DEFAULT 'New conversation',
            model       VARCHAR(255) NOT NULL,
            created_at  TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at  TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .execute(pool)
    .await
    .expect("Failed to create conversations table");

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS messages (
            id              BIGINT AUTO_INCREMENT PRIMARY KEY,
            conversation_id VARCHAR(36) NOT NULL,
            role            VARCHAR(20) NOT NULL,
            content         MEDIUMTEXT,
            tool_calls      MEDIUMTEXT,
            tool_call_id    VARCHAR(255),
            `usage`         TEXT,
            model           VARCHAR(255),
            metadata        TEXT,
            created_at      TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_messages_conv (conversation_id, id),
            FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .execute(pool)
    .await
    .expect("Failed to create messages table");

    // Add metadata column if missing (migration for existing databases)
    let _ = sqlx::query("ALTER TABLE messages ADD COLUMN metadata TEXT AFTER model")
        .execute(pool)
        .await;

    // Runs table — tracks each agent execution within a conversation
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS runs (
            id              VARCHAR(36) PRIMARY KEY,
            conversation_id VARCHAR(36) NOT NULL,
            status          VARCHAR(20) NOT NULL DEFAULT 'queued',
            current_tool    VARCHAR(100),
            tool_args       TEXT,
            screenshot_path VARCHAR(500),
            tokens_sent     INT NOT NULL DEFAULT 0,
            tokens_recv     INT NOT NULL DEFAULT 0,
            tool_count      INT NOT NULL DEFAULT 0,
            error_message   TEXT,
            created_at      TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at      TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
            completed_at    TIMESTAMP NULL,
            FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
            INDEX idx_runs_conv (conversation_id, created_at DESC)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .execute(pool)
    .await
    .expect("Failed to create runs table");

    // Files table — tracks files created by the agent
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS files (
            id              VARCHAR(36) PRIMARY KEY,
            conversation_id VARCHAR(36) NOT NULL,
            filename        VARCHAR(255) NOT NULL,
            path            VARCHAR(512) NOT NULL,
            file_type       VARCHAR(20) NOT NULL DEFAULT 'other',
            size_bytes      BIGINT NOT NULL DEFAULT 0,
            created_at      TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
            INDEX idx_files_conv (conversation_id, created_at DESC)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .execute(pool)
    .await
    .expect("Failed to create files table");

    tracing::debug!("Database schema migrated");

    // Run events table — durable event log for UI replay
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS run_events (
            id              BIGINT AUTO_INCREMENT PRIMARY KEY,
            run_id          VARCHAR(36) NOT NULL,
            conversation_id VARCHAR(36) NOT NULL,
            event_type      VARCHAR(50) NOT NULL,
            data            MEDIUMTEXT NOT NULL,
            created_at      TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_run_events_conv (conversation_id, id),
            INDEX idx_run_events_run (run_id, id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .execute(pool)
    .await
    .expect("Failed to create run_events table");
}

// ── Data types ──────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub model: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageRow {
    pub id: i64,
    pub conversation_id: String,
    pub role: String,
    pub content: Option<String>,
    pub tool_calls: Option<String>,
    pub tool_call_id: Option<String>,
    pub usage: Option<String>,
    pub model: Option<String>,
    /// JSON metadata for tool messages: {"name","duration_ms","is_error","args_summary"}
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateConversation {
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Run {
    pub id: String,
    pub conversation_id: String,
    pub status: String,
    pub current_tool: Option<String>,
    pub tool_args: Option<String>,
    pub screenshot_path: Option<String>,
    pub tokens_sent: i32,
    pub tokens_recv: i32,
    pub tool_count: i32,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RunEvent {
    pub id: i64,
    pub run_id: String,
    pub conversation_id: String,
    pub event_type: String,
    pub data: String,
    pub created_at: String,
}

// ── Conversation CRUD ───────────────────────────────────────────

pub async fn create_conversation(db: &DbPool, model: &str) -> Conversation {
    let id = uuid::Uuid::new_v4().to_string();

    sqlx::query("INSERT INTO conversations (id, model) VALUES (?, ?)")
        .bind(&id)
        .bind(model)
        .execute(db)
        .await
        .expect("Failed to insert conversation");

    tracing::debug!(conv_id = %id, model = %model, "DB: inserted conversation");
    get_conversation(db, &id).await.unwrap()
}

pub async fn list_conversations(db: &DbPool, limit: u32, offset: u32) -> Vec<Conversation> {
    let rows = sqlx::query_as::<_, (String, String, String, String, String)>(
        "SELECT id, title, model,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM conversations ORDER BY updated_at DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let results: Vec<Conversation> = rows
        .into_iter()
        .map(|(id, title, model, created_at, updated_at)| Conversation {
            id,
            title,
            model,
            created_at,
            updated_at,
        })
        .collect();

    tracing::debug!(count = results.len(), limit, offset, "DB: listed conversations");
    results
}

pub async fn get_conversation(db: &DbPool, id: &str) -> Option<Conversation> {
    let row = sqlx::query_as::<_, (String, String, String, String, String)>(
        "SELECT id, title, model,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM conversations WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .ok()?;

    row.map(|(id, title, model, created_at, updated_at)| Conversation {
        id,
        title,
        model,
        created_at,
        updated_at,
    })
}

pub async fn delete_conversation(db: &DbPool, id: &str) -> bool {
    let result = sqlx::query("DELETE FROM conversations WHERE id = ?")
        .bind(id)
        .execute(db)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(conv_id = %id, error = %e, "DB: delete failed");
            panic!("Delete failed: {e}");
        });
    let deleted = result.rows_affected() > 0;
    tracing::debug!(conv_id = %id, deleted, "DB: delete conversation");
    deleted
}

pub async fn update_conversation_title(db: &DbPool, id: &str, title: &str) {
    sqlx::query("UPDATE conversations SET title = ? WHERE id = ?")
        .bind(title)
        .bind(id)
        .execute(db)
        .await
        .ok();
    tracing::debug!(conv_id = %id, title = %title, "DB: updated title");
}

pub async fn touch_conversation(db: &DbPool, id: &str) {
    // updated_at auto-updates via ON UPDATE CURRENT_TIMESTAMP,
    // but we force it here for explicit touch.
    sqlx::query(
        "UPDATE conversations SET updated_at = CURRENT_TIMESTAMP WHERE id = ?",
    )
    .bind(id)
    .execute(db)
    .await
    .ok();
}

// ── Message CRUD ────────────────────────────────────────────────

pub async fn insert_message(db: &DbPool, msg: &MessageRow) -> i64 {
    let result = sqlx::query(
        "INSERT INTO messages (conversation_id, role, content, tool_calls, tool_call_id, `usage`, model, metadata)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&msg.conversation_id)
    .bind(&msg.role)
    .bind(&msg.content)
    .bind(&msg.tool_calls)
    .bind(&msg.tool_call_id)
    .bind(&msg.usage)
    .bind(&msg.model)
    .bind(&msg.metadata)
    .execute(db)
    .await
    .expect("Failed to insert message");

    let id = result.last_insert_id() as i64;
    tracing::debug!(
        msg_id = id,
        conv_id = %msg.conversation_id,
        role = %msg.role,
        content_len = msg.content.as_ref().map(|c| c.len()).unwrap_or(0),
        "DB: inserted message"
    );
    id
}

pub async fn get_messages(db: &DbPool, conversation_id: &str) -> Vec<MessageRow> {
    let rows = sqlx::query(
        "SELECT id, conversation_id, role, content, tool_calls, tool_call_id, `usage`, model, metadata,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM messages WHERE conversation_id = ? ORDER BY id ASC",
    )
    .bind(conversation_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let results: Vec<MessageRow> = rows
        .iter()
        .map(|row| MessageRow {
            id: row.get("id"),
            conversation_id: row.get("conversation_id"),
            role: row.get("role"),
            content: row.get("content"),
            tool_calls: row.get("tool_calls"),
            tool_call_id: row.get("tool_call_id"),
            usage: row.get("usage"),
            model: row.get("model"),
            metadata: row.get("metadata"),
            created_at: row.get::<String, _>(9),
        })
        .collect();

    tracing::debug!(
        conv_id = %conversation_id,
        count = results.len(),
        "DB: fetched messages"
    );
    results
}

// ── Run CRUD ─────────────────────────────────────────────────────

/// Create a new run for a conversation with status "queued".
pub async fn create_run(db: &DbPool, conversation_id: &str) -> Run {
    let id = uuid::Uuid::new_v4().to_string();

    sqlx::query("INSERT INTO runs (id, conversation_id, status) VALUES (?, ?, 'queued')")
        .bind(&id)
        .bind(conversation_id)
        .execute(db)
        .await
        .expect("Failed to insert run");

    tracing::debug!(run_id = %id, conv_id = %conversation_id, "DB: created run");
    get_run(db, &id).await.unwrap()
}

/// Fetch a single run by its ID.
async fn get_run(db: &DbPool, id: &str) -> Option<Run> {
    let row = sqlx::query_as::<_, (
        String, String, String,
        Option<String>, Option<String>, Option<String>,
        i32, i32, i32,
        Option<String>,
        String, String, Option<String>,
    )>(
        "SELECT id, conversation_id, status,
                current_tool, tool_args, screenshot_path,
                tokens_sent, tokens_recv, tool_count,
                error_message,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(completed_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM runs WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .ok()?;

    row.map(|(id, conversation_id, status, current_tool, tool_args, screenshot_path,
              tokens_sent, tokens_recv, tool_count, error_message,
              created_at, updated_at, completed_at)| Run {
        id, conversation_id, status, current_tool, tool_args, screenshot_path,
        tokens_sent, tokens_recv, tool_count, error_message,
        created_at, updated_at, completed_at,
    })
}

/// Get the latest active (non-completed, non-failed) run for a conversation.
pub async fn get_active_run(db: &DbPool, conversation_id: &str) -> Option<Run> {
    let row = sqlx::query_as::<_, (
        String, String, String,
        Option<String>, Option<String>, Option<String>,
        i32, i32, i32,
        Option<String>,
        String, String, Option<String>,
    )>(
        "SELECT id, conversation_id, status,
                current_tool, tool_args, screenshot_path,
                tokens_sent, tokens_recv, tool_count,
                error_message,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(completed_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM runs
         WHERE conversation_id = ? AND status NOT IN ('completed', 'failed')
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(conversation_id)
    .fetch_optional(db)
    .await
    .ok()?;

    row.map(|(id, conversation_id, status, current_tool, tool_args, screenshot_path,
              tokens_sent, tokens_recv, tool_count, error_message,
              created_at, updated_at, completed_at)| Run {
        id, conversation_id, status, current_tool, tool_args, screenshot_path,
        tokens_sent, tokens_recv, tool_count, error_message,
        created_at, updated_at, completed_at,
    })
}

/// Get the most recent run for a conversation regardless of status.
pub async fn get_latest_run(db: &DbPool, conversation_id: &str) -> Option<Run> {
    let row = sqlx::query_as::<_, (
        String, String, String,
        Option<String>, Option<String>, Option<String>,
        i32, i32, i32,
        Option<String>,
        String, String, Option<String>,
    )>(
        "SELECT id, conversation_id, status,
                current_tool, tool_args, screenshot_path,
                tokens_sent, tokens_recv, tool_count,
                error_message,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%sZ'),
                DATE_FORMAT(completed_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM runs
         WHERE conversation_id = ?
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(conversation_id)
    .fetch_optional(db)
    .await
    .ok()?;

    row.map(|(id, conversation_id, status, current_tool, tool_args, screenshot_path,
              tokens_sent, tokens_recv, tool_count, error_message,
              created_at, updated_at, completed_at)| Run {
        id, conversation_id, status, current_tool, tool_args, screenshot_path,
        tokens_sent, tokens_recv, tool_count, error_message,
        created_at, updated_at, completed_at,
    })
}

// ── Run events ─────────────────────────────────────────────────

/// Insert a run event payload (JSON string) for replay.
pub async fn insert_run_event(
    db: &DbPool,
    run_id: &str,
    conversation_id: &str,
    event_type: &str,
    data_json: &str,
) {
    sqlx::query(
        "INSERT INTO run_events (run_id, conversation_id, event_type, data)
         VALUES (?, ?, ?, ?)",
    )
    .bind(run_id)
    .bind(conversation_id)
    .bind(event_type)
    .bind(data_json)
    .execute(db)
    .await
    .ok();
}

/// List run events for a run, oldest first.
pub async fn list_run_events(db: &DbPool, run_id: &str) -> Vec<RunEvent> {
    let rows = sqlx::query_as::<_, (i64, String, String, String, String, String)>(
        "SELECT id, run_id, conversation_id, event_type, data,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM run_events WHERE run_id = ? ORDER BY id ASC",
    )
    .bind(run_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    rows.into_iter()
        .map(|(id, run_id, conversation_id, event_type, data, created_at)| RunEvent {
            id,
            run_id,
            conversation_id,
            event_type,
            data,
            created_at,
        })
        .collect()
}

/// Update a run's status and optionally its current_tool and tool_args.
pub async fn update_run_status(
    db: &DbPool,
    run_id: &str,
    status: &str,
    current_tool: Option<&str>,
    tool_args: Option<&str>,
) {
    sqlx::query(
        "UPDATE runs SET status = ?, current_tool = ?, tool_args = ? WHERE id = ?",
    )
    .bind(status)
    .bind(current_tool)
    .bind(tool_args)
    .bind(run_id)
    .execute(db)
    .await
    .ok();

    tracing::debug!(run_id = %run_id, status = %status, "DB: updated run status");
}

/// Update the screenshot path for a run.
pub async fn update_run_screenshot(db: &DbPool, run_id: &str, screenshot_path: Option<&str>) {
    sqlx::query("UPDATE runs SET screenshot_path = ? WHERE id = ?")
        .bind(screenshot_path)
        .bind(run_id)
        .execute(db)
        .await
        .ok();

    tracing::debug!(run_id = %run_id, "DB: updated run screenshot");
}

/// Increment the tool_count for a run by 1.
pub async fn increment_run_tool_count(db: &DbPool, run_id: &str) {
    sqlx::query("UPDATE runs SET tool_count = tool_count + 1 WHERE id = ?")
        .bind(run_id)
        .execute(db)
        .await
        .ok();

    tracing::debug!(run_id = %run_id, "DB: incremented run tool count");
}

/// Update token counts for a run.
pub async fn update_run_tokens(db: &DbPool, run_id: &str, tokens_sent: i32, tokens_recv: i32) {
    sqlx::query("UPDATE runs SET tokens_sent = ?, tokens_recv = ? WHERE id = ?")
        .bind(tokens_sent)
        .bind(tokens_recv)
        .bind(run_id)
        .execute(db)
        .await
        .ok();

    tracing::debug!(
        run_id = %run_id,
        tokens_sent, tokens_recv,
        "DB: updated run tokens"
    );
}

/// Mark a run as completed or failed, setting completed_at and optionally an error message.
pub async fn complete_run(db: &DbPool, run_id: &str, status: &str, error_message: Option<&str>) {
    sqlx::query(
        "UPDATE runs SET status = ?, completed_at = NOW(), error_message = ? WHERE id = ?",
    )
    .bind(status)
    .bind(error_message)
    .bind(run_id)
    .execute(db)
    .await
    .ok();

    tracing::debug!(run_id = %run_id, status = %status, "DB: completed run");
}

// ── Conversion helpers: MessageRow <-> types::Message ───────────

use crate::types::{AssistantMsg, Message, SystemMsg, ToolCall, ToolMsg, TokenUsage, UserMsg};

pub fn message_to_row(conversation_id: &str, msg: &Message) -> MessageRow {
    match msg {
        Message::System(s) => MessageRow {
            id: 0,
            conversation_id: conversation_id.to_string(),
            role: "system".into(),
            content: Some(s.content.clone()),
            tool_calls: None,
            tool_call_id: None,
            usage: None,
            model: None,
            metadata: None,
            created_at: String::new(),
        },
        Message::User(u) => MessageRow {
            id: 0,
            conversation_id: conversation_id.to_string(),
            role: "user".into(),
            content: Some(u.content.clone()),
            tool_calls: None,
            tool_call_id: None,
            usage: None,
            model: None,
            metadata: None,
            created_at: String::new(),
        },
        Message::Assistant(a) => {
            let tc = if a.tool_calls.is_empty() {
                None
            } else {
                serde_json::to_string(&a.tool_calls).ok()
            };
            let usage = serde_json::to_string(&a.usage).ok();
            MessageRow {
                id: 0,
                conversation_id: conversation_id.to_string(),
                role: "assistant".into(),
                content: a.content.clone(),
                tool_calls: tc,
                tool_call_id: None,
                usage,
                model: Some(a.model.clone()),
                metadata: None,
                created_at: String::new(),
            }
        }
        Message::Tool(t) => MessageRow {
            id: 0,
            conversation_id: conversation_id.to_string(),
            role: "tool".into(),
            content: Some(t.content.clone()),
            tool_calls: None,
            tool_call_id: Some(t.tool_call_id.clone()),
            usage: None,
            model: None,
            metadata: None,
            created_at: String::new(),
        },
    }
}

/// Create a message row for a tool result with execution metadata.
pub fn tool_result_to_row(
    conversation_id: &str,
    tool_call_id: &str,
    tool_name: &str,
    content: &str,
    duration_ms: u128,
    is_error: bool,
    args_summary: &str,
) -> MessageRow {
    let metadata = serde_json::json!({
        "name": tool_name,
        "duration_ms": duration_ms,
        "is_error": is_error,
        "args_summary": args_summary,
    });
    MessageRow {
        id: 0,
        conversation_id: conversation_id.to_string(),
        role: "tool".into(),
        content: Some(content.to_string()),
        tool_calls: None,
        tool_call_id: Some(tool_call_id.to_string()),
        usage: None,
        model: None,
        metadata: Some(serde_json::to_string(&metadata).unwrap_or_default()),
        created_at: String::new(),
    }
}

pub fn row_to_message(row: &MessageRow) -> Option<Message> {
    match row.role.as_str() {
        "system" => Some(Message::System(SystemMsg {
            content: row.content.clone().unwrap_or_default(),
        })),
        "user" => Some(Message::User(UserMsg {
            content: row.content.clone().unwrap_or_default(),
        })),
        "assistant" => {
            let tool_calls: Vec<ToolCall> = row
                .tool_calls
                .as_ref()
                .and_then(|tc| serde_json::from_str(tc).ok())
                .unwrap_or_default();
            let usage: TokenUsage = row
                .usage
                .as_ref()
                .and_then(|u| serde_json::from_str(u).ok())
                .unwrap_or_default();
            Some(Message::Assistant(AssistantMsg {
                content: row.content.clone(),
                tool_calls,
                usage,
                model: row.model.clone().unwrap_or_default(),
            }))
        }
        "tool" => Some(Message::Tool(ToolMsg {
            tool_call_id: row.tool_call_id.clone().unwrap_or_default(),
            content: row.content.clone().unwrap_or_default(),
        })),
        _ => None,
    }
}

/// Reconstruct Vec<Message> from database rows for a conversation.
pub async fn load_messages(db: &DbPool, conversation_id: &str) -> Vec<Message> {
    get_messages(db, conversation_id)
        .await
        .iter()
        .filter_map(row_to_message)
        .collect()
}

// ── File CRUD ─────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRow {
    pub id: String,
    pub conversation_id: String,
    pub filename: String,
    pub path: String,
    pub file_type: String,
    pub size_bytes: i64,
    pub created_at: String,
}

/// Classify a file by its extension.
pub fn classify_file_type(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "py" | "rs" | "ts" | "tsx" | "js" | "jsx" | "go" | "java" | "rb" | "c" | "cpp"
        | "h" | "cs" | "swift" | "kt" | "sh" | "bash" | "zsh" | "sql" | "toml" | "yaml"
        | "yml" | "json" | "xml" | "html" | "css" | "scss" => "code",
        "md" | "txt" | "rst" | "adoc" | "org" => "document",
        "csv" | "tsv" | "parquet" | "arrow" | "ndjson" => "data",
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "bmp" | "ico" => "image",
        _ => "other",
    }
}

/// Insert a file record. Returns the file row.
pub async fn insert_file(
    db: &DbPool,
    conversation_id: &str,
    filename: &str,
    path: &str,
    size_bytes: i64,
) -> FileRow {
    let id = uuid::Uuid::new_v4().to_string();
    let file_type = classify_file_type(path);

    sqlx::query(
        "INSERT INTO files (id, conversation_id, filename, path, file_type, size_bytes)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(conversation_id)
    .bind(filename)
    .bind(path)
    .bind(file_type)
    .bind(size_bytes)
    .execute(db)
    .await
    .expect("Failed to insert file");

    tracing::debug!(
        file_id = %id,
        conv_id = %conversation_id,
        filename = %filename,
        file_type = %file_type,
        "DB: inserted file"
    );

    FileRow {
        id,
        conversation_id: conversation_id.to_string(),
        filename: filename.to_string(),
        path: path.to_string(),
        file_type: file_type.to_string(),
        size_bytes,
        created_at: String::new(),
    }
}

/// List files for a conversation.
pub async fn get_files(db: &DbPool, conversation_id: &str) -> Vec<FileRow> {
    let rows = sqlx::query_as::<_, (String, String, String, String, String, i64, String)>(
        "SELECT id, conversation_id, filename, path, file_type, size_bytes,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM files WHERE conversation_id = ? ORDER BY created_at DESC",
    )
    .bind(conversation_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    rows.into_iter()
        .map(|(id, conversation_id, filename, path, file_type, size_bytes, created_at)| FileRow {
            id, conversation_id, filename, path, file_type, size_bytes, created_at,
        })
        .collect()
}

/// List all files across conversations (paginated).
pub async fn list_all_files(db: &DbPool, limit: u32, offset: u32) -> Vec<FileRow> {
    let rows = sqlx::query_as::<_, (String, String, String, String, String, i64, String)>(
        "SELECT id, conversation_id, filename, path, file_type, size_bytes,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ')
         FROM files ORDER BY created_at DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    rows.into_iter()
        .map(|(id, conversation_id, filename, path, file_type, size_bytes, created_at)| FileRow {
            id, conversation_id, filename, path, file_type, size_bytes, created_at,
        })
        .collect()
}

/// Get file count for a conversation.
pub async fn get_file_count(db: &DbPool, conversation_id: &str) -> i64 {
    sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM files WHERE conversation_id = ?",
    )
    .bind(conversation_id)
    .fetch_one(db)
    .await
    .map(|(count,)| count)
    .unwrap_or(0)
}

/// Mask password in MySQL URL for logging.
fn mask_password(url: &str) -> String {
    if let Some(at_pos) = url.find('@') {
        if let Some(colon_pos) = url[..at_pos].rfind(':') {
            let prefix = &url[..colon_pos + 1];
            let suffix = &url[at_pos..];
            return format!("{prefix}***{suffix}");
        }
    }
    url.to_string()
}
