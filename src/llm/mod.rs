use crate::config::{Config, LlmProvider};
use crate::error::{AgentError, Result};
use crate::types::*;
use futures::StreamExt;
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};

/// Global cancellation flag — set by Ctrl+C handler, checked during streaming
pub static CANCELLED: AtomicBool = AtomicBool::new(false);

pub fn cancel() {
    CANCELLED.store(true, Ordering::Relaxed);
}

pub fn reset_cancel() {
    CANCELLED.store(false, Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn is_cancelled() -> bool {
    CANCELLED.load(Ordering::Relaxed)
}

/// Send messages to OpenRouter and stream the response.
/// Calls `on_text` for each text delta as it arrives.
/// Returns the complete assistant message with usage + cache stats.
/// Returns (AssistantMsg, truncated) where truncated is true if the response
/// was cut short by the max_tokens limit (finish_reason == "length").
pub async fn stream_chat(
    config: &Config,
    messages: &[Message],
    tools: &[ToolDef],
    on_text: &mut dyn FnMut(&str),
) -> Result<(AssistantMsg, bool)> {
    let msg_count = messages.len();
    let est_tokens = estimate_message_tokens(messages);
    let tool_count = tools.len();
    tracing::info!(
        model = %config.default_model,
        messages = msg_count,
        tools = tool_count,
        est_input_tokens = est_tokens,
        "LLM stream_chat: preparing request"
    );

    let payload = build_payload(config, messages, tools);
    let request_start = std::time::Instant::now();

    let client = reqwest::Client::new();
    let mut req = client
        .post(config.llm_api_url())
        .header("Authorization", format!("Bearer {}", config.llm_api_key()))
        .header("Content-Type", "application/json");

    if config.llm_provider == LlmProvider::OpenRouter {
        req = req
            .header("HTTP-Referer", "https://agentic.bitnob.com")
            .header("X-Title", "Agentic Runtime");
    }

    let response = req
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "LLM stream_chat: HTTP request failed");
            AgentError::Provider(format!("HTTP error: {e}"))
        })?;

    let http_ms = request_start.elapsed().as_millis();

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        tracing::error!(status = %status, body_len = body.len(), http_ms, "LLM stream_chat: provider error");
        let provider_name = match config.llm_provider {
            LlmProvider::OpenRouter => "OpenRouter",
            LlmProvider::Cerebras => "Cerebras",
        };
        return Err(AgentError::Provider(format!("{provider_name} {status}: {body}")));
    }

    tracing::debug!(http_ms, "LLM stream_chat: HTTP connection established, streaming");

    let mut stream = response.bytes_stream();
    let mut builder = ResponseBuilder::default();
    let mut buffer = String::new();
    let mut chunk_count: u64 = 0;
    let mut first_token = true;
    let stream_start = std::time::Instant::now();

    while let Some(chunk) = stream.next().await {
        if CANCELLED.load(Ordering::Relaxed) {
            tracing::warn!(chunks = chunk_count, "LLM stream_chat: cancelled by user");
            return Err(AgentError::Cancelled);
        }

        let bytes = chunk.map_err(|e| {
            tracing::error!(error = %e, chunks = chunk_count, "LLM stream_chat: chunk read error");
            AgentError::Provider(format!("Stream error: {e}"))
        })?;
        chunk_count += 1;
        buffer.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim().to_string();
            buffer = buffer[pos + 1..].to_string();

            if line.is_empty() || line.starts_with(':') {
                continue;
            }

            if let Some(data) = line.strip_prefix("data: ") {
                if data.trim() == "[DONE]" {
                    let (response, truncated) = builder.build(&config.default_model);
                    let stream_ms = stream_start.elapsed().as_millis();
                    tracing::info!(
                        chunks = chunk_count,
                        stream_ms,
                        finish_reason = response.usage.total_tokens.to_string(),
                        prompt_tokens = response.usage.prompt_tokens,
                        completion_tokens = response.usage.completion_tokens,
                        cache_read = response.usage.cache_read_tokens,
                        cache_write = response.usage.cache_write_tokens,
                        tool_calls = response.tool_calls.len(),
                        truncated,
                        "LLM stream_chat: stream complete"
                    );
                    return Ok((response, truncated));
                }
                let had_tools_before = builder.tool_calls.len();
                builder.process_chunk(data, &mut |text| {
                    if first_token {
                        let ttft = stream_start.elapsed().as_millis();
                        tracing::info!(ttft_ms = ttft, "LLM stream_chat: first token");
                        first_token = false;
                    }
                    on_text(text);
                })?;
                if builder.tool_calls.len() > had_tools_before {
                    let tc = &builder.tool_calls[builder.tool_calls.len() - 1];
                    tracing::debug!(
                        index = builder.tool_calls.len() - 1,
                        name = %tc.name,
                        "LLM stream_chat: new tool call detected"
                    );
                }
            }
        }
    }

    let (response, truncated) = builder.build(&config.default_model);
    let stream_ms = stream_start.elapsed().as_millis();
    tracing::info!(
        chunks = chunk_count,
        stream_ms,
        prompt_tokens = response.usage.prompt_tokens,
        completion_tokens = response.usage.completion_tokens,
        tool_calls = response.tool_calls.len(),
        truncated,
        "LLM stream_chat: stream ended (no [DONE])"
    );
    Ok((response, truncated))
}

