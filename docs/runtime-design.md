# Agentic Runtime - Production Design Document (Rust)

**Status:** DRAFT - For Review
**Date:** 2026-03-06
**Author:** Architecture Team

---

## 1. Executive Summary

We are building a **production-grade agentic runtime in Rust** — a high-performance framework that transforms our current prompt-based BI system into a deployable, observable agent platform. The runtime draws architectural patterns from **pi-mono** (provider-agnostic LLM abstraction, event-driven agent loop, typed tool system) and **Claude Code** (sub-agent delegation, permission model, skill system, hooks).

**Why Rust:**
- **Performance** — Zero-cost abstractions, no GC pauses. Sub-millisecond tool dispatch, concurrent agent execution without runtime overhead.
- **Safety** — Memory safety without GC. The borrow checker enforces that agents can't corrupt shared state. `Send + Sync` bounds guarantee safe concurrency.
- **Reliability** — `Result<T, E>` everywhere. No null pointer exceptions, no unhandled promise rejections. Every error path is explicit.
- **Single binary** — Deploy one static binary. No Node.js, no npm, no Docker layers for a runtime. Just copy and run.
- **Async-native** — Tokio gives us a production-grade async runtime with work-stealing, I/O drivers, timers, and cancellation via `CancellationToken`.
- **Ecosystem** — `reqwest` (HTTP), `sqlx` (PostgreSQL), `clickhouse-rs`, `duckdb-rs`, `axum` (HTTP server), `tungstenite` (WebSocket), `serde` (serialization) — all battle-tested.

**What we're building:** A self-contained agent binary deployable as CLI, HTTP server, Slack bot, or embedded library — purpose-built for business intelligence.

**What changes from today:** Today, Claude Code IS our runtime and prompts define behavior. After this, we own the runtime. Claude Code becomes a development tool, not the production deployment target.

---

## 2. Architecture Overview

### Layered Architecture

```
┌─────────────────────────────────────────────────────────┐
│                    DEPLOYMENT LAYER                      │
│  CLI  │  HTTP/WS Server  │  Slack Bot  │  Library (FFI)  │
├─────────────────────────────────────────────────────────┤
│                    SKILL LAYER                           │
│  /analyze  /report  /kpi  /cohort  /investigate  ...     │
├─────────────────────────────────────────────────────────┤
│                    AGENT LAYER                           │
│  AgentLoop  │  SubAgents  │  Steering  │  State Machine  │
├─────────────────────────────────────────────────────────┤
│                    TOOL LAYER                            │
│  ClickHouse │ PostgreSQL │ DuckDB │ WebSearch │ Slack    │
├─────────────────────────────────────────────────────────┤
│                    LLM LAYER                             │
│  Provider Registry │ Streaming │ Context Management      │
├─────────────────────────────────────────────────────────┤
│                    CORE LAYER                            │
│  Types │ Events │ Config │ Memory │ Safety │ Tracing     │
└─────────────────────────────────────────────────────────┘
```

### Crate Structure (Cargo Workspace)

```
agentic-runtime/
├── Cargo.toml                  # Workspace root
├── crates/
│   ├── agentic-core/           # Types, events, config, safety
│   ├── agentic-ai/             # LLM provider abstraction
│   ├── agentic-agent/          # Agent loop, state machine, sub-agents
│   ├── agentic-tools/          # Tool definitions + implementations
│   ├── agentic-skills/         # Skill workflow engine
│   ├── agentic-memory/         # Schema cache, query library, execution history
│   ├── agentic-server/         # axum HTTP + WebSocket server
│   ├── agentic-cli/            # Interactive terminal (ratatui)
│   └── agentic-slack/          # Slack bot adapter
├── agents/                     # Sub-agent system prompts (markdown)
├── config/                     # Runtime configuration
├── memory/                     # Persistent state
├── output/                     # Intermediate results
└── reports/                    # Generated reports
```

---

## 3. Core Layer (`agentic-core`)

### 3.1 Type System

```rust
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// === Messages ===

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "camelCase")]
pub enum Message {
    User(UserMessage),
    Assistant(AssistantMessage),
    ToolResult(ToolResultMessage),
    System(SystemMessage),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserMessage {
    pub content: Vec<ContentBlock>,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssistantMessage {
    pub content: Vec<ContentBlock>,
    pub model: String,
    pub provider: Provider,
    pub usage: TokenUsage,
    pub stop_reason: StopReason,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResultMessage {
    pub tool_call_id: String,
    pub tool_name: String,
    pub content: Vec<ContentBlock>,
    pub is_error: bool,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemMessage {
    pub content: String,
    pub timestamp: DateTime<Utc>,
}

// === Content Blocks ===

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ContentBlock {
    Text { text: String },
    Image { data: String, mime_type: ImageMimeType },
    Thinking { thinking: String },
    ToolCall(ToolCall),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum ImageMimeType {
    #[serde(rename = "image/png")]
    Png,
    #[serde(rename = "image/jpeg")]
    Jpeg,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum StopReason {
    Stop,
    Length,
    ToolUse,
    Error,
    Aborted,
}

// === Token Usage ===

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
    pub cost: TokenCost,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenCost {
    pub input: Decimal,
    pub output: Decimal,
    pub total: Decimal,
}

// === Provider & Model ===

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Anthropic,
    OpenAI,
    Google,
    Bedrock,
    OpenRouter,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    Off,
    Minimal,
    Low,
    Medium,
    High,
}
```

### 3.2 Event System

```rust
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_stream::Stream;

// === Agent Events ===

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    AgentStart { timestamp: DateTime<Utc> },
    AgentEnd { messages: Vec<Message>, timestamp: DateTime<Utc> },

    TurnStart { turn: u32, timestamp: DateTime<Utc> },
    TurnEnd { turn: u32, tool_results: Vec<ToolResultMessage>, timestamp: DateTime<Utc> },

    MessageStart { message: Message, timestamp: DateTime<Utc> },
    MessageUpdate { delta: StreamDelta, timestamp: DateTime<Utc> },
    MessageEnd { message: Message, timestamp: DateTime<Utc> },

    ToolExecutionStart { tool_call_id: String, tool_name: String, timestamp: DateTime<Utc> },
    ToolExecutionUpdate { tool_call_id: String, partial: String, timestamp: DateTime<Utc> },
    ToolExecutionEnd { tool_call_id: String, result: ToolResultMessage, timestamp: DateTime<Utc> },

    SkillStart { skill: String, timestamp: DateTime<Utc> },
    SkillStep { skill: String, step: String, message: String, timestamp: DateTime<Utc> },
    SkillEnd { skill: String, success: bool, timestamp: DateTime<Utc> },

    ApprovalRequired { tool_name: String, preview: String, timestamp: DateTime<Utc> },

    Error { message: String, timestamp: DateTime<Utc> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamDelta {
    TextDelta { content_index: usize, delta: String },
    ThinkingDelta { content_index: usize, delta: String },
    ToolCallStart { content_index: usize, tool_call: ToolCall },
    ToolCallDelta { content_index: usize, delta: String },
    ToolCallEnd { content_index: usize, tool_call: ToolCall },
}

// === Event Stream ===
// Rust equivalent of pi-mono's EventStream<T, R>
// Uses tokio channels for backpressure-aware streaming

pub struct EventStream {
    rx: mpsc::Receiver<AgentEvent>,
    result_rx: oneshot::Receiver<Vec<Message>>,
}

impl EventStream {
    /// Consume events as an async stream
    pub fn events(&mut self) -> impl Stream<Item = AgentEvent> + '_ {
        tokio_stream::wrappers::ReceiverStream::new(&mut self.rx)
    }

    /// Await final result after stream completes
    pub async fn result(self) -> Result<Vec<Message>, AgentError> {
        self.result_rx.await.map_err(|_| AgentError::StreamClosed)
    }
}

// For broadcast to multiple subscribers (UI, logging, metrics)
pub struct EventBus {
    tx: broadcast::Sender<AgentEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity);
        Self { tx }
    }

    pub fn emit(&self, event: AgentEvent) {
        let _ = self.tx.send(event); // OK if no subscribers
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.tx.subscribe()
    }
}
```

### 3.3 Configuration

