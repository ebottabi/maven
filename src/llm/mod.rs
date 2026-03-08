use crate::config::Config;
use crate::error::{AgentError, Result};
use crate::types::*;
use futures::StreamExt;
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::debug;

/// Global cancellation flag — set by Ctrl+C handler, checked during streaming
pub static CANCELLED: AtomicBool = AtomicBool::new(false);

pub fn cancel() {
    CANCELLED.store(true, Ordering::Relaxed);
}

pub fn reset_cancel() {
    CANCELLED.store(false, Ordering::Relaxed);
}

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
    let payload = build_payload(config, messages, tools);

    debug!(model = %config.default_model, "Sending request to OpenRouter");

    let client = reqwest::Client::new();
    let response = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", config.openrouter_api_key))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://agentic.bitnob.com")
        .header("X-Title", "Agentic Runtime")
        .json(&payload)
        .send()
        .await
        .map_err(|e| AgentError::Provider(format!("HTTP error: {e}")))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(AgentError::Provider(format!("OpenRouter {status}: {body}")));
    }

    let mut stream = response.bytes_stream();
    let mut builder = ResponseBuilder::default();
    let mut buffer = String::new();

    while let Some(chunk) = stream.next().await {
        // Check for cancellation between chunks
        if CANCELLED.load(Ordering::Relaxed) {
            return Err(AgentError::Cancelled);
        }

        let bytes = chunk.map_err(|e| AgentError::Provider(format!("Stream error: {e}")))?;
        buffer.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim().to_string();
            buffer = buffer[pos + 1..].to_string();

            if line.is_empty() || line.starts_with(':') {
                continue;
            }

            if let Some(data) = line.strip_prefix("data: ") {
                if data.trim() == "[DONE]" {
                    return Ok(builder.build(&config.default_model));
                }
                builder.process_chunk(data, on_text)?;
            }
        }
    }

    Ok(builder.build(&config.default_model))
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

/// Trim messages to fit within the model's context window.
/// Strategy: keep system prompt + last N messages, truncate long tool results.
fn trim_to_context_limit(messages: &[Message], tools: &[ToolDef], max_context: u64, max_output: u64) -> Vec<Message> {
    let tool_overhead = estimate_tool_def_tokens(tools);
    let budget = max_context.saturating_sub(max_output).saturating_sub(tool_overhead).saturating_sub(500); // 500 token safety margin

    // Always keep the system prompt (first message)
    let system_msg = messages.first().cloned();
    let system_tokens = system_msg.as_ref().map(|m| estimate_message_tokens(&[m.clone()])).unwrap_or(0);

    // First pass: truncate large tool results (>4000 chars → 2000 chars)
    let trimmed: Vec<Message> = messages.iter().map(|m| {
        match m {
            Message::Tool(t) if t.content.len() > 4000 => {
                Message::Tool(ToolMsg {
                    tool_call_id: t.tool_call_id.clone(),
                    content: truncate_tool_content(&t.content, 2000),
                })
            }
            _ => m.clone(),
        }
    }).collect();

    // Check if we fit now
    if estimate_message_tokens(&trimmed) + tool_overhead + max_output <= max_context {
        return trimmed;
    }

    // Second pass: drop older conversation turns (keep system + most recent messages)
    // Find how many messages from the end we can keep
    let mut kept_tokens = system_tokens;
    let mut keep_from = trimmed.len();

    for i in (1..trimmed.len()).rev() {
        let msg_tokens = estimate_message_tokens(&[trimmed[i].clone()]);
        if kept_tokens + msg_tokens > budget {
            break;
        }
        kept_tokens += msg_tokens;
        keep_from = i;
    }

    // Ensure we keep at least the system message + last user message
    let mut result = Vec::new();
    if let Some(sys) = system_msg {
        result.push(sys);
    }

    if keep_from > 1 {
        // Add a summary marker so the LLM knows context was trimmed
        result.push(Message::user(
            "[Context trimmed: earlier conversation messages were removed to fit context window. Continue from what's visible below.]"
        ));
    }

    result.extend_from_slice(&trimmed[keep_from..]);
    result
}