// === Payload construction ===

/// Rough token estimate: ~4 chars per token for English text.
/// Conservative to avoid hitting context limits.
fn estimate_tokens(text: &str) -> u64 {
    (text.len() as u64) / 3
}

/// Estimate total tokens for a message array
fn estimate_message_tokens(messages: &[Message]) -> u64 {
    let mut total: u64 = 0;
    for m in messages {
        total += match m {
            Message::System(s) => estimate_tokens(&s.content),
            Message::User(u) => estimate_tokens(&u.content),
            Message::Assistant(a) => {
                let text_tokens = a.content.as_deref().map(estimate_tokens).unwrap_or(0);
                let tool_tokens: u64 = a.tool_calls.iter()
                    .map(|tc| estimate_tokens(&tc.arguments) + estimate_tokens(&tc.name) + 20)
                    .sum();
                text_tokens + tool_tokens
            }
            Message::Tool(t) => estimate_tokens(&t.content) + 10,
        };
        total += 4; // message overhead (role, separators)
    }
    total
}

/// Estimate tokens for tool definitions
fn estimate_tool_def_tokens(tools: &[ToolDef]) -> u64 {
    tools.iter().map(|t| {
        estimate_tokens(&t.name) + estimate_tokens(&t.description) + estimate_tokens(&t.parameters.to_string()) + 10
    }).sum()
}

/// Truncate tool result content to stay within budget
fn truncate_tool_content(content: &str, max_chars: usize) -> String {
    if content.len() <= max_chars {
        return content.to_string();
    }
    let mut end = max_chars;
    while end > 0 && !content.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...\n(truncated from {} chars)", &content[..end], content.len())
}