```rust
use std::path::PathBuf;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct RuntimeConfig {
    pub default_model: String,
    pub default_provider: Provider,
    pub thinking_level: ThinkingLevel,
    pub safety: SafetyConfig,
    pub data_sources: HashMap<String, DataSourceConfig>,
    pub memory: MemoryConfig,
    pub delivery: DeliveryConfig,
    pub logging: LoggingConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SafetyConfig {
    /// SQL statements allowed (e.g., ["SELECT", "WITH", "SHOW", "DESCRIBE"])
    pub allowed_statements: Vec<String>,
    pub default_row_limit: u64,
    pub default_timeout_seconds: u64,
    pub max_row_limit: u64,

    /// Tools requiring explicit user approval before execution
    pub require_approval: Vec<String>,
    /// Tools auto-approved (no confirmation needed)
    pub auto_approve: Vec<String>,

    /// Regex patterns for secrets/PII redaction in output
    pub redact_patterns: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DataSourceConfig {
    #[serde(rename = "type")]
    pub source_type: DataSourceType,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database: Option<String>,
    pub user: Option<String>,
    /// Env var name to resolve password (never stored in config)
    pub password_env: Option<String>,
    pub defaults: DataSourceDefaults,
    pub permissions: Permission,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataSourceType {
    ClickHouse,
    PostgreSQL,
    DuckDB,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    ReadOnly,
    ReadWrite,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DataSourceDefaults {
    pub timeout_seconds: u64,
    pub max_rows: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MemoryConfig {
    pub backend: MemoryBackend,
    pub path: PathBuf,
    pub schema_ttl_hours: u64,
    pub execution_ttl_days: u64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryBackend {
    File,
    SQLite,
}
```

### 3.4 Safety Engine

```rust
use sqlparser::dialect::ClickHouseDialect;
use sqlparser::parser::Parser;
use sqlparser::ast::Statement;
use regex::RegexSet;

pub struct SafetyEngine {
    config: SafetyConfig,
    redact_patterns: RegexSet,
}

#[derive(Debug)]
pub struct SafetyResult {
    pub allowed: bool,
    pub violations: Vec<String>,
    pub sanitized: Option<String>,
}

impl SafetyEngine {
    pub fn new(config: SafetyConfig) -> Result<Self, AgentError> {
        let redact_patterns = RegexSet::new(&config.redact_patterns)?;
        Ok(Self { config, redact_patterns })
    }

    /// Parse-level SQL validation (not regex — actual AST parsing)
    pub fn validate_sql(&self, sql: &str) -> SafetyResult {
        let dialect = ClickHouseDialect {};
        let ast = match Parser::parse_sql(&dialect, sql) {
            Ok(ast) => ast,
            Err(e) => return SafetyResult {
                allowed: false,
                violations: vec![format!("SQL parse error: {e}")],
                sanitized: None,
            },
        };

        let mut violations = Vec::new();
        let mut needs_limit = true;

        for stmt in &ast {
            match stmt {
                Statement::Query(_) => { /* SELECT — allowed */ }
                _ => {
                    violations.push(format!(
                        "Statement type '{}' not allowed. Only SELECT/WITH permitted.",
                        statement_type_name(stmt)
                    ));
                }
            }

            // Check for LIMIT clause
            if has_limit(stmt) {
                needs_limit = false;
            }
        }

        // Auto-fix: inject LIMIT if missing
        let sanitized = if needs_limit && violations.is_empty() {
            Some(format!("{sql} LIMIT {}", self.config.default_row_limit))
        } else {
            None
        };

        SafetyResult {
            allowed: violations.is_empty(),
            violations,
            sanitized,
        }
    }

    /// Redact secrets and PII from output
    pub fn redact(&self, output: &str) -> String {
        let mut result = output.to_string();
        for pattern in self.redact_patterns.patterns() {
            let re = regex::Regex::new(pattern).unwrap();
            result = re.replace_all(&result, "[REDACTED]").to_string();
        }
        result
    }

    /// Check if a tool requires user approval
    pub fn requires_approval(&self, tool_name: &str) -> bool {
        self.config.require_approval.contains(&tool_name.to_string())
    }
}
```

### 3.5 Error Types

```rust
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("LLM provider error: {0}")]
    Provider(String),

    #[error("Tool execution error [{tool}]: {message}")]
    ToolExecution { tool: String, message: String },

    #[error("Safety violation: {0}")]
    Safety(String),

    #[error("SQL validation failed: {violations:?}")]
    SqlValidation { violations: Vec<String> },

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Memory error: {0}")]
    Memory(String),

    #[error("Aborted by user")]
    Aborted,

    #[error("Stream closed unexpectedly")]
    StreamClosed,

    #[error("Timeout after {seconds}s")]
    Timeout { seconds: u64 },

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Approval denied for tool: {0}")]
    ApprovalDenied(String),
}

pub type AgentResult<T> = Result<T, AgentError>;
```

---

## 4. LLM Layer (`agentic-ai`)

### 4.1 Provider Abstraction

```rust
use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

// === Model Registry ===

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub provider: Provider,
    pub context_window: u64,
    pub max_tokens: u64,
    pub reasoning: bool,
    pub input_types: Vec<InputType>,
    pub cost: ModelCost,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum InputType { Text, Image }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCost {
    pub input_per_million: Decimal,
    pub output_per_million: Decimal,
    pub cache_read_per_million: Decimal,
    pub cache_write_per_million: Decimal,
}

pub struct ModelRegistry {
    models: HashMap<(Provider, String), ModelInfo>,
}

impl ModelRegistry {
    pub fn get(&self, provider: Provider, model_id: &str) -> Option<&ModelInfo> {
        self.models.get(&(provider, model_id.to_string()))
    }

    pub fn list(&self, provider: Option<Provider>) -> Vec<&ModelInfo> {
        self.models.values()
            .filter(|m| provider.map_or(true, |p| m.provider == p))
            .collect()
    }
}

// === Provider Trait ===

#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Stream a completion from the LLM
    async fn stream(
        &self,
        model: &ModelInfo,
        context: &LlmContext,
        options: &StreamOptions,
        event_tx: mpsc::Sender<LlmStreamEvent>,
        cancel: CancellationToken,
    ) -> AgentResult<AssistantMessage>;
}

#[derive(Debug, Clone)]
pub struct LlmContext {
    pub system_prompt: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDefinition>,
}

#[derive(Debug, Clone)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,  // JSON Schema
}

#[derive(Debug, Clone, Default)]
pub struct StreamOptions {
    pub thinking_level: ThinkingLevel,
    pub thinking_budget: Option<u64>,
    pub max_tokens: Option<u64>,
    pub temperature: Option<f32>,
    pub cache_retention: CacheRetention,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum CacheRetention { #[default] None, Short, Long }

// === Stream Events (from LLM) ===

#[derive(Debug, Clone)]
pub enum LlmStreamEvent {
    Start,
    TextDelta { content_index: usize, delta: String },
    ThinkingDelta { content_index: usize, delta: String },
    ToolCallStart { content_index: usize, tool_call: ToolCall },
    ToolCallDelta { content_index: usize, delta: String },
    ToolCallEnd { content_index: usize, tool_call: ToolCall },
    Done { message: AssistantMessage },
    Error { error: String },
}
```

### 4.2 Anthropic Provider

```rust
use eventsource_stream::Eventsource;
use futures::StreamExt;

pub struct AnthropicProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl AnthropicProvider {
    pub fn new(api_key: String) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_key,
            base_url: "https://api.anthropic.com".to_string(),
        }
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    async fn stream(
        &self,
        model: &ModelInfo,
        context: &LlmContext,
        options: &StreamOptions,
        event_tx: mpsc::Sender<LlmStreamEvent>,
        cancel: CancellationToken,
    ) -> AgentResult<AssistantMessage> {
        let payload = build_anthropic_payload(model, context, options);

        let response = self.client
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2024-10-22")
            .header("content-type", "application/json")
            .json(&payload)
            .send()
            .await?;

        let mut stream = response.bytes_stream().eventsource();
        let mut builder = AssistantMessageBuilder::new(model, &self.api_key);

        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    return Err(AgentError::Aborted);
                }
                event = stream.next() => {
                    match event {
                        Some(Ok(sse)) => {
                            let llm_event = parse_anthropic_sse(&sse, &mut builder)?;
                            if let Some(evt) = llm_event {
                                if let LlmStreamEvent::Done { ref message } = evt {
                                    let _ = event_tx.send(evt).await;
                                    return Ok(message.clone());
                                }
                                let _ = event_tx.send(evt).await;
                            }
                        }
                        Some(Err(e)) => return Err(AgentError::Provider(e.to_string())),
                        None => break,
                    }
                }
            }
        }

        Ok(builder.build())
    }
}
```

### 4.3 Provider Registry

