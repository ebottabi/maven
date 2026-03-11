//! Background worker that consumes tasks from the Redis queue and runs agents.
//!
//! Each worker thread runs its own single-threaded tokio runtime (same pattern
//! as the previous direct-spawn approach). Multiple workers can run concurrently,
//! each processing a different conversation.
//!
//! Flow:
//! 1. BRPOP from `maven:tasks` queue
//! 2. Try to lock the conversation (`maven:lock:{conv_id}`)
//! 3. If locked by another worker → push to `maven:pending:{conv_id}`
//! 4. If acquired → run agent, publish events to `maven:events:{conv_id}`
//! 5. On completion → drain `maven:pending:{conv_id}` for follow-up tasks
//! 6. Release the lock

use super::db;
use super::queue::{Queue, Task};
use super::sse::SsePayload;
use crate::events::UiEvent;
use serde_json;
use std::sync::Arc;
use tokio::sync::mpsc;

use db::DbPool;

/// Metadata collected during tool execution for persisting with messages.
#[derive(Debug, Clone)]
struct ToolMeta {
    name: String,
    args_summary: String,
    duration_ms: u128,
    is_error: bool,
}

/// Start `concurrency` worker threads, each with its own tokio runtime.
pub fn start(
    db: DbPool,
    config: Arc<crate::config::Config>,
    system_prompt: Arc<String>,
    queue: Queue,
    concurrency: usize,
) {
    for i in 0..concurrency {
        let db = db.clone();
        let config = config.clone();
        let system_prompt = system_prompt.clone();
        let queue = queue.clone();

        std::thread::Builder::new()
            .name(format!("worker-{i}"))
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("worker runtime");
                rt.block_on(worker_loop(db, config, system_prompt, queue, i));
            })
            .expect("Failed to spawn worker thread");
    }

    tracing::info!(concurrency, "Workers started");
}