/// Prepare messages for the LLM call.
///
/// The system prompt and the last user message are NEVER trimmed or dropped.
/// Only oversized tool results (>4000 chars) are truncated, and only older
/// middle conversation turns are dropped when necessary to fit the context window.
fn trim_to_context_limit(messages: &[Message], tools: &[ToolDef], max_context: u64, max_output: u64) -> Vec<Message> {
    let tool_overhead = estimate_tool_def_tokens(tools);
    let budget = max_context.saturating_sub(max_output).saturating_sub(tool_overhead).saturating_sub(500);
    let before_count = messages.len();
    let before_tokens = estimate_message_tokens(messages);

    tracing::debug!(
        messages = before_count,
        est_tokens = before_tokens,
        tool_overhead,
        budget,
        max_context,
        max_output,
        "LLM context: trimming check"
    );

    // Only truncate oversized tool results (>4000 chars → 2000 chars).
    // System prompt and user messages are never touched.
    let mut truncated_count = 0u32;
    let mut trimmed: Vec<Message> = messages.iter().map(|m| {
        match m {
            Message::Tool(t) if t.content.len() > 4000 => {
                truncated_count += 1;
                Message::Tool(ToolMsg {
                    tool_call_id: t.tool_call_id.clone(),
                    content: truncate_tool_content(&t.content, 2000),
                })
            }
            _ => m.clone(),
        }
    }).collect();

    if truncated_count > 0 {
        tracing::debug!(truncated_tool_results = truncated_count, "LLM context: truncated large tool results");
    }

    // Check if everything fits — if so, return as-is
    let after_tokens = estimate_message_tokens(&trimmed);
    if after_tokens + tool_overhead + max_output <= max_context {
        tracing::debug!(est_tokens = after_tokens, "LLM context: fits within window");
        return trimmed;
    }

    // Only drop older MIDDLE conversation turns. Always keep:
    //   - trimmed[0]   = system prompt (sacred, never dropped)
    //   - trimmed[last] = last user message (sacred, never dropped)
    if trimmed.len() <= 2 {
        // Only system + user (or less) — nothing to drop, send as-is
        tracing::info!(
            est_tokens = after_tokens,
            budget,
            "LLM context: exceeds budget but nothing to drop (system + user only)"
        );
        return trimmed;
    }

    let system_msg = trimmed[0].clone();
    let last_msg = trimmed[trimmed.len() - 1].clone();
    let system_tokens = estimate_message_tokens(&[system_msg.clone()]);
    let last_tokens = estimate_message_tokens(&[last_msg.clone()]);
    let reserved = system_tokens + last_tokens;

    // Walk backwards from second-to-last, keeping messages that fit
    let middle = &trimmed[1..trimmed.len() - 1];
    let mut kept_middle: Vec<Message> = Vec::new();
    let mut kept_tokens = reserved;

    for msg in middle.iter().rev() {
        let msg_tokens = estimate_message_tokens(&[msg.clone()]);
        if kept_tokens + msg_tokens <= budget {
            kept_middle.push(msg.clone());
            kept_tokens += msg_tokens;
        }
    }
    kept_middle.reverse(); // restore chronological order

    let dropped = middle.len() - kept_middle.len();
    if dropped > 0 {
        tracing::info!(
            before_messages = before_count,
            after_messages = 2 + kept_middle.len(),
            dropped_messages = dropped,
            before_tokens,
            after_tokens = kept_tokens,
            "LLM context: dropped older middle messages to fit window"
        );
    }

    let mut result = vec![system_msg];
    if dropped > 0 {
        result.push(Message::user(
            "[Earlier conversation messages were removed to fit context window. Continue from what's visible below.]"
        ));
    }
    result.extend(kept_middle);
    result.push(last_msg);
    result
}

/// Core tools to keep when pruning for small context windows, ordered by priority.
const CORE_TOOL_NAMES: &[&str] = &[
    "think", "ask_user", "bash", "read_file", "write_file", "code_edit",
    "grep_search", "glob_search", "web_search", "web_fetch", "spawn_agent",
    "reflect", "load_skill", "list_files", "http_request", "git",
];

/// Prune tools to fit within a token budget. Keeps core tools first, then fills
/// remaining budget with other tools in definition order.
fn prune_tools(tools: &[ToolDef], max_tool_tokens: u64) -> Vec<ToolDef> {
    if estimate_tool_def_tokens(tools) <= max_tool_tokens {
        return tools.to_vec();
    }

    // Partition into core (priority-ordered) and extras
    let mut core: Vec<&ToolDef> = Vec::new();
    for &name in CORE_TOOL_NAMES {
        if let Some(t) = tools.iter().find(|t| t.name == name) {
            core.push(t);
        }
    }
    let extras: Vec<&ToolDef> = tools.iter()
        .filter(|t| !CORE_TOOL_NAMES.contains(&t.name.as_str()))
        .collect();

    let mut result: Vec<ToolDef> = Vec::new();
    let mut used: u64 = 0;

    // Add core tools first
    for t in &core {
        let cost = estimate_tool_def_tokens(std::slice::from_ref(t));
        if used + cost <= max_tool_tokens {
            result.push((*t).clone());
            used += cost;
        }
    }

    // Fill remaining budget with extras
    for t in &extras {
        let cost = estimate_tool_def_tokens(std::slice::from_ref(t));
        if used + cost <= max_tool_tokens {
            result.push((*t).clone());
            used += cost;
        }
    }

    tracing::info!(
        original = tools.len(),
        pruned = result.len(),
        tool_tokens = used,
        max_tool_tokens,
        "LLM context: pruned tools to fit context window"
    );
    result
}