```rust
pub struct ProviderRegistry {
    providers: HashMap<Provider, Box<dyn LlmProvider>>,
    models: ModelRegistry,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            providers: HashMap::new(),
            models: ModelRegistry::default(),
        }
    }

    pub fn register(&mut self, provider: Provider, implementation: Box<dyn LlmProvider>) {
        self.providers.insert(provider, implementation);
    }

    pub fn get(&self, provider: Provider) -> AgentResult<&dyn LlmProvider> {
        self.providers.get(&provider)
            .map(|p| p.as_ref())
            .ok_or(AgentError::Config(format!("Provider {provider:?} not registered")))
    }

    /// Initialize from config — create providers from env-based API keys
    pub fn from_config(config: &RuntimeConfig) -> AgentResult<Self> {
        let mut registry = Self::new();

        // Always register Anthropic (primary)
        if let Ok(key) = std::env::var("ANTHROPIC_API_KEY") {
            registry.register(Provider::Anthropic, Box::new(AnthropicProvider::new(key)));
        }

        // Optional: OpenAI fallback
        if let Ok(key) = std::env::var("OPENAI_API_KEY") {
            registry.register(Provider::OpenAI, Box::new(OpenAIProvider::new(key)));
        }

        // Optional: Google fallback
        if let Ok(key) = std::env::var("GEMINI_API_KEY") {
            registry.register(Provider::Google, Box::new(GoogleProvider::new(key)));
        }

        Ok(registry)
    }
}
```

### 4.4 Context Transformation Pipeline

```rust
/// Stage 1: Transform context (async, potentially expensive)
/// - Inject schema context from memory
/// - Prune old messages beyond token budget
/// - Inject relevant past queries from memory
#[async_trait]
pub trait ContextTransformer: Send + Sync {
    async fn transform(
        &self,
        messages: Vec<Message>,
        cancel: CancellationToken,
    ) -> AgentResult<Vec<Message>>;
}

/// Stage 2: Convert agent messages to LLM-compatible messages (fast, sync)
/// - Filter out custom message types
/// - Normalize for provider compatibility
pub trait MessageConverter: Send + Sync {
    fn convert(&self, messages: &[Message]) -> Vec<Message>;
}

/// Default transformer that injects schemas + past queries
pub struct BiContextTransformer {
    memory: Arc<dyn MemoryManager>,
}

#[async_trait]
impl ContextTransformer for BiContextTransformer {
    async fn transform(
        &self,
        mut messages: Vec<Message>,
        _cancel: CancellationToken,
    ) -> AgentResult<Vec<Message>> {
        // Extract user's latest message to find relevant context
        if let Some(Message::User(user_msg)) = messages.last() {
            let text = extract_text(&user_msg.content);
            let context = self.memory.get_relevant_context(&text).await?;

            // Inject schemas as system context
            if !context.schemas.is_empty() {
                let schema_text = format_schemas(&context.schemas);
                messages.insert(0, Message::System(SystemMessage {
                    content: schema_text,
                    timestamp: Utc::now(),
                }));
            }
        }
        Ok(messages)
    }
}
```

---

## 5. Agent Layer (`agentic-agent`)

### 5.1 Agent State Machine

```rust
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock, Notify};
use tokio_util::sync::CancellationToken;

pub struct Agent {
    state: Arc<RwLock<AgentState>>,
    options: AgentOptions,
    event_bus: EventBus,
    steering_tx: mpsc::Sender<Message>,
    steering_rx: Arc<Mutex<mpsc::Receiver<Message>>>,
    followup_tx: mpsc::Sender<Message>,
    followup_rx: Arc<Mutex<mpsc::Receiver<Message>>>,
    cancel: CancellationToken,
    idle_notify: Arc<Notify>,
}

#[derive(Debug)]
pub struct AgentState {
    pub system_prompt: String,
    pub model: ModelInfo,
    pub thinking_level: ThinkingLevel,
    pub tools: Vec<Arc<dyn AgentTool>>,
    pub messages: Vec<Message>,
    pub is_streaming: bool,
    pub pending_tool_calls: HashSet<String>,
    pub error: Option<String>,
}

pub struct AgentOptions {
    pub provider_registry: Arc<ProviderRegistry>,
    pub context_transformer: Option<Arc<dyn ContextTransformer>>,
    pub message_converter: Option<Arc<dyn MessageConverter>>,
    pub safety: Arc<SafetyEngine>,
    pub memory: Arc<dyn MemoryManager>,
    pub steering_mode: QueueMode,
    pub followup_mode: QueueMode,
    pub max_turns: u32,              // safety limit (default: 20)
    pub approval_handler: Arc<dyn ApprovalHandler>,
}

#[derive(Debug, Clone, Copy)]
pub enum QueueMode { All, OneAtATime }

/// Trait for handling tool approval requests
#[async_trait]
pub trait ApprovalHandler: Send + Sync {
    async fn request_approval(
        &self,
        tool_name: &str,
        preview: &str,
    ) -> AgentResult<bool>;
}

impl Agent {
    pub fn new(options: AgentOptions) -> Self {
        let (steering_tx, steering_rx) = mpsc::channel(32);
        let (followup_tx, followup_rx) = mpsc::channel(32);

        Self {
            state: Arc::new(RwLock::new(AgentState::default())),
            options,
            event_bus: EventBus::new(256),
            steering_tx,
            steering_rx: Arc::new(Mutex::new(steering_rx)),
            followup_tx,
            followup_rx: Arc::new(Mutex::new(followup_rx)),
            cancel: CancellationToken::new(),
            idle_notify: Arc::new(Notify::new()),
        }
    }

    /// Send a prompt and get a streaming event receiver
    pub async fn prompt(&self, input: &str) -> AgentResult<EventStream> {
        let user_msg = Message::User(UserMessage {
            content: vec![ContentBlock::Text { text: input.to_string() }],
            timestamp: Utc::now(),
        });

        // Append user message to state
        {
            let mut state = self.state.write().await;
            state.messages.push(user_msg.clone());
            state.is_streaming = true;
        }

        let (event_tx, event_rx) = mpsc::channel(256);
        let (result_tx, result_rx) = oneshot::channel();

        // Spawn the agent loop
        let agent = self.clone_inner();
        tokio::spawn(async move {
            let result = agent_loop(agent, event_tx.clone()).await;
            match result {
                Ok(messages) => { let _ = result_tx.send(messages); }
                Err(e) => {
                    let _ = event_tx.send(AgentEvent::Error {
                        message: e.to_string(),
                        timestamp: Utc::now(),
                    }).await;
                }
            }
        });

        Ok(EventStream { rx: event_rx, result_rx })
    }

    /// Interrupt the current execution
    pub async fn steer(&self, message: Message) {
        let _ = self.steering_tx.send(message).await;
    }

    /// Queue a message for after completion
    pub async fn follow_up(&self, message: Message) {
        let _ = self.followup_tx.send(message).await;
    }

    /// Cancel the current operation
    pub fn abort(&self) {
        self.cancel.cancel();
    }

    /// Wait for the agent to finish
    pub async fn wait_for_idle(&self) {
        self.idle_notify.notified().await;
    }

    /// Subscribe to events
    pub fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.event_bus.subscribe()
    }
}
```

### 5.2 Agent Loop