fn build_payload(config: &Config, messages: &[Message], tools: &[ToolDef]) -> serde_json::Value {
    // Trim messages to fit context window (204800 tokens for most models)
    let max_context: u64 = 200_000; // conservative under 204800
    let messages = trim_to_context_limit(messages, tools, max_context, config.max_tokens as u64);

    let mut msgs: Vec<serde_json::Value> = Vec::new();

    for (i, m) in messages.iter().enumerate() {
        match m {
            Message::System(s) => {
                // System message with cache_control for prompt caching
                msgs.push(serde_json::json!({
                    "role": "system",
                    "content": [{
                        "type": "text",
                        "text": s.content,
                        "cache_control": {"type": "ephemeral"}
                    }]
                }));
            }
            Message::User(u) => {
                let mut msg = serde_json::json!({"role": "user", "content": u.content});
                // Cache the last user message for context caching
                if i == messages.len() - 1 {
                    msg = serde_json::json!({
                        "role": "user",
                        "content": [{
                            "type": "text",
                            "text": u.content,
                            "cache_control": {"type": "ephemeral"}
                        }]
                    });
                }
                msgs.push(msg);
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

    let mut payload = serde_json::json!({
        "model": config.default_model,
        "messages": msgs,
        "stream": true,
        "max_tokens": config.max_tokens,
        "stream_options": {"include_usage": true},
    });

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
    let payload = build_payload(config, messages, tools);

    debug!(model = %config.default_model, "Sending request to OpenRouter");

    let client = reqwest::Client::new();
    let response = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", config.openrouter_api_key))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://agentic.bitnob.com")
        .header("X-Title", "Agentic Runtime")
        .json(&payload)
        .send()
        .await
        .map_err(|e| AgentError::Provider(format!("HTTP error: {e}")))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(AgentError::Provider(format!("OpenRouter {status}: {body}")));
    }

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
                    // Emit any remaining tool calls
                    self.emit_remaining();
                    self.done = true;
                    return Ok(());
                }

                let prev_count = self.builder.tool_calls.len();
                self.builder.process_chunk(data, on_text)?;
                let new_count = self.builder.tool_calls.len();

                // Detect tool call completions:
                // If a new tool call index appeared, previous ones are complete
                if new_count > prev_count {
                    self.emit_tools_up_to(prev_count);
                }

                // If finish_reason is set, all tool calls are complete
                if self.builder.finish_reason.is_some() {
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
        self.builder.build(&self.model)
    }

    /// Emit tool calls with indices below `up_to` that haven't been emitted yet.
    fn emit_tools_up_to(&mut self, up_to: usize) {
        let start = self.max_emitted_index.map(|i| i + 1).unwrap_or(0);
        for i in start..up_to {
            let tc = &self.builder.tool_calls[i];
            if !tc.id.is_empty() && !tc.name.is_empty() {
                self.ready_tools.push(ToolCall {
                    id: tc.id.clone(),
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
            if !tc.id.is_empty() && !tc.name.is_empty() {
                self.ready_tools.push(ToolCall {
                    id: tc.id.clone(),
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
        let chunk: Chunk = serde_json::from_str(data)
            .map_err(|e| AgentError::Provider(format!("Parse error: {e}")))?;

        if let Some(usage) = chunk.usage {
            self.usage = TokenUsage {
                prompt_tokens: usage.prompt_tokens.unwrap_or(0),
                completion_tokens: usage.completion_tokens.unwrap_or(0),
                total_tokens: usage.total_tokens.unwrap_or(0),
                cache_read_tokens: usage.cache_read_input_tokens.unwrap_or(0),
                cache_write_tokens: usage.cache_creation_input_tokens.unwrap_or(0),
            };
        }

        for choice in chunk.choices.unwrap_or_default() {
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
            .map(|tc| ToolCall {
                id: tc.id,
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
}

#[derive(Deserialize)]
struct ChunkFunction {
    name: Option<String>,
    arguments: Option<String>,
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
    let (inp, out, cr, cw) = if model.contains("sonnet") {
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
    };

    let uncached_input = usage.prompt_tokens.saturating_sub(usage.cache_read_tokens);
    let input_cost = uncached_input as f64 * inp / 1_000_000.0;
    let output_cost = usage.completion_tokens as f64 * out / 1_000_000.0;
    let cache_read_cost = usage.cache_read_tokens as f64 * cr / 1_000_000.0;
    let cache_write_cost = usage.cache_write_tokens as f64 * cw / 1_000_000.0;

    input_cost + output_cost + cache_read_cost + cache_write_cost
}