fn build_payload(config: &Config, messages: &[Message], tools: &[ToolDef]) -> serde_json::Value {
    let max_context: u64 = config.context_window;

    // For small context windows, prune tools so they don't consume the entire budget.
    // Reserve at least 40% of (context - output) for system prompt + messages.
    let available_for_tools = max_context
        .saturating_sub(config.max_tokens)
        .saturating_sub(500);
    let max_tool_tokens = (available_for_tools as f64 * 0.6) as u64;
    let tools = prune_tools(tools, max_tool_tokens);

    let messages = trim_to_context_limit(messages, &tools, max_context, config.max_tokens as u64);
    let use_cache_control = config.supports_cache_control();

    let mut msgs: Vec<serde_json::Value> = Vec::new();

    for (i, m) in messages.iter().enumerate() {
        match m {
            Message::System(s) => {
                if use_cache_control {
                    msgs.push(serde_json::json!({
                        "role": "system",
                        "content": [{
                            "type": "text",
                            "text": s.content,
                            "cache_control": {"type": "ephemeral"}
                        }]
                    }));
                } else {
                    msgs.push(serde_json::json!({
                        "role": "system",
                        "content": s.content
                    }));
                }
            }
            Message::User(u) => {
                if use_cache_control && i == messages.len() - 1 {
                    msgs.push(serde_json::json!({
                        "role": "user",
                        "content": [{
                            "type": "text",
                            "text": u.content,
                            "cache_control": {"type": "ephemeral"}
                        }]
                    }));
                } else {
                    msgs.push(serde_json::json!({"role": "user", "content": u.content}));
                }
            }
            Message::Assistant(a) => {
                let mut msg = serde_json::json!({
                    "role": "assistant",
                    "content": a.content.as_deref().unwrap_or("")
                });
                if !a.tool_calls.is_empty() {
                    msg["tool_calls"] = serde_json::json!(a.tool_calls.iter().map(|tc| {
                        serde_json::json!({
                            "id": tc.id,
                            "type": "function",
                            "function": {"name": tc.name, "arguments": tc.arguments}
                        })
                    }).collect::<Vec<_>>());
                }
                msgs.push(msg);
            }
            Message::Tool(t) => {
                msgs.push(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": t.tool_call_id,
                    "content": t.content,
                }));
            }
        }
    }

    // Cap max_tokens so prompt + completion fit within context window
    let est_prompt_tokens = estimate_message_tokens(&messages);
    let mut max_tokens = config.max_tokens.min(
        config.context_window.saturating_sub(est_prompt_tokens).saturating_sub(100)
    );

    // Cerebras models have lower output token limits than OpenRouter models.
    // Cap to 8192 to avoid mid-stream server errors.
    if config.llm_provider == LlmProvider::Cerebras {
        max_tokens = max_tokens.min(8192);
    }

    let mut payload = serde_json::json!({
        "model": config.default_model,
        "messages": msgs,
        "stream": true,
        "max_tokens": max_tokens,
    });

    // Request usage stats in the final streaming chunk (OpenAI extension).
    // Only supported by OpenRouter and some providers — skip for Cerebras to avoid 400 errors.
    if config.llm_provider == LlmProvider::OpenRouter {
        payload["stream_options"] = serde_json::json!({"include_usage": true});
    }

    if !tools.is_empty() {
        let tool_defs: Vec<serde_json::Value> = tools
            .iter()
            .map(|t| {
                serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect();
        payload["tools"] = serde_json::Value::Array(tool_defs);
    }

    payload
}

// === Streaming tool dispatch ===

/// Prepare a streaming request to OpenRouter. Returns the raw byte stream
/// for use with `StreamProcessor` in a `tokio::select!` loop, enabling
/// tool execution to begin while the LLM is still generating.
pub async fn prepare_stream(
    config: &Config,
    messages: &[Message],
    tools: &[ToolDef],
) -> Result<impl futures::Stream<Item = reqwest::Result<bytes::Bytes>> + use<>> {
    let msg_count = messages.len();
    let est_tokens = estimate_message_tokens(messages);
    let tool_count = tools.len();
    tracing::info!(
        model = %config.default_model,
        messages = msg_count,
        tools = tool_count,
        est_input_tokens = est_tokens,
        "LLM prepare_stream: initiating"
    );

    let payload = build_payload(config, messages, tools);
    let request_start = std::time::Instant::now();

    let client = reqwest::Client::new();
    let mut req = client
        .post(config.llm_api_url())
        .header("Authorization", format!("Bearer {}", config.llm_api_key()))
        .header("Content-Type", "application/json");

    if config.llm_provider == LlmProvider::OpenRouter {
        req = req
            .header("HTTP-Referer", "https://agentic.bitnob.com")
            .header("X-Title", "Agentic Runtime");
    }

    let response = req
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "LLM prepare_stream: HTTP request failed");
            AgentError::Provider(format!("HTTP error: {e}"))
        })?;

    let http_ms = request_start.elapsed().as_millis();

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        tracing::error!(status = %status, body_len = body.len(), http_ms, "LLM prepare_stream: provider error");
        let provider_name = match config.llm_provider {
            LlmProvider::OpenRouter => "OpenRouter",
            LlmProvider::Cerebras => "Cerebras",
        };
        return Err(AgentError::Provider(format!("{provider_name} {status}: {body}")));
    }

    tracing::debug!(http_ms, "LLM prepare_stream: connection established");
    Ok(response.bytes_stream())
}