```rust
async fn agent_loop(
    agent: AgentInner,
    event_tx: mpsc::Sender<AgentEvent>,
) -> AgentResult<Vec<Message>> {
    let mut new_messages: Vec<Message> = Vec::new();
    let mut turn: u32 = 0;

    event_tx.send(AgentEvent::AgentStart { timestamp: Utc::now() }).await.ok();

    loop {
        turn += 1;
        if turn > agent.options.max_turns {
            return Err(AgentError::Safety("Max turns exceeded".into()));
        }

        event_tx.send(AgentEvent::TurnStart { turn, timestamp: Utc::now() }).await.ok();

        // === 1. Transform context ===
        let messages = {
            let state = agent.state.read().await;
            state.messages.clone()
        };

        let transformed = if let Some(ref transformer) = agent.options.context_transformer {
            transformer.transform(messages, agent.cancel.clone()).await?
        } else {
            messages
        };

        // === 2. Convert to LLM format ===
        let llm_messages = if let Some(ref converter) = agent.options.message_converter {
            converter.convert(&transformed)
        } else {
            transformed
        };

        // === 3. Build LLM context ===
        let state = agent.state.read().await;
        let context = LlmContext {
            system_prompt: state.system_prompt.clone(),
            messages: llm_messages,
            tools: build_tool_definitions(&state.tools),
        };
        let model = state.model.clone();
        drop(state);

        // === 4. Stream LLM response ===
        let provider = agent.options.provider_registry.get(model.provider)?;
        let (llm_tx, mut llm_rx) = mpsc::channel(128);
        let stream_options = StreamOptions {
            thinking_level: agent.state.read().await.thinking_level,
            ..Default::default()
        };

        let stream_cancel = agent.cancel.child_token();
        let stream_handle = tokio::spawn({
            let model = model.clone();
            let context = context.clone();
            async move {
                provider.stream(&model, &context, &stream_options, llm_tx, stream_cancel).await
            }
        });

        // Forward LLM stream events to agent events
        event_tx.send(AgentEvent::MessageStart {
            message: Message::Assistant(AssistantMessage::default()),
            timestamp: Utc::now(),
        }).await.ok();

        while let Some(llm_event) = llm_rx.recv().await {
            let agent_event = map_llm_event_to_agent_event(&llm_event);
            event_tx.send(agent_event).await.ok();
        }

        let assistant_msg = stream_handle.await
            .map_err(|e| AgentError::Provider(e.to_string()))??;

        event_tx.send(AgentEvent::MessageEnd {
            message: Message::Assistant(assistant_msg.clone()),
            timestamp: Utc::now(),
        }).await.ok();

        // Append assistant message to state
        {
            let mut state = agent.state.write().await;
            state.messages.push(Message::Assistant(assistant_msg.clone()));
        }
        new_messages.push(Message::Assistant(assistant_msg.clone()));

        // === 5. Execute tool calls ===
        let tool_calls: Vec<ToolCall> = assistant_msg.content.iter()
            .filter_map(|c| match c {
                ContentBlock::ToolCall(tc) => Some(tc.clone()),
                _ => None,
            })
            .collect();

        if tool_calls.is_empty() {
            // No tool calls — check for follow-up messages
            let mut followup_rx = agent.followup_rx.lock().await;
            match followup_rx.try_recv() {
                Ok(msg) => {
                    let mut state = agent.state.write().await;
                    state.messages.push(msg.clone());
                    new_messages.push(msg);
                    // Continue loop with follow-up
                    event_tx.send(AgentEvent::TurnEnd {
                        turn, tool_results: vec![], timestamp: Utc::now(),
                    }).await.ok();
                    continue;
                }
                Err(_) => break, // Done — no more work
            }
        }

        let mut tool_results = Vec::new();
        let mut steered = false;

        for tool_call in &tool_calls {
            // Check for steering interruption
            {
                let mut steering_rx = agent.steering_rx.lock().await;
                if let Ok(steer_msg) = steering_rx.try_recv() {
                    let mut state = agent.state.write().await;
                    state.messages.push(steer_msg.clone());
                    new_messages.push(steer_msg);
                    steered = true;

                    // Skip remaining tools — mark as cancelled
                    let cancel_result = ToolResultMessage {
                        tool_call_id: tool_call.id.clone(),
                        tool_name: tool_call.name.clone(),
                        content: vec![ContentBlock::Text {
                            text: "Cancelled: user interrupted".into(),
                        }],
                        is_error: true,
                        timestamp: Utc::now(),
                    };
                    tool_results.push(cancel_result);
                    break;
                }
            }

            event_tx.send(AgentEvent::ToolExecutionStart {
                tool_call_id: tool_call.id.clone(),
                tool_name: tool_call.name.clone(),
                timestamp: Utc::now(),
            }).await.ok();

            // Find tool
            let tool = {
                let state = agent.state.read().await;
                state.tools.iter()
                    .find(|t| t.name() == tool_call.name)
                    .cloned()
            };

            let result = match tool {
                Some(tool) => {
                    // Check approval if dangerous
                    if agent.options.safety.requires_approval(tool.name()) {
                        event_tx.send(AgentEvent::ApprovalRequired {
                            tool_name: tool.name().to_string(),
                            preview: format!("{:?}", tool_call.arguments),
                            timestamp: Utc::now(),
                        }).await.ok();

                        let approved = agent.options.approval_handler
                            .request_approval(tool.name(), &format!("{:?}", tool_call.arguments))
                            .await?;

                        if !approved {
                            ToolResultMessage {
                                tool_call_id: tool_call.id.clone(),
                                tool_name: tool_call.name.clone(),
                                content: vec![ContentBlock::Text {
                                    text: "User denied approval for this tool".into(),
                                }],
                                is_error: true,
                                timestamp: Utc::now(),
                            }
                        } else {
                            execute_tool(tool.as_ref(), tool_call, &agent, &event_tx).await
                        }
                    } else {
                        execute_tool(tool.as_ref(), tool_call, &agent, &event_tx).await
                    }
                }
                None => ToolResultMessage {
                    tool_call_id: tool_call.id.clone(),
                    tool_name: tool_call.name.clone(),
                    content: vec![ContentBlock::Text {
                        text: format!("Unknown tool: {}", tool_call.name),
                    }],
                    is_error: true,
                    timestamp: Utc::now(),
                },
            };

            event_tx.send(AgentEvent::ToolExecutionEnd {
                tool_call_id: tool_call.id.clone(),
                result: result.clone(),
                timestamp: Utc::now(),
            }).await.ok();

            // Append to state
            {
                let mut state = agent.state.write().await;
                state.messages.push(Message::ToolResult(result.clone()));
            }
            new_messages.push(Message::ToolResult(result.clone()));
            tool_results.push(result);
        }

        event_tx.send(AgentEvent::TurnEnd {
            turn, tool_results, timestamp: Utc::now(),
        }).await.ok();

        if steered {
            continue; // Process steering message in next turn
        }

        // Tool calls were executed — loop to get LLM's response
    }

    // Mark idle
    {
        let mut state = agent.state.write().await;
        state.is_streaming = false;
    }
    agent.idle_notify.notify_waiters();

    event_tx.send(AgentEvent::AgentEnd {
        messages: new_messages.clone(),
        timestamp: Utc::now(),
    }).await.ok();

    Ok(new_messages)
}

async fn execute_tool(
    tool: &dyn AgentTool,
    tool_call: &ToolCall,
    agent: &AgentInner,
    event_tx: &mpsc::Sender<AgentEvent>,
) -> ToolResultMessage {
    let cancel = agent.cancel.child_token();

    // Progress callback
    let tool_call_id = tool_call.id.clone();
    let tx = event_tx.clone();
    let on_update = Arc::new(move |partial: String| {
        let _ = tx.try_send(AgentEvent::ToolExecutionUpdate {
            tool_call_id: tool_call_id.clone(),
            partial,
            timestamp: Utc::now(),
        });
    });

    match tool.execute(&tool_call.id, tool_call.arguments.clone(), cancel, on_update).await {
        Ok(result) => ToolResultMessage {
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            content: result.content,
            is_error: false,
            timestamp: Utc::now(),
        },
        Err(e) => ToolResultMessage {
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            content: vec![ContentBlock::Text { text: e.to_string() }],
            is_error: true,
            timestamp: Utc::now(),
        },
    }
}
```

### 5.3 Sub-Agent Delegation

```rust
pub struct SubAgentManager {
    configs: HashMap<String, SubAgentConfig>,
    provider_registry: Arc<ProviderRegistry>,
    tool_registry: Arc<ToolRegistry>,
    safety: Arc<SafetyEngine>,
    memory: Arc<dyn MemoryManager>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubAgentConfig {
    pub name: String,
    pub system_prompt_path: PathBuf,   // agents/data.md
    pub tools: Vec<String>,            // subset of available tools
    pub model: Option<String>,         // override model
    pub thinking_level: Option<ThinkingLevel>,
    pub max_turns: Option<u32>,
}

#[derive(Debug)]
pub struct SubAgentResult {
    pub agent: String,
    pub messages: Vec<Message>,
    pub output_files: Vec<PathBuf>,
    pub duration: std::time::Duration,
    pub token_usage: TokenUsage,
    pub error: Option<String>,
}

impl SubAgentManager {
    /// Spawn a sub-agent and await completion
    pub async fn execute(
        &self,
        name: &str,
        task: &str,
        cancel: CancellationToken,
    ) -> AgentResult<SubAgentResult> {
        let config = self.configs.get(name)
            .ok_or(AgentError::Config(format!("Unknown sub-agent: {name}")))?;

        let system_prompt = tokio::fs::read_to_string(&config.system_prompt_path).await?;
        let tools = self.tool_registry.get_for_agent(&config.tools);

        let agent = Agent::new(AgentOptions {
            provider_registry: self.provider_registry.clone(),
            safety: self.safety.clone(),
            memory: self.memory.clone(),
            max_turns: config.max_turns.unwrap_or(10),
            // ... other options
            ..Default::default()
        });

        // Set sub-agent state
        {
            let mut state = agent.state.write().await;
            state.system_prompt = system_prompt;
            if let Some(ref model_id) = config.model {
                // resolve model from registry
            }
            state.tools = tools;
        }

        let start = std::time::Instant::now();
        let stream = agent.prompt(task).await?;
        let messages = stream.result().await?;

        Ok(SubAgentResult {
            agent: name.to_string(),
            messages,
            output_files: vec![], // populated by file_write tool
            duration: start.elapsed(),
            token_usage: TokenUsage::default(), // aggregate from messages
            error: None,
        })
    }

    /// Spawn multiple sub-agents concurrently
    pub async fn execute_parallel(
        &self,
        tasks: Vec<(&str, &str)>,  // (agent_name, task)
        cancel: CancellationToken,
    ) -> Vec<AgentResult<SubAgentResult>> {
        let futures: Vec<_> = tasks.into_iter()
            .map(|(name, task)| {
                let cancel = cancel.child_token();
                self.execute(name, task, cancel)
            })
            .collect();

        futures::future::join_all(futures).await
    }
}
```

