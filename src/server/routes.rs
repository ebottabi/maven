use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Json,
    },
};
use futures::StreamExt;
use serde::Deserialize;
use std::convert::Infallible;

use super::db;
use super::queue::Task;
use super::sse::SsePayload;
use super::AppState;

// ── Query params ────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ListParams {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct SendMessage {
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct ToolResponse {
    pub confirm_id: String,
    pub response: String,
}

// ── Conversation endpoints ──────────────────────────────────────

pub async fn list_conversations(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> Json<Vec<db::Conversation>> {
    let limit = params.limit.unwrap_or(50);
    let offset = params.offset.unwrap_or(0);
    let convs = db::list_conversations(&state.db, limit, offset).await;
    tracing::debug!(count = convs.len(), limit, offset, "Listed conversations");
    Json(convs)
}

pub async fn create_conversation(
    State(state): State<AppState>,
    Json(body): Json<db::CreateConversation>,
) -> (StatusCode, Json<db::Conversation>) {
    let model = body
        .model
        .unwrap_or_else(|| state.config.default_model.clone());
    let conv = db::create_conversation(&state.db, &model).await;
    tracing::info!(conv_id = %conv.id, model = %model, "Created conversation");
    (StatusCode::CREATED, Json(conv))
}

pub async fn get_conversation(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match db::get_conversation(&state.db, &id).await {
        Some(conv) => {
            let messages = db::get_messages(&state.db, &id).await;
            tracing::debug!(
                conv_id = %id,
                title = %conv.title,
                message_count = messages.len(),
                "Fetched conversation"
            );
            let response = serde_json::json!({
                "conversation": conv,
                "messages": messages,
            });
            (StatusCode::OK, Json(response)).into_response()
        }
        None => {
            tracing::warn!(conv_id = %id, "Conversation not found");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

pub async fn delete_conversation(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> StatusCode {
    if db::delete_conversation(&state.db, &id).await {
        tracing::info!(conv_id = %id, "Deleted conversation");
        StatusCode::NO_CONTENT
    } else {
        tracing::warn!(conv_id = %id, "Delete failed — conversation not found");
        StatusCode::NOT_FOUND
    }
}

// ── Message submission (enqueue to Redis) ───────────────────────

pub async fn send_message(
    State(state): State<AppState>,
    Path(conv_id): Path<String>,
    Json(body): Json<SendMessage>,
) -> impl IntoResponse {
    // Verify conversation exists
    if db::get_conversation(&state.db, &conv_id).await.is_none() {
        tracing::warn!(conv_id = %conv_id, "Send message — conversation not found");
        return (StatusCode::NOT_FOUND, "Conversation not found").into_response();
    }

    let content = body.content.trim().to_string();
    if content.is_empty() {
        tracing::warn!(conv_id = %conv_id, "Send message — empty content");
        return (StatusCode::BAD_REQUEST, "Empty message").into_response();
    }

    tracing::info!(
        conv_id = %conv_id,
        content_len = content.len(),
        preview = %if content.len() > 80 { format!("{}...", &content[..77]) } else { content.clone() },
        "Received user message"
    );

    // Persist user message
    let user_row = db::MessageRow {
        id: 0,
        conversation_id: conv_id.clone(),
        role: "user".into(),
        content: Some(content.clone()),
        tool_calls: None,
        tool_call_id: None,
        usage: None,
        model: None,
        metadata: None,
        created_at: String::new(),
    };
    db::insert_message(&state.db, &user_row).await;
    db::touch_conversation(&state.db, &conv_id).await;
    tracing::debug!(conv_id = %conv_id, "Persisted user message to DB");

    // Auto-title: use first message as title (truncated)
    let msgs = db::get_messages(&state.db, &conv_id).await;
    let user_msg_count = msgs.iter().filter(|m| m.role == "user").count();
    if user_msg_count == 1 {
        let title = if content.len() > 80 {
            format!("{}...", &content[..77])
        } else {
            content.clone()
        };
        db::update_conversation_title(&state.db, &conv_id, &title).await;
        tracing::debug!(conv_id = %conv_id, title = %title, "Auto-titled conversation");
    }

    // Create a run in the DB to track execution state
    let run = super::db::create_run(&state.db, &conv_id).await;
    tracing::info!(conv_id = %conv_id, run_id = %run.id, "Created run");

    // Enqueue task to Redis — a worker will pick it up
    let task = Task {
        task_id: uuid::Uuid::new_v4().to_string(),
        conversation_id: conv_id.clone(),
        run_id: run.id.clone(),
        content: content.clone(),
        model: state.config.default_model.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };

    match state.queue.enqueue(&task).await {
        Ok(()) => {
            tracing::info!(
                conv_id = %conv_id,
                task_id = %task.task_id,
                run_id = %run.id,
                "Task enqueued"
            );
            (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({ "run_id": run.id, "status": "queued" })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(conv_id = %conv_id, error = %e, "Failed to enqueue task");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                format!("Queue unavailable: {e}"),
            )
                .into_response()
        }
    }
}

// ── SSE streaming (subscribe to Redis pub/sub) ──────────────────

#[derive(Debug, Deserialize)]
pub struct StreamParams {
    /// If true, poll up to 10s waiting for events to start arriving.
    pub wait: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct RunEventsParams {
    pub run_id: Option<String>,
    pub active: Option<bool>,
}

/// GET /conversations/:id/stream
///
/// Subscribes to the Redis event channel for this conversation and relays
/// events to the client as SSE. Works regardless of which worker is running
/// the agent — all workers publish to the same Redis channel.
pub async fn stream_conversation(
    State(state): State<AppState>,
    Path(conv_id): Path<String>,
    Query(params): Query<StreamParams>,
) -> impl IntoResponse {
    let should_wait = params.wait.unwrap_or(false);

    // Subscribe to Redis pub/sub for this conversation's events
    let pubsub = match state.queue.subscribe_events(&conv_id).await {
        Ok(ps) => ps,
        Err(e) => {
            tracing::error!(conv_id = %conv_id, error = %e, "Failed to subscribe to events");
            let err_msg = format!("{{\"event\":\"error\",\"data\":{{\"message\":\"Queue unavailable: {e}\"}}}}");
            let stream = futures::stream::once(async move {
                Ok::<_, Infallible>(
                    Event::default()
                        .event("error")
                        .data(err_msg),
                )
            });
            return Sse::new(stream).keep_alive(KeepAlive::default()).into_response();
        }
    };

    tracing::info!(conv_id = %conv_id, waited = should_wait, "SSE client connected via Redis pub/sub");

    // Bridge Redis pub/sub → mpsc channel → SSE stream.
    // The mpsc bridge lets us own the stream independently of the pubsub lifetime.
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<SsePayload>();

    // Check if there's a running task for this conversation.
    // If not and wait=true, wait a bit for it to start.
    let queue = state.queue.clone();
    let wait_conv_id = conv_id.clone();

    tokio::spawn(async move {
        // If wait=true, give the worker up to 10s to start processing
        if should_wait {
            let mut attempts = 0;
            loop {
                match queue.is_running(&wait_conv_id).await {
                    Ok(true) => break,
                    Ok(false) if attempts < 100 => {
                        attempts += 1;
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    }
                    _ => break,
                }
            }
        }

        // Forward Redis messages to the mpsc channel
        let mut msg_stream = pubsub.into_on_message();
        let mut event_count: u64 = 0;
        while let Some(msg) = msg_stream.next().await {
            let payload_str: String = match msg.get_payload() {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(error = %e, "SSE bridge: failed to read Redis payload");
                    continue;
                }
            };
            let payload: SsePayload = match serde_json::from_str(&payload_str) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(error = %e, raw_len = payload_str.len(), "SSE bridge: failed to deserialize payload");
                    continue;
                }
            };

            event_count += 1;
            let is_done = matches!(payload, SsePayload::Done);
            tracing::debug!(event_count, is_done, raw_len = payload_str.len(), "SSE bridge: received Redis event");
            if tx.send(payload).is_err() {
                tracing::warn!(event_count, "SSE bridge: mpsc send failed (client disconnected)");
                break;
            }
            if is_done {
                tracing::debug!(event_count, "SSE bridge: done, closing");
                break;
            }
        }
        tracing::debug!(total_events = event_count, "SSE bridge: loop ended");
    });

    // Convert mpsc receiver → SSE event stream
    let stream = tokio_stream::wrappers::UnboundedReceiverStream::new(rx).map(move |payload| {
        let data = serde_json::to_string(&payload).unwrap_or_default();
        let event_name = match &payload {
            SsePayload::StreamStart => "stream_start",
            SsePayload::TextDelta { .. } => "text_delta",
            SsePayload::StreamEnd { .. } => "stream_end",
            SsePayload::ToolStart { .. } => "tool_start",
            SsePayload::ToolResult { .. } => "tool_result",
            SsePayload::ToolBlocked { .. } => "tool_blocked",
            SsePayload::BashConfirm { .. } => "bash_confirm",
            SsePayload::AskUser { .. } => "ask_user",
            SsePayload::Checkpoint { .. } => "checkpoint",
            SsePayload::SubAgentStart { .. } => "sub_agent_start",
            SsePayload::SubAgentUpdate { .. } => "sub_agent_update",
            SsePayload::SubAgentDone => "sub_agent_done",
            SsePayload::ThinkingDelta { .. } => "thinking_delta",
            SsePayload::ThinkingEnd { .. } => "thinking_end",
            SsePayload::Thought { .. } => "thought",
            SsePayload::Reflect { .. } => "reflect",
            SsePayload::PlanStart { .. } => "plan_start",
            SsePayload::PlanStepUpdate { .. } => "plan_step_update",
            SsePayload::PlanComplete => "plan_complete",
            SsePayload::Artifact { .. } => "artifact",
            SsePayload::BrowserScreenshot { .. } => "browser_screenshot",
            SsePayload::BrowserHandoff { .. } => "browser_handoff",
            SsePayload::SandboxOutput { .. } => "sandbox_output",
            SsePayload::TurnSummary { .. } => "turn_summary",
            SsePayload::BanditAction { .. } => "bandit_action",
            SsePayload::ContextUpdate { .. } => "context_update",
            SsePayload::Error { .. } => "error",
            SsePayload::Info { .. } => "info",
            SsePayload::Done => "done",
        };
        tracing::debug!(event = event_name, data_len = data.len(), "SSE: relaying event to client");
        Ok::<_, Infallible>(Event::default().event(event_name).data(data))
    });

    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

// ── Tool response (publish to Redis) ────────────────────────────

/// POST /conversations/:id/tool-response
///
/// Publishes the user's response to the Redis channel that the worker's
/// forwarder is blocking on (BLPOP).
pub async fn tool_response(
    State(state): State<AppState>,
    Path(conv_id): Path<String>,
    Json(body): Json<ToolResponse>,
) -> impl IntoResponse {
    tracing::info!(
        conv_id = %conv_id,
        confirm_id = %body.confirm_id,
        response = %body.response,
        "Received tool response"
    );

    match state
        .queue
        .send_response(&conv_id, &body.confirm_id, &body.response)
        .await
    {
        Ok(()) => {
            tracing::info!(
                conv_id = %conv_id,
                confirm_id = %body.confirm_id,
                "Response published to Redis"
            );
            StatusCode::OK
        }
        Err(e) => {
            tracing::error!(
                conv_id = %conv_id,
                confirm_id = %body.confirm_id,
                error = %e,
                "Failed to publish response"
            );
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

// ── Models endpoint ─────────────────────────────────────────────

pub async fn get_models(State(state): State<AppState>) -> Json<serde_json::Value> {
    let provider = match state.config.llm_provider {
        crate::config::LlmProvider::OpenRouter => "openrouter",
        crate::config::LlmProvider::Cerebras => "cerebras",
    };
    tracing::debug!(
        provider,
        model = %state.config.default_model,
        utility = %state.config.utility_model,
        "Models requested"
    );
    Json(serde_json::json!({
        "provider": provider,
        "default_model": state.config.default_model,
        "utility_model": state.config.utility_model,
    }))
}

// ── Run state ───────────────────────────────────────────────────

/// GET /conversations/:id/run — get the latest run state for a conversation.
/// Returns the most recent run (active or completed) so the frontend can
/// restore execution state after a page refresh.
pub async fn get_run(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match super::db::get_latest_run(&state.db, &id).await {
        Some(run) => Json(serde_json::json!(run)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// GET /conversations/:id/run-events
/// Returns stored SSE events for replay (active run by default).
pub async fn list_run_events(
    State(state): State<AppState>,
    Path(conv_id): Path<String>,
    Query(params): Query<RunEventsParams>,
) -> impl IntoResponse {
    let run_id = if let Some(id) = params.run_id {
        Some(id)
    } else if params.active.unwrap_or(true) {
        db::get_active_run(&state.db, &conv_id)
            .await
            .map(|r| r.id)
    } else {
        db::get_latest_run(&state.db, &conv_id)
            .await
            .map(|r| r.id)
    };

    let Some(run_id) = run_id else {
        return (StatusCode::OK, Json(serde_json::json!([]))).into_response();
    };

    let events = db::list_run_events(&state.db, &run_id).await;
    let payloads: Vec<serde_json::Value> = events
        .into_iter()
        .filter_map(|e| serde_json::from_str::<serde_json::Value>(&e.data).ok())
        .collect();

    (StatusCode::OK, Json(payloads)).into_response()
}

// ── Memory endpoints ───────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CreateFact {
    pub content: String,
    pub scope: Option<String>,
    pub category: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateFact {
    pub content: String,
}

/// GET /memory — list stored facts (paginated).
pub async fn list_memory(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> impl IntoResponse {
    let limit = params.limit.unwrap_or(50) as usize;
    let offset = params.offset.unwrap_or(0) as usize;

    let guard = state.memory_db.lock().unwrap();
    let conn = match guard.as_ref() {
        Some(c) => c,
        None => return (StatusCode::SERVICE_UNAVAILABLE, "Memory not available").into_response(),
    };

    let results = crate::memory::search(conn, "", None, limit + offset);
    // If empty search returns nothing, fall back to listing all facts
    let facts: Vec<crate::memory::Fact> = if results.is_empty() {
        list_all_facts(conn, limit, offset)
    } else {
        results.into_iter().skip(offset).take(limit).map(|r| r.fact).collect()
    };

    Json(facts).into_response()
}

/// List all facts directly (no search query).
fn list_all_facts(conn: &rusqlite::Connection, limit: usize, offset: usize) -> Vec<crate::memory::Fact> {
    let sql = "SELECT id, content, category, confidence, source, access_count, created_at
               FROM facts ORDER BY created_at DESC LIMIT ?1 OFFSET ?2";
    let mut stmt = match conn.prepare(sql) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    stmt.query_map(rusqlite::params![limit as i64, offset as i64], |row| {
        Ok(crate::memory::Fact {
            id: row.get(0)?,
            content: row.get(1)?,
            category: row.get(2)?,
            confidence: row.get(3)?,
            source: row.get(4)?,
            access_count: row.get(5)?,
            created_at: row.get(6)?,
        })
    })
    .map(|iter| iter.flatten().collect())
    .unwrap_or_default()
}

/// POST /memory — create a new fact.
pub async fn create_memory(
    State(state): State<AppState>,
    Json(body): Json<CreateFact>,
) -> impl IntoResponse {
    let guard = state.memory_db.lock().unwrap();
    let conn = match guard.as_ref() {
        Some(c) => c,
        None => return (StatusCode::SERVICE_UNAVAILABLE, "Memory not available").into_response(),
    };

    let category = body.category.as_deref().unwrap_or("general");
    let source = "user_stated";

    match crate::memory::store_fact(conn, &body.content, category, source) {
        Ok(msg) => {
            tracing::info!(message = %msg, "Created memory fact");
            (StatusCode::CREATED, Json(serde_json::json!({ "message": msg }))).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to create memory fact");
            (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed: {e}")).into_response()
        }
    }
}

/// PUT /memory/:id — update a fact's content.
pub async fn update_memory(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateFact>,
) -> impl IntoResponse {
    let guard = state.memory_db.lock().unwrap();
    let conn = match guard.as_ref() {
        Some(c) => c,
        None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };

    match conn.execute(
        "UPDATE facts SET content = ?1 WHERE id = ?2",
        rusqlite::params![body.content, id],
    ) {
        Ok(changed) if changed > 0 => {
            tracing::info!(id, "Updated memory fact");
            StatusCode::OK.into_response()
        }
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            tracing::error!(id, error = %e, "Failed to update memory fact");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// DELETE /memory/:id — delete a fact.
pub async fn delete_memory(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let guard = state.memory_db.lock().unwrap();
    let conn = match guard.as_ref() {
        Some(c) => c,
        None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };

    match conn.execute("DELETE FROM facts WHERE id = ?1", rusqlite::params![id]) {
        Ok(changed) if changed > 0 => {
            tracing::info!(id, "Deleted memory fact");
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            tracing::error!(id, error = %e, "Failed to delete memory fact");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ── File tracking ──────────────────────────────────────────────

/// GET /conversations/:id/files — list files for a conversation.
pub async fn list_conversation_files(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Json<Vec<db::FileRow>> {
    let files = db::get_files(&state.db, &id).await;
    tracing::debug!(conv_id = %id, count = files.len(), "Listed conversation files");
    Json(files)
}

/// GET /library — list all files across conversations (paginated).
pub async fn list_library(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> Json<Vec<db::FileRow>> {
    let limit = params.limit.unwrap_or(50);
    let offset = params.offset.unwrap_or(0);
    let files = db::list_all_files(&state.db, limit, offset).await;
    tracing::debug!(count = files.len(), limit, offset, "Listed library files");
    Json(files)
}

// ── File serving (screenshots, output files) ───────────────────

/// GET /files/*path — serve files from the runtime directory.
/// Only allows files under `output/` to prevent path traversal.
pub async fn serve_file(Path(file_path): Path<String>) -> impl IntoResponse {
    // Security: only allow files under output/
    let clean = std::path::Path::new(&file_path);
    if clean.is_absolute()
        || clean
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || !file_path.starts_with("output/")
    {
        tracing::warn!(path = %file_path, "File serve denied — outside output/");
        return StatusCode::FORBIDDEN.into_response();
    }

    let runtime_dir = crate::config::runtime_dir();
    let full_path = std::path::Path::new(&runtime_dir).join(clean);

    match tokio::fs::read(&full_path).await {
        Ok(bytes) => {
            let content_type = if file_path.ends_with(".png") {
                "image/png"
            } else if file_path.ends_with(".jpg") || file_path.ends_with(".jpeg") {
                "image/jpeg"
            } else if file_path.ends_with(".svg") {
                "image/svg+xml"
            } else if file_path.ends_with(".csv") {
                "text/csv"
            } else if file_path.ends_with(".json") {
                "application/json"
            } else {
                "application/octet-stream"
            };

            tracing::debug!(path = %full_path.display(), size = bytes.len(), "Serving file");
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, content_type)],
                bytes,
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!(path = %full_path.display(), error = %e, "File not found");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}