/// Incremental SSE stream processor that detects completed tool calls
/// during streaming, enabling early tool dispatch.
///
/// Tool call completion is detected when:
/// 1. A new tool call index appears → all previous indices are complete
/// 2. A `finish_reason` is received → all remaining tool calls are complete
pub struct StreamProcessor {
    builder: ResponseBuilder,
    buffer: String,
    /// Tool calls that have been detected as complete during streaming.
    ready_tools: Vec<ToolCall>,
    /// Highest tool call index seen so far — used to detect transitions.
    max_emitted_index: Option<usize>,
    /// Whether the stream has finished (received [DONE] or finish_reason).
    done: bool,
    model: String,
}

impl StreamProcessor {
    pub fn new(model: &str) -> Self {
        Self {
            builder: ResponseBuilder::default(),
            buffer: String::new(),
            ready_tools: Vec::new(),
            max_emitted_index: None,
            done: false,
            model: model.to_string(),
        }
    }

    /// Feed raw bytes from the HTTP stream. Parses SSE lines, renders text
    /// deltas via `on_text`, and detects completed tool calls.
    ///
    /// Returns `Err` on parse errors or cancellation.
    pub fn feed(&mut self, bytes: &[u8], on_text: &mut dyn FnMut(&str)) -> Result<()> {
        if CANCELLED.load(Ordering::Relaxed) {
            tracing::warn!("LLM StreamProcessor: cancelled");
            return Err(AgentError::Cancelled);
        }

        self.buffer.push_str(&String::from_utf8_lossy(bytes));

        while let Some(pos) = self.buffer.find('\n') {
            let line = self.buffer[..pos].trim().to_string();
            self.buffer = self.buffer[pos + 1..].to_string();

            if line.is_empty() || line.starts_with(':') {
                continue;
            }

            if let Some(data) = line.strip_prefix("data: ") {
                if data.trim() == "[DONE]" {
                    self.emit_remaining();
                    self.done = true;
                    tracing::debug!(
                        tool_calls = self.builder.tool_calls.len(),
                        finish_reason = ?self.builder.finish_reason,
                        "LLM StreamProcessor: [DONE] received"
                    );
                    return Ok(());
                }

                // Log raw SSE chunks at trace level for debugging provider issues
                tracing::trace!(raw_data = %data, "LLM StreamProcessor: raw SSE chunk");

                let prev_count = self.builder.tool_calls.len();
                self.builder.process_chunk(data, on_text)?;
                let new_count = self.builder.tool_calls.len();

                if new_count > prev_count {
                    let tc = &self.builder.tool_calls[new_count - 1];
                    tracing::debug!(
                        index = new_count - 1,
                        name = %tc.name,
                        "LLM StreamProcessor: new tool call detected during stream"
                    );
                    self.emit_tools_up_to(prev_count);
                }

                if self.builder.finish_reason.is_some() {
                    tracing::debug!(
                        finish_reason = ?self.builder.finish_reason,
                        tool_calls = self.builder.tool_calls.len(),
                        "LLM StreamProcessor: finish_reason received"
                    );
                    self.emit_remaining();
                    self.done = true;
                }
            }
        }

        Ok(())
    }