---

## 6. Tool Layer (`agentic-tools`)

### 6.1 Tool Trait

```rust
use async_trait::async_trait;
use serde_json::Value;
use std::sync::Arc;

/// Core tool trait — all tools implement this
#[async_trait]
pub trait AgentTool: Send + Sync {
    fn name(&self) -> &str;
    fn label(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters_schema(&self) -> Value;   // JSON Schema
    fn dangerous(&self) -> bool;

    async fn execute(
        &self,
        tool_call_id: &str,
        arguments: Value,
        cancel: CancellationToken,
        on_update: Arc<dyn Fn(String) + Send + Sync>,
    ) -> AgentResult<ToolResult>;
}

#[derive(Debug, Clone)]
pub struct ToolResult {
    pub content: Vec<ContentBlock>,
    pub details: Option<Value>,  // UI metadata, not sent to LLM
}

pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn AgentTool>>,
}

impl ToolRegistry {
    pub fn register(&mut self, tool: Arc<dyn AgentTool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn AgentTool>> {
        self.tools.get(name).cloned()
    }

    pub fn get_for_agent(&self, names: &[String]) -> Vec<Arc<dyn AgentTool>> {
        names.iter()
            .filter_map(|n| self.tools.get(n).cloned())
            .collect()
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools.values().map(|t| ToolDefinition {
            name: t.name().to_string(),
            description: t.description().to_string(),
            parameters: t.parameters_schema(),
        }).collect()
    }
}
```

### 6.2 ClickHouse Tool

```rust
pub struct ClickHouseTool {
    client: reqwest::Client,
    host: String,
    port: u16,
    database: String,
    user: String,
    password: String,
    safety: Arc<SafetyEngine>,
}

#[async_trait]
impl AgentTool for ClickHouseTool {
    fn name(&self) -> &str { "clickhouse_query" }
    fn label(&self) -> &str { "Query ClickHouse" }
    fn description(&self) -> &str {
        "Execute a read-only SQL query against the ClickHouse analytical warehouse. \
         Returns results as CSV with headers."
    }
    fn dangerous(&self) -> bool { false }

    fn parameters_schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "sql": {
                    "type": "string",
                    "description": "SQL SELECT query to execute"
                },
                "format": {
                    "type": "string",
                    "enum": ["CSVWithNames", "JSONEachRow", "Pretty"],
                    "default": "CSVWithNames"
                },
                "save_as": {
                    "type": "string",
                    "description": "Optional: save results to output/<filename>.csv"
                }
            },
            "required": ["sql"]
        })
    }

    async fn execute(
        &self,
        _tool_call_id: &str,
        arguments: Value,
        cancel: CancellationToken,
        _on_update: Arc<dyn Fn(String) + Send + Sync>,
    ) -> AgentResult<ToolResult> {
        let sql = arguments["sql"].as_str()
            .ok_or(AgentError::ToolExecution {
                tool: "clickhouse_query".into(),
                message: "Missing 'sql' parameter".into(),
            })?;

        let format = arguments["format"].as_str().unwrap_or("CSVWithNames");
        let save_as = arguments["save_as"].as_str();

        // 1. Safety validation (AST-level SQL parsing)
        let safety_result = self.safety.validate_sql(sql);
        if !safety_result.allowed {
            return Err(AgentError::SqlValidation {
                violations: safety_result.violations,
            });
        }

        let final_sql = safety_result.sanitized.as_deref().unwrap_or(sql);

        // 2. Execute query with timeout
        let url = format!(
            "http://{}:{}/?database={}&max_execution_time=30",
            self.host, self.port, self.database
        );

        let response = tokio::select! {
            _ = cancel.cancelled() => return Err(AgentError::Aborted),
            result = self.client
                .post(&url)
                .header("X-ClickHouse-User", &self.user)
                .header("X-ClickHouse-Key", &self.password)
                .body(format!("{final_sql} FORMAT {format}"))
                .send() => result?,
        };

        if !response.status().is_success() {
            let error = response.text().await?;
            return Err(AgentError::ToolExecution {
                tool: "clickhouse_query".into(),
                message: error,
            });
        }

        let data = response.text().await?;

        // 3. Optionally save to file
        if let Some(filename) = save_as {
            let path = format!("output/{filename}");
            tokio::fs::write(&path, &data).await?;
        }

        // 4. Redact any secrets in output
        let safe_data = self.safety.redact(&data);

        Ok(ToolResult {
            content: vec![ContentBlock::Text { text: safe_data }],
            details: Some(serde_json::json!({
                "row_count": data.lines().count().saturating_sub(1),
                "bytes": data.len(),
                "saved_to": save_as,
            })),
        })
    }
}
```

### 6.3 DuckDB Tool

```rust
pub struct DuckDbTool {
    db_path: Option<PathBuf>,   // None = in-memory
}

#[async_trait]
impl AgentTool for DuckDbTool {
    fn name(&self) -> &str { "duckdb_query" }
    fn label(&self) -> &str { "Analyze with DuckDB" }
    fn description(&self) -> &str {
        "Run analytical SQL on local CSV/Parquet files using DuckDB in-memory engine. \
         Can read from output/ directory."
    }
    fn dangerous(&self) -> bool { false }

    fn parameters_schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "sql": { "type": "string", "description": "DuckDB SQL query" },
                "save_as": { "type": "string", "description": "Save results to output/<filename>" }
            },
            "required": ["sql"]
        })
    }

    async fn execute(
        &self,
        _id: &str,
        arguments: Value,
        cancel: CancellationToken,
        _on_update: Arc<dyn Fn(String) + Send + Sync>,
    ) -> AgentResult<ToolResult> {
        let sql = arguments["sql"].as_str()
            .ok_or(AgentError::ToolExecution {
                tool: "duckdb_query".into(),
                message: "Missing 'sql' parameter".into(),
            })?;
        let save_as = arguments["save_as"].as_str();

        // DuckDB operations are CPU-bound — run on blocking thread pool
        let sql = sql.to_string();
        let save_as = save_as.map(String::from);

        let result = tokio::task::spawn_blocking(move || -> AgentResult<String> {
            let db = duckdb::Connection::open_in_memory()
                .map_err(|e| AgentError::ToolExecution {
                    tool: "duckdb_query".into(),
                    message: e.to_string(),
                })?;

            let mut stmt = db.prepare(&sql)
                .map_err(|e| AgentError::ToolExecution {
                    tool: "duckdb_query".into(),
                    message: e.to_string(),
                })?;

            // Format as CSV
            let output = execute_to_csv(&mut stmt)?;

            if let Some(filename) = save_as {
                std::fs::write(format!("output/{filename}"), &output)?;
            }

            Ok(output)
        }).await
        .map_err(|e| AgentError::ToolExecution {
            tool: "duckdb_query".into(),
            message: e.to_string(),
        })??;

        Ok(ToolResult {
            content: vec![ContentBlock::Text { text: result }],
            details: None,
        })
    }
}
```

### 6.4 Other Tools (Summary)

```rust
// All implement AgentTool trait:

pub struct PostgresTool { /* sqlx::PgPool, safety engine */ }
pub struct SchemaDiscoverTool { /* memory manager, data sources */ }
pub struct FileReadTool { /* allowed_paths whitelist */ }
pub struct FileWriteTool { /* allowed_paths: output/, reports/ */ }
pub struct WebSearchTool { /* reqwest client, search API key */ }
pub struct WebFetchTool { /* reqwest client, content extraction */ }
pub struct SlackSendTool { /* webhook URL — dangerous: true */ }
pub struct WebhookSendTool { /* endpoint URL — dangerous: true */ }
```

---

## 7. Skill Layer (`agentic-skills`)

### 7.1 Skill Trait

