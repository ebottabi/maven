//! Event types for communication between the agent loop and frontends (SSE/web).
//!
//! The `UiEvent` enum is the universal bridge: the agent loop emits these events,
//! and the server's SSE layer converts them to wire-format payloads for web clients.

use tokio::sync::oneshot;

/// Events sent FROM the agent loop TO the frontend for rendering.
pub enum UiEvent {
    // ── Streaming ────────────────────────────────────────
    /// LLM response stream has started (show spinner).
    StreamStart,
    /// Incremental text chunk from the LLM.
    TextDelta(String),
    /// LLM response stream has ended.
    StreamEnd { had_text: bool },

    // ── Tools ────────────────────────────────────────────
    /// A tool has started executing.
    ToolStart { name: String, args_summary: String },
    /// A tool has finished executing.
    ToolResult {
        name: String,
        output: String,
        duration_ms: u128,
        is_error: bool,
    },
    /// A tool was blocked by safety checks.
    ToolBlocked { name: String, reason: String },

    // ── Interactive (agent blocks on oneshot) ─────────────
    /// Bash command needs user confirmation. Agent blocks until response.
    BashConfirm {
        command: String,
        response_tx: oneshot::Sender<bool>,
    },
    /// Agent is asking the user a question. Agent blocks until response.
    AskUser {
        question: String,
        options: Vec<String>,
        response_tx: oneshot::Sender<String>,
    },
    /// Checkpoint pause after N turns. Agent blocks until response.
    Checkpoint {
        turns: u32,
        summary: String,
        response_tx: oneshot::Sender<bool>,
    },

    // ── Sub-agents ───────────────────────────────────────
    /// Sub-agent execution has started with these tasks.
    SubAgentStart { tasks: Vec<String> },
    /// A sub-agent's status has changed.
    SubAgentUpdate { index: usize, status: SubAgentStatus },
    /// All sub-agents have completed.
    SubAgentDone,

    // ── Thinking ─────────────────────────────────────────
    /// Agent used the `think` tool — incremental chunk.
    ThinkingDelta(String),
    /// Agent's think tool completed.
    ThinkingEnd { duration_ms: u64, summary: Option<String> },
    /// Agent used the `think` tool (legacy single-shot, kept for backward compat).
    Thought(String),
    /// Agent used the `reflect` tool.
    Reflect {
        observation: String,
        assessment: String,
    },

    // ── Planning ──────────────────────────────────────────
    /// Agent declared an execution plan.
    PlanStart { steps: Vec<PlanStep> },
    /// A plan step's status changed.
    PlanStepUpdate { index: usize, status: PlanStepStatus, detail: Option<String> },
    /// Plan completed (all steps done/skipped/failed).
    PlanComplete,

    // ── Artifacts ───────────────────────────────────────
    /// Agent produced a file artifact (code, document, HTML, SVG, etc.).
    Artifact {
        id: String,
        artifact_type: ArtifactType,
        title: String,
        content: String,
        language: Option<String>,
        version: u32,
    },

    // ── Browser ───────────────────────────────────────────
    /// Intermediate browser screenshot (not tied to a tool result).
    BrowserScreenshot { path: String },
    /// Browser encountered a login/CAPTCHA page — needs user input.
    BrowserHandoff {
        screenshot_path: String,
        url: String,
        fields: Vec<FormField>,
        response_tx: oneshot::Sender<String>,
    },

    // ── Sandbox ──────────────────────────────────────────
    /// Sandbox execution produced output files.
    SandboxOutput {
        files: Vec<SandboxFile>,
        stdout: String,
        stderr: String,
        exit_code: i32,
    },

    // ── Session info ─────────────────────────────────────
    /// End-of-turn statistics.
    TurnSummary {
        tokens_sent: u64,
        tokens_recv: u64,
        cache_read: u64,
        tool_uses: u32,
        duration_secs: f64,
        cost: f64,
    },
    /// A bandit-driven action was taken (auto-skill, probe, etc.).
    BanditAction { action: String, confidence: f64 },
    /// Update context window usage percentage.
    ContextUpdate { context_pct: f64 },
    /// An error message to display.
    Error(String),
    /// An informational message to display.
    Info(String),
}

/// Status of a sub-agent task.
#[derive(Debug)]
#[allow(dead_code)]
pub enum SubAgentStatus {
    Running,
    Done {
        tool_uses: usize,
        tokens: u64,
        duration_ms: u128,
    },
    Error(String),
}

/// A step in the agent's execution plan.
#[derive(Debug, Clone)]
pub struct PlanStep {
    pub title: String,
    pub description: Option<String>,
}

/// Type of artifact produced by the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactType {
    Code,
    Document,
    Html,
    Svg,
    Diagram,
}

impl ArtifactType {
    /// Detect artifact type from file extension.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext {
            "html" | "htm" => Some(Self::Html),
            "md" | "mdx" => Some(Self::Document),
            "svg" => Some(Self::Svg),
            "mmd" | "mermaid" => Some(Self::Diagram),
            "py" | "rs" | "ts" | "tsx" | "js" | "jsx" | "go" | "java" | "c" | "cpp"
            | "h" | "rb" | "php" | "swift" | "kt" | "sh" | "bash" | "zsh" | "sql"
            | "css" | "scss" | "yaml" | "yml" | "toml" | "json" | "xml" | "lua"
            | "r" | "jl" | "zig" | "cs" | "dart" | "vue" | "svelte" => Some(Self::Code),
            _ => None,
        }
    }

    /// Infer the language name for syntax highlighting from extension.
    pub fn language_from_extension(ext: &str) -> Option<String> {
        let lang = match ext {
            "py" => "python",
            "rs" => "rust",
            "ts" | "tsx" => "typescript",
            "js" | "jsx" => "javascript",
            "go" => "go",
            "java" => "java",
            "c" | "h" => "c",
            "cpp" => "cpp",
            "rb" => "ruby",
            "php" => "php",
            "swift" => "swift",
            "kt" => "kotlin",
            "sh" | "bash" | "zsh" => "bash",
            "sql" => "sql",
            "css" | "scss" => "css",
            "html" | "htm" => "html",
            "md" | "mdx" => "markdown",
            "yaml" | "yml" => "yaml",
            "toml" => "toml",
            "json" => "json",
            "xml" | "svg" => "xml",
            "lua" => "lua",
            "r" => "r",
            "jl" => "julia",
            "zig" => "zig",
            "cs" => "csharp",
            "dart" => "dart",
            "vue" => "vue",
            "svelte" => "svelte",
            _ => return None,
        };
        Some(lang.to_string())
    }
}

/// A form field for browser handoff (login/CAPTCHA).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FormField {
    pub name: String,
    pub field_type: String,
    pub label: String,
}

/// A file produced by sandbox execution.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SandboxFile {
    pub path: String,
    pub file_type: String,
    pub size_bytes: u64,
}

/// Status of a plan step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanStepStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
    Skipped,
}