    /// Take all tool calls that have been detected as complete since the last call.
    pub fn take_ready_tools(&mut self) -> Vec<ToolCall> {
        std::mem::take(&mut self.ready_tools)
    }

    /// Whether the stream has finished.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Consume the processor and return the final response.
    pub fn finish(self) -> (AssistantMsg, bool) {
        let (response, truncated) = self.builder.build(&self.model);
        tracing::info!(
            prompt_tokens = response.usage.prompt_tokens,
            completion_tokens = response.usage.completion_tokens,
            cache_read = response.usage.cache_read_tokens,
            cache_write = response.usage.cache_write_tokens,
            tool_calls = response.tool_calls.len(),
            has_text = response.content.is_some(),
            truncated,
            finish_reason = ?if truncated { Some("length") } else { Some("stop") },
            "LLM StreamProcessor: finished"
        );
        (response, truncated)
    }

    /// Emit tool calls with indices below `up_to` that haven't been emitted yet.
    fn emit_tools_up_to(&mut self, up_to: usize) {
        let start = self.max_emitted_index.map(|i| i + 1).unwrap_or(0);
        for i in start..up_to {
            let tc = &self.builder.tool_calls[i];
            if !tc.name.is_empty() {
                self.ready_tools.push(ToolCall {
                    id: if tc.id.is_empty() {
                        format!("call_gen_{i}_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
                    } else {
                        tc.id.clone()
                    },
                    name: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                });
                self.max_emitted_index = Some(i);
            }
        }
    }

    /// Emit all remaining tool calls (called on finish_reason or [DONE]).
    fn emit_remaining(&mut self) {
        let start = self.max_emitted_index.map(|i| i + 1).unwrap_or(0);
        for i in start..self.builder.tool_calls.len() {
            let tc = &self.builder.tool_calls[i];
            if !tc.name.is_empty() {
                self.ready_tools.push(ToolCall {
                    id: if tc.id.is_empty() {
                        format!("call_gen_{i}_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
                    } else {
                        tc.id.clone()
                    },
                    name: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                });
                self.max_emitted_index = Some(i);
            }
        }
    }
}

// === SSE chunk parsing ===

#[derive(Default)]
struct ResponseBuilder {
    content: String,
    tool_calls: Vec<ToolCallBuilder>,
    usage: TokenUsage,
    finish_reason: Option<String>,
}

#[derive(Default)]
struct ToolCallBuilder {
    id: String,
    name: String,
    arguments: String,
}

impl ResponseBuilder {
    fn process_chunk(&mut self, data: &str, on_text: &mut dyn FnMut(&str)) -> Result<()> {
        let chunk: Chunk = match serde_json::from_str(data) {
            Ok(c) => c,
            Err(e) => {
                // Log the raw data that failed to parse — helps debug provider format differences
                tracing::warn!(raw = %data.chars().take(500).collect::<String>(), error = %e, "LLM: chunk parse failed");
                return Err(AgentError::Provider(format!("Parse error: {e}")));
            }
        };

        // Check for provider errors embedded in SSE chunks
        if let Some(error) = &chunk.error {
            let err_str = serde_json::to_string(error).unwrap_or_else(|_| format!("{:?}", error));
            tracing::error!(error = %err_str, "LLM: provider returned error in SSE chunk");
            return Err(AgentError::Provider(format!("Provider error: {err_str}")));
        }

        if let Some(usage) = chunk.usage {
            self.usage = TokenUsage {
                prompt_tokens: usage.prompt_tokens.unwrap_or(0),
                completion_tokens: usage.completion_tokens.unwrap_or(0),
                total_tokens: usage.total_tokens.unwrap_or(0),
                cache_read_tokens: usage.cache_read_input_tokens.unwrap_or(0),
                cache_write_tokens: usage.cache_creation_input_tokens.unwrap_or(0),
            };
        }

        let choices = chunk.choices.unwrap_or_default();
        if choices.is_empty() {
            tracing::debug!(raw = %data.chars().take(300).collect::<String>(), "LLM: chunk has no choices");
        }
        for choice in choices {
            if let Some(reason) = choice.finish_reason {
                self.finish_reason = Some(reason);
            }
            let delta = match choice.delta {
                Some(d) => d,
                None => continue,
            };

            if let Some(text) = &delta.content {
                if !text.is_empty() {
                    self.content.push_str(text);
                    on_text(text);
                }
            }

            for tc in delta.tool_calls.unwrap_or_default() {
                let idx = tc.index.unwrap_or(0) as usize;
                while self.tool_calls.len() <= idx {
                    self.tool_calls.push(ToolCallBuilder::default());
                }
                if let Some(id) = tc.id {
                    self.tool_calls[idx].id = id;
                }
                if let Some(f) = &tc.function {
                    if let Some(name) = &f.name {
                        self.tool_calls[idx].name = name.clone();
                    }
                    if let Some(args) = &f.arguments {
                        self.tool_calls[idx].arguments.push_str(args);
                    } else if let Some(params) = &f.parameters {
                        // Some providers (e.g. Cerebras) use `parameters` instead of `arguments`
                        let s = if params.is_string() {
                            params.as_str().unwrap_or("").to_string()
                        } else {
                            serde_json::to_string(params).unwrap_or_default()
                        };
                        self.tool_calls[idx].arguments.push_str(&s);
                    }
                }
                // Fallback: some providers put name/parameters at top level (not inside `function`)
                if tc.function.is_none() {
                    if let Some(name) = tc.name {
                        self.tool_calls[idx].name = name;
                    }
                    if let Some(params) = tc.parameters {
                        let s = if params.is_string() {
                            params.as_str().unwrap_or("").to_string()
                        } else {
                            serde_json::to_string(&params).unwrap_or_default()
                        };
                        self.tool_calls[idx].arguments.push_str(&s);
                    }
                }
            }
        }

        Ok(())
    }

    fn build(self, model: &str) -> (AssistantMsg, bool) {
        let truncated = self.finish_reason.as_deref() == Some("length");
        let tool_calls: Vec<ToolCall> = self
            .tool_calls
            .into_iter()
            .enumerate()
            .map(|(i, tc)| ToolCall {
                // Some providers (e.g. Cerebras) may not return tool call IDs
                id: if tc.id.is_empty() {
                    format!("call_gen_{i}_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
                } else {
                    tc.id
                },
                name: tc.name,
                arguments: tc.arguments,
            })
            .collect();

        (AssistantMsg {
            content: if self.content.is_empty() {
                None
            } else {
                Some(self.content)
            },
            tool_calls,
            usage: self.usage,
            model: model.to_string(),
        }, truncated)
    }
}

#[derive(Deserialize)]
struct Chunk {
    choices: Option<Vec<ChunkChoice>>,
    usage: Option<ChunkUsage>,
    /// Captures provider-level errors returned inside SSE chunks
    error: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct ChunkChoice {
    delta: Option<ChunkDelta>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ChunkDelta {
    content: Option<String>,
    tool_calls: Option<Vec<ChunkToolCall>>,
}

#[derive(Deserialize)]
struct ChunkToolCall {
    index: Option<u32>,
    id: Option<String>,
    function: Option<ChunkFunction>,
    /// Cerebras-style: `name` at top level instead of inside `function`
    name: Option<String>,
    /// Cerebras-style: `parameters` as object at top level
    parameters: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct ChunkFunction {
    name: Option<String>,
    arguments: Option<String>,
    /// Some providers use `parameters` instead of `arguments`
    parameters: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct ChunkUsage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}

// === Cost estimation ===

pub fn estimate_cost(model: &str, usage: &TokenUsage) -> f64 {
    // Per-million-token rates (input, output, cache_read, cache_write)
    let (inp, out, cr, cw) = estimate_rates(model);

    let uncached_input = usage.prompt_tokens.saturating_sub(usage.cache_read_tokens);
    let input_cost = uncached_input as f64 * inp / 1_000_000.0;
    let output_cost = usage.completion_tokens as f64 * out / 1_000_000.0;
    let cache_read_cost = usage.cache_read_tokens as f64 * cr / 1_000_000.0;
    let cache_write_cost = usage.cache_write_tokens as f64 * cw / 1_000_000.0;
    let total = input_cost + output_cost + cache_read_cost + cache_write_cost;

    tracing::debug!(
        model,
        uncached_input,
        prompt_tokens = usage.prompt_tokens,
        completion_tokens = usage.completion_tokens,
        cache_read = usage.cache_read_tokens,
        cache_write = usage.cache_write_tokens,
        input_cost = %format!("{:.6}", input_cost),
        output_cost = %format!("{:.6}", output_cost),
        cache_read_cost = %format!("{:.6}", cache_read_cost),
        cache_write_cost = %format!("{:.6}", cache_write_cost),
        total_cost = %format!("{:.6}", total),
        "LLM cost: breakdown"
    );

    total
}

/// Simple non-streaming utility call (for classification, distillation, synthesis).
/// Uses the utility model and returns the assistant's text content.
pub async fn utility_call(config: &Config, payload: &serde_json::Value) -> Option<serde_json::Value> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .ok()?;

    let mut req = client
        .post(config.llm_api_url())
        .header("Authorization", format!("Bearer {}", config.llm_api_key()))
        .header("Content-Type", "application/json");

    if config.llm_provider == LlmProvider::OpenRouter {
        req = req
            .header("HTTP-Referer", "https://agentic.bitnob.com")
            .header("X-Title", "Agentic Utility");
    }

    let response = req.json(payload).send().await.ok()?;

    if !response.status().is_success() {
        tracing::debug!(status = %response.status(), "Utility LLM call failed");
        return None;
    }

    response.json().await.ok()
}

/// Look up per-million-token rates for a model: (input, output, cache_read, cache_write).
fn estimate_rates(model: &str) -> (f64, f64, f64, f64) {
    // Cerebras models
    if model.contains("gpt-oss-120b") {
        return (0.35, 0.75, 0.0, 0.0);
    }
    if model.contains("llama3.1-8b") || model.contains("llama-3.1-8b") {
        return (0.10, 0.10, 0.0, 0.0);
    }
    if model.contains("qwen-3-235b") || model.contains("qwen3-235b") {
        return (0.60, 1.20, 0.0, 0.0);
    }
    if model.contains("zai-glm") {
        return (2.25, 2.75, 0.0, 0.0);
    }

    // OpenRouter / standard models
    if model.contains("sonnet") {
        (3.0, 15.0, 0.30, 3.75)
    } else if model.contains("opus") {
        (15.0, 75.0, 1.50, 18.75)
    } else if model.contains("haiku") {
        (0.80, 4.0, 0.08, 1.0)
    } else if model.contains("gpt-4o") {
        (2.50, 10.0, 0.0, 0.0)
    } else if model.contains("o3") {
        (2.0, 8.0, 0.0, 0.0)
    } else if model.contains("gemini") {
        (1.25, 10.0, 0.0, 0.0)
    } else {
        (1.0, 3.0, 0.0, 0.0) // fallback estimate
    }
}