```rust
use async_trait::async_trait;
use tokio::sync::mpsc;

#[async_trait]
pub trait Skill: Send + Sync {
    fn name(&self) -> &str;
    fn label(&self) -> &str;
    fn description(&self) -> &str;

    async fn execute(
        &self,
        ctx: SkillContext,
        params: Value,
        event_tx: mpsc::Sender<SkillEvent>,
        cancel: CancellationToken,
    ) -> AgentResult<SkillResult>;
}

pub struct SkillContext {
    pub agent: Arc<Agent>,
    pub sub_agents: Arc<SubAgentManager>,
    pub memory: Arc<dyn MemoryManager>,
    pub safety: Arc<SafetyEngine>,
    pub config: Arc<RuntimeConfig>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillEvent {
    pub step: String,
    pub status: StepStatus,
    pub message: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus { Started, Progress, Complete, Error }

#[derive(Debug, Serialize)]
pub struct SkillResult {
    pub success: bool,
    pub output_files: Vec<PathBuf>,
    pub summary: String,
    pub duration: std::time::Duration,
    pub steps: Vec<StepResult>,
}

pub struct SkillRegistry {
    skills: HashMap<String, Arc<dyn Skill>>,
}

impl SkillRegistry {
    pub fn register(&mut self, skill: Arc<dyn Skill>) {
        self.skills.insert(skill.name().to_string(), skill);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Skill>> {
        self.skills.get(name).cloned()
    }

    pub fn list(&self) -> Vec<(&str, &str)> {
        self.skills.values().map(|s| (s.name(), s.description())).collect()
    }
}
```

### 7.2 Example: KPI Skill

```rust
pub struct KpiSkill;

#[async_trait]
impl Skill for KpiSkill {
    fn name(&self) -> &str { "kpi" }
    fn label(&self) -> &str { "KPI Dashboard" }
    fn description(&self) -> &str { "Generate key metrics dashboard with period comparisons" }

    async fn execute(
        &self,
        ctx: SkillContext,
        params: Value,
        tx: mpsc::Sender<SkillEvent>,
        cancel: CancellationToken,
    ) -> AgentResult<SkillResult> {
        let start = std::time::Instant::now();
        let period = params["period"].as_str().unwrap_or("today");
        let compare = params["compare"].as_str().unwrap_or("WoW,MoM");

        // Step 1: Load schemas
        emit(&tx, "schemas", StepStatus::Started, "Loading cached schemas").await;
        let schemas = ctx.memory.get_schemas("brails").await?;
        emit(&tx, "schemas", StepStatus::Complete,
            &format!("{} schemas loaded", schemas.len())).await;

        // Step 2: Parallel data gathering
        emit(&tx, "data", StepStatus::Started, "Querying data sources in parallel").await;
        let results = ctx.sub_agents.execute_parallel(vec![
            ("data", &format!("Pull transaction volume and revenue for {period}")),
            ("data", &format!("Pull user activity metrics for {period}")),
            ("data", &format!("Pull comparison periods: {compare}")),
        ], cancel.child_token()).await;

        let successes = results.iter().filter(|r| r.is_ok()).count();
        emit(&tx, "data", StepStatus::Complete,
            &format!("{successes}/{} datasets gathered", results.len())).await;

        // Step 3: Analysis
        emit(&tx, "analysis", StepStatus::Started, "Computing KPIs").await;
        ctx.sub_agents.execute(
            "analysis",
            "Join the datasets in output/, compute KPIs with WoW/MoM deltas, flag anomalies",
            cancel.child_token(),
        ).await?;
        emit(&tx, "analysis", StepStatus::Complete, "KPIs computed").await;

        // Step 4: Format report
        emit(&tx, "report", StepStatus::Started, "Formatting dashboard").await;
        let report = ctx.sub_agents.execute(
            "report",
            "Format KPI dashboard as markdown with tables and period comparisons",
            cancel.child_token(),
        ).await?;
        emit(&tx, "report", StepStatus::Complete, "Dashboard ready").await;

        // Step 5: Cache execution
        ctx.memory.save_execution(ExecutionLog {
            skill: "kpi".into(),
            params: params.clone(),
            duration: start.elapsed(),
            success: true,
            ..Default::default()
        }).await?;

        Ok(SkillResult {
            success: true,
            output_files: report.output_files,
            summary: "KPI dashboard generated".into(),
            duration: start.elapsed(),
            steps: vec![],
        })
    }
}
```

---

## 8. Memory Layer (`agentic-memory`)

```rust
use async_trait::async_trait;

#[async_trait]
pub trait MemoryManager: Send + Sync {
    // Schema cache (TTL: 24h)
    async fn get_schema(&self, connection: &str, table: &str) -> AgentResult<Option<TableSchema>>;
    async fn get_schemas(&self, connection: &str) -> AgentResult<Vec<TableSchema>>;
    async fn save_schema(&self, schema: TableSchema) -> AgentResult<()>;

    // Query library (no TTL, ranked by usage)
    async fn find_queries(&self, intent: &str, limit: usize) -> AgentResult<Vec<SavedQuery>>;
    async fn save_query(&self, query: SavedQuery) -> AgentResult<()>;

    // Execution history (TTL: 30 days)
    async fn get_recent_executions(&self, skill: Option<&str>, limit: usize) -> AgentResult<Vec<ExecutionLog>>;
    async fn save_execution(&self, log: ExecutionLog) -> AgentResult<()>;

    // Context injection
    async fn get_relevant_context(&self, user_message: &str) -> AgentResult<ContextInjection>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableSchema {
    pub connection: String,
    pub table: String,
    pub discovered_at: DateTime<Utc>,
    pub row_count_approx: u64,
    pub columns: Vec<ColumnSchema>,
    pub relationships: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnSchema {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedQuery {
    pub intent: String,
    pub description: String,
    pub sql: String,
    pub output_columns: Vec<String>,
    pub used_count: u64,
    pub last_used: DateTime<Utc>,
}

// === Backends ===

/// File-based backend (JSON files — compatible with existing memory/ dir)
pub struct FileMemoryBackend {
    base_path: PathBuf,
}

/// SQLite backend (production)
pub struct SqliteMemoryBackend {
    pool: sqlx::SqlitePool,
}

// Both implement MemoryManager trait
```

---

## 9. Deployment Layer

### 9.1 CLI (`agentic-cli`)

```rust
use ratatui::{/* terminal UI */};
use rustyline::Editor;

#[tokio::main]
async fn main() -> AgentResult<()> {
    // Parse CLI args
    let args = Args::parse();

    // Load config
    let config = load_config(&args.config)?;

    // Initialize runtime
    let runtime = RuntimeBuilder::new(config)
        .with_default_tools()
        .with_default_skills()
        .with_default_sub_agents()
        .build()
        .await?;

    match args.command {
        Command::Interactive => run_repl(runtime).await,
        Command::Prompt { message } => run_once(runtime, &message).await,
        Command::Skill { name, params } => run_skill(runtime, &name, params).await,
        Command::Serve { port } => run_server(runtime, port).await,
    }
}

async fn run_repl(runtime: Runtime) -> AgentResult<()> {
    let mut rl = Editor::<()>::new()?;

    loop {
        match rl.readline("agentic> ") {
            Ok(line) => {
                let line = line.trim();
                if line.is_empty() { continue; }
                if line == "/quit" { break; }

                if line.starts_with('/') {
                    // Skill invocation
                    let parts: Vec<&str> = line[1..].splitn(2, ' ').collect();
                    let skill_name = parts[0];
                    let params = parts.get(1).unwrap_or(&"");
                    runtime.run_skill(skill_name, params).await?;
                } else {
                    // Direct prompt — stream response
                    let stream = runtime.agent.prompt(line).await?;
                    let mut events = stream.events();
                    while let Some(event) = events.next().await {
                        render_event(&event);
                    }
                }

                rl.add_history_entry(line)?;
            }
            Err(_) => break,
        }
    }
    Ok(())
}
```

### 9.2 HTTP Server (`agentic-server`)