async fn worker_loop(
    db: DbPool,
    config: Arc<crate::config::Config>,
    system_prompt: Arc<String>,
    queue: Queue,
    worker_id: usize,
) {
    tracing::info!(worker_id, "Worker loop started");

    loop {
        // Block-wait for a task (5s timeout, then loop)
        let task = match queue.dequeue(5.0).await {
            Ok(Some(task)) => task,
            Ok(None) => continue,
            Err(e) => {
                tracing::error!(worker_id, error = %e, "Failed to dequeue task");
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                continue;
            }
        };

        let conv_id = task.conversation_id.clone();
        tracing::info!(
            worker_id,
            conv_id = %conv_id,
            task_id = %task.task_id,
            "Picked up task"
        );

        // Try to lock the conversation
        match queue.try_lock(&conv_id).await {
            Ok(true) => {
                // We have the lock — run the task
                run_task(&db, &config, &system_prompt, &queue, &task, worker_id).await;

                // Drain pending follow-up tasks for this conversation
                loop {
                    match queue.dequeue_pending(&conv_id).await {
                        Ok(Some(next)) => {
                            tracing::info!(
                                worker_id,
                                conv_id = %conv_id,
                                task_id = %next.task_id,
                                "Processing pending follow-up"
                            );
                            run_task(&db, &config, &system_prompt, &queue, &next, worker_id).await;
                        }
                        _ => break,
                    }
                }

                // Release the lock
                if let Err(e) = queue.unlock(&conv_id).await {
                    tracing::error!(
                        worker_id,
                        conv_id = %conv_id,
                        error = %e,
                        "Failed to unlock conversation"
                    );
                }
            }
            Ok(false) => {
                // Conversation is busy — queue as pending
                tracing::info!(
                    worker_id,
                    conv_id = %conv_id,
                    task_id = %task.task_id,
                    "Conversation busy, queuing as pending"
                );
                if let Err(e) = queue.enqueue_pending(&conv_id, &task).await {
                    tracing::error!(worker_id, error = %e, "Failed to enqueue pending task");
                }
            }
            Err(e) => {
                tracing::error!(worker_id, error = %e, "Failed to check conversation lock");
                // Re-enqueue the task so it's not lost
                let _ = queue.enqueue(&task).await;
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
}

async fn run_task(
    db: &DbPool,
    config: &Arc<crate::config::Config>,
    system_prompt: &Arc<String>,
    queue: &Queue,
    task: &Task,
    worker_id: usize,
) {
    let run_start = std::time::Instant::now();
    let conv_id = &task.conversation_id;

    tracing::info!(
        worker_id,
        conv_id = %conv_id,
        task_id = %task.task_id,
        "Agent run starting"
    );

    // Create UiEvent channel — agent writes here, forwarder publishes to Redis
    let (ui_tx, mut ui_rx) = mpsc::unbounded_channel::<UiEvent>();

    // Load conversation history
    let mut messages = vec![crate::types::Message::system(system_prompt)];
    let db_messages = db::load_messages(db, conv_id).await;
    let history_count = db_messages.len();
    for msg in db_messages {
        if !matches!(msg, crate::types::Message::System(_)) {
            messages.push(msg);
        }
    }

    tracing::info!(
        worker_id,
        conv_id = %conv_id,
        history_messages = history_count,
        total_messages = messages.len(),
        "Loaded conversation history"
    );

    let _ = ui_tx.send(UiEvent::Info(format!(
        "Loaded {} message(s) from history",
        history_count
    )));

    // Spawn forwarder thread — converts UiEvents to SsePayloads, publishes to Redis.
    // Runs on its own runtime so it's never blocked by the agent's work.
    let forward_queue = queue.clone();
    let forward_conv_id = conv_id.clone();
    let forward_db = db.clone();
    let forward_run_id = task.run_id.clone();

    // Shared storage for tool execution metadata (forwarder writes, main reads after).
    // Stored in order — matches the sequential order of tool result messages.
    let tool_meta_store = Arc::new(std::sync::Mutex::new(Vec::<ToolMeta>::new()));
    let fwd_tool_meta = tool_meta_store.clone();

    let forwarder = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("forwarder runtime");
        rt.block_on(forwarder_loop(
            &mut ui_rx,
            &forward_queue,
            &forward_conv_id,
            &forward_db,
            &forward_run_id,
            &fwd_tool_meta,
        ));
    });

    // Run the agent
    let result = crate::agent::run(config, &mut messages, &ui_tx, &task.content).await;

    // Persist new messages (enriching tool results with execution metadata)
    let tool_metas = tool_meta_store.lock().unwrap().clone();
    let db_msg_count = db::get_messages(db, conv_id).await.len();
    let new_start = 1 + db_msg_count;
    let new_msg_count = if messages.len() > new_start {
        let new_msgs = &messages[new_start..];
        let mut tool_meta_idx = 0usize;
        for msg in new_msgs {
            // For tool messages, enrich with execution metadata if available
            if let crate::types::Message::Tool(t) = msg {
                if tool_meta_idx < tool_metas.len() {
                    let meta = &tool_metas[tool_meta_idx];
                    tool_meta_idx += 1;
                    let row = db::tool_result_to_row(
                        conv_id,
                        &t.tool_call_id,
                        &meta.name,
                        &t.content,
                        meta.duration_ms,
                        meta.is_error,
                        &meta.args_summary,
                    );
                    db::insert_message(db, &row).await;
                    continue;
                }
            }
            let row = db::message_to_row(conv_id, msg);
            db::insert_message(db, &row).await;
        }
        new_msgs.len()
    } else {
        0
    };
    tracing::info!(
        worker_id,
        conv_id = %conv_id,
        new_messages = new_msg_count,
        tool_metas = tool_metas.len(),
        "Persisted agent messages to DB"
    );

    db::touch_conversation(db, conv_id).await;

    // Drop ui_tx so the forwarder's recv loop exits, then wait for it to
    // finish publishing all remaining agent events (TextDelta, StreamEnd, etc.)
    // BEFORE we publish Error/Done — otherwise they can race ahead and cause
    // the SSE client to close before it receives the actual content.
    drop(ui_tx);
    let _ = forwarder.join();

    // Update run status in DB and capture any error message (after forwarder completes
    // to avoid late UiEvents overwriting the final status).
    let error_message = match result {
        Ok(stats) => {
            let elapsed = run_start.elapsed();
            tracing::info!(
                worker_id,
                conv_id = %conv_id,
                tokens_sent = stats.tokens_sent,
                tokens_recv = stats.tokens_received,
                cost = %format!("${:.4}", stats.cost),
                total_elapsed_ms = elapsed.as_millis(),
                "Agent run completed"
            );
            let _ = db::complete_run(db, &task.run_id, "completed", None).await;
            None
        }
        Err(e) => {
            tracing::error!(
                worker_id,
                conv_id = %conv_id,
                error = %e,
                total_elapsed_ms = run_start.elapsed().as_millis(),
                "Agent run failed"
            );
            let msg = e.to_string();
            let _ = db::complete_run(db, &task.run_id, "failed", Some(&msg)).await;
            Some(msg)
        }
    };

    if let Some(msg) = error_message {
        let _ = queue.publish_event(conv_id, &SsePayload::Error { message: msg }).await;
    }
    let _ = queue.publish_event(conv_id, &SsePayload::Done).await;
}

/// Forwarder loop: reads UiEvents, publishes to Redis.
/// Handles interactive events by subscribing to Redis response channels.
/// Also tracks run state transitions in the database for each event.
/// Collects tool execution metadata into `tool_meta` keyed by tool_call_id
/// (best-effort: maps tool_start name/args to the next tool_result's call_id).
async fn forwarder_loop(
    ui_rx: &mut mpsc::UnboundedReceiver<UiEvent>,
    queue: &Queue,
    conv_id: &str,
    db: &DbPool,
    run_id: &str,
    tool_meta: &Arc<std::sync::Mutex<Vec<ToolMeta>>>,
) {
    let mut confirm_counter: u64 = 0;
    // Track pending tool start info to pair with the next tool_result
    let mut pending_tool_name: Option<String> = None;
    let mut pending_tool_args: Option<String> = None;

    while let Some(event) = ui_rx.recv().await {
        // ── Run state tracking ──────────────────────────────
        // Update the run's status in the DB based on the event type.
        // This runs before SSE publishing so the DB reflects the latest state
        // even if SSE delivery is delayed.
        match &event {
            UiEvent::StreamStart => {
                let _ = db::update_run_status(db, run_id, "thinking", None, None).await;
            }
            UiEvent::ToolStart { name, args_summary } => {
                let _ = db::update_run_status(
                    db, run_id, "tool_running", Some(name), Some(args_summary),
                ).await;
                let _ = db::increment_run_tool_count(db, run_id).await;
                pending_tool_name = Some(name.clone());
                pending_tool_args = Some(args_summary.clone());
            }
            UiEvent::ToolResult { name, output, is_error, duration_ms, .. } => {
                // Collect tool execution metadata for enriching persisted messages
                {
                    let args = pending_tool_args.take().unwrap_or_default();
                    let tool_name = pending_tool_name.take().unwrap_or_else(|| name.clone());
                    if let Ok(mut store) = tool_meta.lock() {
                        store.push(ToolMeta {
                            name: tool_name,
                            args_summary: args,
                            duration_ms: *duration_ms,
                            is_error: *is_error,
                        });
                    }
                }

                // Extract screenshot path from browser tool output (e.g. "Screenshot: /path/to/file")
                let screenshot = output.split('\n')
                    .find(|l| l.starts_with("Screenshot:"))
                    .and_then(|l| l.strip_prefix("Screenshot:"))
                    .map(|s| s.trim().to_string());
                if let Some(ref path) = screenshot {
                    let _ = db::update_run_screenshot(db, run_id, Some(path.as_str())).await;
                }

                // Track files created by write_file tool
                if name == "write_file" && !is_error {
                    if let Some(path) = extract_written_file_path(output) {
                        let filename = std::path::Path::new(&path)
                            .file_name()
                            .map(|f| f.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.clone());
                        let size = std::fs::metadata(&path)
                            .map(|m| m.len() as i64)
                            .unwrap_or(0);
                        db::insert_file(db, conv_id, &filename, &path, size).await;
                    }
                }
            }
            UiEvent::BashConfirm { .. }
            | UiEvent::AskUser { .. }
            | UiEvent::Checkpoint { .. }
            | UiEvent::BrowserHandoff { .. } => {
                let _ = db::update_run_status(db, run_id, "awaiting_user", None, None).await;
            }
            UiEvent::TurnSummary {
                tokens_sent,
                tokens_recv,
                ..
            } => {
                let _ = db::update_run_tokens(
                    db, run_id, *tokens_sent as i32, *tokens_recv as i32,
                ).await;
            }
            _ => {}
        }

        // ── Event dispatch ──────────────────────────────────
        // Interactive events consume the oneshot sender, so we handle
        // them directly and continue. Non-interactive events are
        // converted to SSE payloads and published to Redis.
        match event {
            // ── Interactive: Bash confirm ────────────────────────
            UiEvent::BashConfirm {
                command,
                response_tx,
            } => {
                confirm_counter += 1;
                let confirm_id = confirm_counter.to_string();

                tracing::info!(
                    conv_id = %conv_id,
                    confirm_id = %confirm_id,
                    command = %command,
                    "Bash confirm — waiting for client"
                );

                let payload = SsePayload::BashConfirm {
                    command,
                    confirm_id: confirm_id.clone(),
                };
                persist_run_event(db, run_id, conv_id, &payload).await;
                let _ = queue.publish_event(conv_id, &payload).await;

                match queue.await_response(conv_id, &confirm_id, 300.0).await {
                    Ok(Some(response)) => {
                        let approved =
                            response == "yes" || response == "y" || response == "true";
                        let _ = response_tx.send(approved);
                    }
                    _ => {
                        let _ = response_tx.send(false);
                    }
                }
            }

            // ── Interactive: Ask user ───────────────────────────
            UiEvent::AskUser {
                question,
                options,
                response_tx,
            } => {
                confirm_counter += 1;
                let confirm_id = confirm_counter.to_string();

                tracing::info!(
                    conv_id = %conv_id,
                    confirm_id = %confirm_id,
                    question = %question,
                    "Ask user — waiting for client"
                );

                let payload = SsePayload::AskUser {
                    question,
                    options,
                    confirm_id: confirm_id.clone(),
                };
                persist_run_event(db, run_id, conv_id, &payload).await;
                let _ = queue.publish_event(conv_id, &payload).await;

                match queue.await_response(conv_id, &confirm_id, 300.0).await {
                    Ok(Some(response)) => {
                        let _ = response_tx.send(response);
                    }
                    _ => {
                        let _ = response_tx.send("(no response)".to_string());
                    }
                }
            }

            // ── Interactive: Checkpoint ─────────────────────────
            UiEvent::Checkpoint {
                turns,
                summary,
                response_tx,
            } => {
                confirm_counter += 1;
                let confirm_id = confirm_counter.to_string();

                tracing::info!(
                    conv_id = %conv_id,
                    confirm_id = %confirm_id,
                    turns,
                    "Checkpoint — waiting for client"
                );

                let payload = SsePayload::Checkpoint {
                    turns,
                    summary,
                    confirm_id: confirm_id.clone(),
                };
                persist_run_event(db, run_id, conv_id, &payload).await;
                let _ = queue.publish_event(conv_id, &payload).await;

                match queue.await_response(conv_id, &confirm_id, 300.0).await {
                    Ok(Some(response)) => {
                        let cont = response != "stop" && response != "no";
                        let _ = response_tx.send(cont);
                    }
                    _ => {
                        let _ = response_tx.send(true);
                    }
                }
            }

            // ── Interactive: Browser handoff (login/CAPTCHA) ─────
            UiEvent::BrowserHandoff {
                screenshot_path,
                url,
                fields,
                response_tx,
            } => {
                confirm_counter += 1;
                let confirm_id = confirm_counter.to_string();

                tracing::info!(
                    conv_id = %conv_id,
                    confirm_id = %confirm_id,
                    url = %url,
                    "Browser handoff — waiting for client"
                );

                let payload = SsePayload::BrowserHandoff {
                    screenshot_path,
                    url,
                    fields,
                    confirm_id: confirm_id.clone(),
                };
                persist_run_event(db, run_id, conv_id, &payload).await;
                let _ = queue.publish_event(conv_id, &payload).await;

                match queue.await_response(conv_id, &confirm_id, 600.0).await {
                    Ok(Some(response)) => {
                        let _ = response_tx.send(response);
                    }
                    _ => {
                        let _ = response_tx.send("(no response)".to_string());
                    }
                }
            }

            // ── Non-interactive events — log + convert + publish ─
            other => {
                match &other {
                    UiEvent::StreamStart => {
                        tracing::info!(conv_id = %conv_id, "LLM stream started");
                    }
                    UiEvent::ToolStart { name, .. } => {
                        tracing::info!(conv_id = %conv_id, tool = %name, "Tool executing");
                    }
                    UiEvent::ToolResult {
                        name, is_error, duration_ms, ..
                    } => {
                        if *is_error {
                            tracing::warn!(conv_id = %conv_id, tool = %name, duration_ms, "Tool failed");
                        } else {
                            tracing::info!(conv_id = %conv_id, tool = %name, duration_ms, "Tool completed");
                        }
                    }
                    UiEvent::Error(msg) => {
                        tracing::error!(conv_id = %conv_id, error = %msg, "Agent error");
                    }
                    _ => {}
                }

                if let Some(payload) = super::sse::ui_event_to_sse(other, &mut confirm_counter) {
                    persist_run_event(db, run_id, conv_id, &payload).await;
                    let event_type = format!("{:?}", &payload).chars().take(60).collect::<String>();
                    match queue.publish_event(conv_id, &payload).await {
                        Ok(_) => tracing::debug!(conv_id = %conv_id, event = %event_type, "Forwarder: published event to Redis"),
                        Err(e) => tracing::error!(conv_id = %conv_id, event = %event_type, error = %e, "Forwarder: FAILED to publish event to Redis"),
                    }
                }
            }
        }
    }

    tracing::debug!(conv_id = %conv_id, "Forwarder finished");
}

/// Persist an SSE payload to the run_events table for replay.
async fn persist_run_event(db: &DbPool, run_id: &str, conv_id: &str, payload: &SsePayload) {
    if let Ok(value) = serde_json::to_value(payload) {
        let event_type = value
            .get("event")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let data_json = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string());
        db::insert_run_event(db, run_id, conv_id, event_type, &data_json).await;
    }
}

/// Extract the file path from write_file tool output.
/// Output format: "Written to /path/to/file"
fn extract_written_file_path(output: &str) -> Option<String> {
    // Primary pattern: "Written to /path/to/file"
    if let Some(rest) = output.strip_prefix("Written to ") {
        let path = rest.trim();
        if !path.is_empty() {
            return Some(path.to_string());
        }
    }
    // Fallback: "Wrote X bytes to /path/to/file"
    if let Some(idx) = output.find(" to ") {
        let path = output[idx + 4..].trim().trim_matches('"');
        if !path.is_empty() {
            return Some(path.to_string());
        }
    }
    None
}