```rust
use axum::{
    extract::{State, WebSocket, WebSocketUpgrade},
    routing::{get, post},
    Json, Router,
};
use tower_http::cors::CorsLayer;

pub async fn serve(runtime: Arc<Runtime>, port: u16) -> AgentResult<()> {
    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/prompt", post(prompt_handler))
        .route("/api/skill/{name}", post(skill_handler))
        .route("/api/skills", get(list_skills))
        .route("/api/schemas", get(list_schemas))
        .route("/api/metrics", get(metrics_handler))
        .route("/api/stream", get(ws_handler))
        .route("/api/stream/sse", get(sse_handler))
        .layer(CorsLayer::permissive())
        .with_state(runtime);

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await?;
    tracing::info!("Agentic server listening on port {port}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn prompt_handler(
    State(runtime): State<Arc<Runtime>>,
    Json(req): Json<PromptRequest>,
) -> Result<Json<PromptResponse>, AppError> {
    let stream = runtime.agent.prompt(&req.message).await?;
    let messages = stream.result().await?;
    Ok(Json(PromptResponse { messages }))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(runtime): State<Arc<Runtime>>,
) -> impl axum::response::IntoResponse {
    ws.on_upgrade(|socket| handle_websocket(socket, runtime))
}

async fn handle_websocket(mut socket: WebSocket, runtime: Arc<Runtime>) {
    while let Some(Ok(msg)) = socket.recv().await {
        if let axum::extract::ws::Message::Text(text) = msg {
            let request: WsRequest = serde_json::from_str(&text).unwrap();

            match request {
                WsRequest::Prompt { message } => {
                    let stream = runtime.agent.prompt(&message).await.unwrap();
                    let mut events = stream.events();
                    while let Some(event) = events.next().await {
                        let json = serde_json::to_string(&event).unwrap();
                        socket.send(axum::extract::ws::Message::Text(json)).await.ok();
                    }
                }
                WsRequest::Steer { message } => {
                    runtime.agent.steer(Message::User(UserMessage {
                        content: vec![ContentBlock::Text { text: message }],
                        timestamp: Utc::now(),
                    })).await;
                }
                WsRequest::Abort => {
                    runtime.agent.abort();
                }
            }
        }
    }
}

/// SSE endpoint for streaming (simpler than WebSocket for read-only consumers)
async fn sse_handler(
    State(runtime): State<Arc<Runtime>>,
    axum::extract::Query(params): axum::extract::Query<SseParams>,
) -> axum::response::Sse<impl futures::Stream<Item = Result<axum::response::sse::Event, std::convert::Infallible>>> {
    let stream = runtime.agent.prompt(&params.prompt).await.unwrap();
    let event_stream = tokio_stream::wrappers::ReceiverStream::new(stream.rx)
        .map(|event| {
            Ok(axum::response::sse::Event::default()
                .json_data(event)
                .unwrap())
        });

    axum::response::Sse::new(event_stream)
}
```

### 9.3 Docker Deployment

```dockerfile
# Multi-stage build — final image is ~20MB
FROM rust:1.82-bookworm AS builder
WORKDIR /app
COPY . .
RUN cargo build --release --bin agentic

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/agentic /usr/local/bin/agentic
COPY agents/ /app/agents/
COPY config/ /app/config/

EXPOSE 8080
ENV RUST_LOG=info
CMD ["agentic", "serve", "--port", "8080"]
```

---

## 10. Observability

```rust
use tracing::{info, warn, error, instrument};
use tracing_subscriber::{layer::SubscriberExt, EnvFilter};
use metrics::{counter, gauge, histogram};
use metrics_exporter_prometheus::PrometheusBuilder;

/// Initialize tracing + metrics
pub fn init_observability(config: &LoggingConfig) -> AgentResult<()> {
    // Structured JSON logging (for ClickHouse/ELK/Datadog ingestion)
    let json_layer = tracing_subscriber::fmt::layer()
        .json()
        .with_target(true)
        .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE);

    let subscriber = tracing_subscriber::registry()
        .with(EnvFilter::from_default_env())
        .with(json_layer);

    tracing::subscriber::set_global_default(subscriber)?;

    // Prometheus metrics endpoint
    PrometheusBuilder::new()
        .with_http_listener(([0, 0, 0, 0], 9090))
        .install()?;

    Ok(())
}

// Usage in agent loop:

#[instrument(skip(agent, event_tx), fields(turn))]
async fn agent_loop(agent: AgentInner, event_tx: mpsc::Sender<AgentEvent>) -> AgentResult<Vec<Message>> {
    counter!("agent.prompts.total").increment(1);
    gauge!("agent.active").increment(1.0);
    let start = std::time::Instant::now();

    // ... loop body ...

    histogram!("agent.prompt.duration_ms").record(start.elapsed().as_millis() as f64);
    gauge!("agent.active").decrement(1.0);
    Ok(messages)
}

// Per-tool metrics:
#[instrument(skip(tool, agent, event_tx), fields(tool_name = tool.name()))]
async fn execute_tool(/* ... */) -> ToolResultMessage {
    counter!("tool.executions.total", "tool" => tool.name().to_string()).increment(1);
    let start = std::time::Instant::now();

    let result = tool.execute(/* ... */).await;

    histogram!("tool.duration_ms", "tool" => tool.name().to_string())
        .record(start.elapsed().as_millis() as f64);

    if result.is_err() {
        counter!("tool.errors.total", "tool" => tool.name().to_string()).increment(1);
    }

    // ...
}
```

---

## 11. Data Flow Architecture

Unchanged from previous design — same flows, now running in Rust:

```
Single Query:     User → Agent → transformContext → LLM → tool_call → Safety → ClickHouse → LLM → User
Multi-Agent:      User → Skill → parallel SubAgents → CSVs → Analysis Agent → Report Agent → User
Approval Flow:    Tool flagged dangerous → ApprovalHandler → User confirms → Execute
```

---

## 12. Rust Crate Dependency Graph

```
agentic-core (types, events, config, safety, errors)
    ↑
agentic-ai (LLM providers, streaming, context transform)
    ↑
agentic-tools (tool trait, ClickHouse, DuckDB, file, web, slack)
    ↑
agentic-memory (schema cache, query library, file/sqlite backends)
    ↑
agentic-agent (agent loop, state machine, sub-agent manager)
    ↑
agentic-skills (skill trait, kpi, report, analyze, etc.)
    ↑
├── agentic-cli (REPL, terminal rendering)
├── agentic-server (axum HTTP + WS + SSE)
└── agentic-slack (Slack bot adapter)
```

---

## 13. Key Dependencies

| Crate | Purpose | Why |
|-------|---------|-----|
| `tokio` | Async runtime | Industry standard, work-stealing, timers, cancellation |
| `axum` | HTTP server | Tower-based, type-safe extractors, WebSocket support |
| `reqwest` | HTTP client | For ClickHouse HTTP API, LLM APIs, webhooks |
| `serde` / `serde_json` | Serialization | JSON for LLM APIs, config, memory |
| `sqlparser` | SQL AST parsing | Safety engine — parse SQL to validate SELECT-only |
| `duckdb` | Embedded analytics | In-process analytical queries on CSVs |
| `sqlx` | PostgreSQL + SQLite | Async DB driver with compile-time checked queries |
| `clickhouse-rs` | ClickHouse native | Alternative to HTTP for high-throughput queries |
| `eventsource-stream` | SSE parsing | Parse LLM streaming responses |
| `tokio-tungstenite` | WebSocket | Server-side WS for streaming to clients |
| `tracing` | Structured logging | Spans, events, JSON output |
| `metrics` + `metrics-exporter-prometheus` | Metrics | Prometheus-compatible counters, gauges, histograms |
| `rust_decimal` | Financial math | Exact decimal arithmetic (no float for money) |
| `chrono` | Date/time | Timezone-aware timestamps |
| `thiserror` | Error types | Derive Error implementations |
| `clap` | CLI args | Argument parsing with derive macro |
| `config` | Config loading | YAML/TOML/env config merging |
| `regex` | Pattern matching | Secret redaction, PII filtering |
| `ratatui` | Terminal UI | Rich CLI rendering (optional) |
| `rustyline` | Line editing | REPL with history, completion |

---

## 14. Key Design Decisions

| Decision | Choice | Rationale |
|----------|--------|-----------|
| Language | **Rust** | Performance, safety, single binary, no runtime deps |
| Async runtime | tokio | Industry standard, mature ecosystem |
| HTTP framework | axum | Composable, tower middleware, type-safe |
| SQL parsing | sqlparser | Real AST validation, not regex hacks |
| Tool schema | JSON Schema (serde_json::Value) | LLM-native format, no extra codegen |
| Tool dispatch | `dyn AgentTool` trait objects | Runtime polymorphism, plugin-friendly |
| Cancellation | `CancellationToken` | Hierarchical — cancel parent → cancels children |
| Sub-agent comm | CSV files in `output/` | Inspectable, works with DuckDB, language-agnostic |
| Memory | File → SQLite | Start with JSON compatibility, migrate |
| Streaming | `mpsc` channels | Backpressure, bounded, async |
| Event broadcast | `broadcast` channel | Multiple subscribers (UI + logging + metrics) |
| Financial math | `rust_decimal` | Never use f64 for money |
| Error handling | `thiserror` + `Result<T, AgentError>` | Every error path explicit |
| Config | YAML + env overlay | `config` crate merges file + env |

---

## 15. What Rust Gives Us Over TypeScript

| Concern | TypeScript | Rust |
|---------|-----------|------|
| Deployment | Node.js + npm + node_modules | Single static binary (~20MB) |
| Memory | GC pauses, heap allocations | Zero-cost, stack-allocated where possible |
| Concurrency | Single-threaded event loop | Multi-threaded work-stealing (tokio) |
| Safety | Runtime type errors possible | Compile-time memory + type safety |
| Error handling | Unhandled rejections, try/catch | `Result<T,E>` — every error path explicit |
| Financial math | Need `decimal.js` | `rust_decimal` built-in, no float footguns |
| SQL validation | Regex or external tool | `sqlparser` — real AST in-process |
| Startup time | ~500ms (V8 + module load) | ~5ms (native binary) |
| Docker image | ~200MB (Node + deps) | ~20MB (static binary + CA certs) |
| Crash behavior | Uncaught exception → process dies | Panic = abort, but most errors are `Result` |

---

## 16. Migration Path

### Phase 1: Core + AI (Weeks 1-3)
- `agentic-core` — types, events, config, safety engine (sqlparser)
- `agentic-ai` — Anthropic provider with SSE streaming
- Unit tests for safety engine, message types, streaming

**Milestone:** Stream a Claude response with tool calls parsed.

### Phase 2: Tools + Memory (Weeks 4-6)
- `agentic-tools` — ClickHouse, DuckDB, file tools
- `agentic-memory` — file-based backend, migrate existing `memory/` data
- Integration tests against real ClickHouse

**Milestone:** Execute a ClickHouse query with safety validation and result caching.

### Phase 3: Agent + Skills (Weeks 7-10)
- `agentic-agent` — full agent loop, sub-agents, steering
- `agentic-skills` — port core skills (kpi, report, analyze, investigate)
- End-to-end tests

**Milestone:** Run `/kpi` with parallel sub-agents.

### Phase 4: Deployment (Weeks 11-13)
- `agentic-cli` — REPL with streaming output
- `agentic-server` — axum HTTP + WS + SSE
- `agentic-slack` — Slack bot
- Docker build, Helm chart

**Milestone:** Production HTTP server accepting queries.

### Phase 5: Hardening (Weeks 14-16)
- Provider fallback (OpenAI, Google)
- SQLite memory backend
- Prometheus metrics, structured tracing
- Load testing, fuzzing
- CI/CD pipeline

**Milestone:** Production deployment with observability.

---

## 17. Open Questions for Review

1. **Async runtime:** Tokio is the obvious choice — any reason to consider `async-std`?
2. **DuckDB binding:** `duckdb` crate (C FFI) vs shelling out to `duckdb` CLI?
3. **ClickHouse client:** HTTP API (reqwest) vs native protocol (`clickhouse-rs`)?
4. **Plugin system:** Static linking (compile all tools in) vs dynamic loading (`libloading`)?
5. **WASM target:** Should tools be compilable to WASM for browser-side execution?
6. **Python interop:** PyO3 bindings so data scientists can call the runtime from Python?
7. **gRPC:** Add gRPC transport alongside REST/WS for internal service mesh?
8. **Auth:** API key per client, JWT, or integrate with Authentik?
9. **Per-agent models:** Allow cheaper models (Haiku) for data agents, Opus for analysis?

---

## Appendix A: Comparison with Reference Systems

| Feature | Claude Code | pi-mono (TS) | Our Runtime (Rust) |
|---------|------------|-------------|-------------------|
| Language | TypeScript (proprietary) | TypeScript | **Rust** |
| Binary size | ~150MB (Node + Electron) | npm package | **~20MB static binary** |
| Concurrency | Single-threaded | Single-threaded | **Multi-threaded (tokio)** |
| Memory safety | GC | GC | **Borrow checker** |
| LLM | Claude only | Multi-provider | Multi-provider (Anthropic primary) |
| Tools | Built-in (Read, Write, Bash) | App-defined (TypeBox) | **Trait-based (`dyn AgentTool`)** |
| Sub-agents | Agent tool | Not built-in | **First-class SubAgentManager** |
| Skills | .claude/commands/ | N/A | **Skill trait with typed workflows** |
| Safety | Permission prompts | App responsibility | **SafetyEngine (SQL AST parsing)** |
| Streaming | Built-in | EventStream<T,R> | **mpsc channels + broadcast** |
| Deployment | CLI only | Library | **CLI + Server + Slack + Library** |
| Steering | Built-in | steer() / followUp() | **steer() / follow_up() (same pattern)** |
| Observability | None | None | **tracing + prometheus metrics** |

---

## Appendix B: File Layout

```
agentic-runtime/
├── Cargo.toml                          # Workspace manifest
├── Cargo.lock
├── CLAUDE.md                           # Dev instructions (kept for Claude Code)
├── README.md
│
├── crates/
│   ├── agentic-core/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── types.rs                # Message, Content, Token types
│   │       ├── events.rs               # EventStream, AgentEvent, EventBus
│   │       ├── config.rs               # RuntimeConfig, SafetyConfig
│   │       ├── safety.rs               # SafetyEngine (sqlparser-based)
│   │       └── error.rs                # AgentError, AgentResult
│   │
│   ├── agentic-ai/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── types.rs                # ModelInfo, StreamOptions, LlmContext
│   │       ├── models.rs               # Model registry (built-in catalog)
│   │       ├── registry.rs             # ProviderRegistry
│   │       ├── stream.rs               # LlmStreamEvent, SSE parsing
│   │       ├── transform.rs            # ContextTransformer, MessageConverter
│   │       └── providers/
│   │           ├── mod.rs
│   │           ├── anthropic.rs
│   │           ├── openai.rs
│   │           └── google.rs
│   │
│   ├── agentic-tools/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── traits.rs               # AgentTool trait, ToolResult, ToolRegistry
│   │       ├── clickhouse.rs
│   │       ├── postgresql.rs
│   │       ├── duckdb.rs
│   │       ├── schema.rs               # Schema discovery tool
│   │       ├── file.rs                 # File read/write
│   │       ├── web.rs                  # Web search/fetch
│   │       ├── slack.rs                # Slack delivery (dangerous)
│   │       └── webhook.rs              # Webhook delivery (dangerous)
│   │
│   ├── agentic-memory/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── types.rs                # TableSchema, SavedQuery, ExecutionLog
│   │       ├── traits.rs               # MemoryManager trait
│   │       ├── file_backend.rs         # JSON file backend
│   │       └── sqlite_backend.rs       # SQLite backend
│   │
│   ├── agentic-agent/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── agent.rs                # Agent struct, state machine
│   │       ├── agent_loop.rs           # Core dual-loop logic
│   │       ├── sub_agents.rs           # SubAgentManager
│   │       └── context.rs              # BiContextTransformer
│   │
│   ├── agentic-skills/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── traits.rs               # Skill trait, SkillRegistry
│   │       └── skills/
│   │           ├── mod.rs
│   │           ├── analyze.rs
│   │           ├── report.rs
│   │           ├── kpi.rs
│   │           ├── investigate.rs
│   │           ├── compare.rs
│   │           ├── trend.rs
│   │           ├── cohort.rs
│   │           ├── funnel.rs
│   │           ├── segment.rs
│   │           ├── schema.rs
│   │           ├── sql.rs
│   │           ├── explain.rs
│   │           └── research.rs
│   │
│   ├── agentic-server/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── server.rs               # axum router setup
│   │       ├── routes.rs               # REST handlers
│   │       ├── websocket.rs            # WS streaming
│   │       ├── sse.rs                  # SSE streaming
│   │       └── auth.rs                 # API key / JWT middleware
│   │
│   ├── agentic-cli/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs                 # Entry point, clap args
│   │       ├── repl.rs                 # Interactive REPL
│   │       └── render.rs              # Terminal output formatting
│   │
│   └── agentic-slack/
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── bot.rs                  # Slack event handler
│           └── formatter.rs            # Slack Block Kit formatting
│
├── agents/                             # Sub-agent system prompts (markdown)
│   ├── data.md
│   ├── analysis.md
│   ├── report.md
│   ├── research.md
│   ├── action.md
│   ├── data_engineer.md
│   ├── data_scientist.md
│   └── ml_engineer.md
│
├── config/
│   ├── runtime.yaml                    # Full runtime config
│   ├── connections.yaml                # Data source connections
│   └── .env.example                    # Required env vars
│
├── memory/                             # Persistent state
│   ├── schemas/
│   ├── queries/
│   └── executions/
│
├── output/                             # Intermediate results
├── reports/                            # Generated reports
│
├── Dockerfile                          # Multi-stage (~20MB final)
├── docker-compose.yaml                 # Dev environment
└── .github/workflows/ci.yaml          # CI pipeline
```
