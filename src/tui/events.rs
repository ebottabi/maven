//! Event types for communication between the agent loop and the TUI.
//!
//! Two channels bridge these layers:
//! - `UiEvent`: agent -> TUI (rendering updates)
//! - `UserAction`: TUI -> agent (user input)

use tokio::sync::{mpsc, oneshot};

/// Events sent FROM the agent loop TO the TUI for rendering.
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

    // ── Sub-agents ───────────────────────────────────────
    /// Sub-agent execution has started with these tasks.
    SubAgentStart { tasks: Vec<String> },
    /// A sub-agent's status has changed.
    SubAgentUpdate { index: usize, status: SubAgentStatus },
    /// All sub-agents have completed.
    SubAgentDone,

    // ── Thinking ─────────────────────────────────────────
    /// Agent used the `think` tool.
    Thought(String),
    /// Agent used the `reflect` tool.
    Reflect {
        observation: String,
        assessment: String,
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
    /// An error message to display.
    Error(String),
    /// An informational message to display.
    Info(String),
}

/// Status of a sub-agent task.
pub enum SubAgentStatus {
    Running,
    Done {
        tool_uses: usize,
        tokens: u64,
        duration_ms: u128,
    },
    Error(String),
}

/// Events sent FROM the TUI TO the agent loop (user actions).
pub enum UserAction {
    /// User submitted a prompt (pressed Enter).
    Submit(String),
    /// User pressed Ctrl+C (cancel current operation).
    Cancel,
    /// User entered a slash command (/help, /clear, /compact, etc.).
    Command(String),
    /// User wants to quit (/quit or Ctrl+D).
    Quit,
}

/// Channel pair for agent <-> TUI communication.
pub struct UiChannels {
    /// Agent sends UI events through this.
    pub ui_tx: mpsc::UnboundedSender<UiEvent>,
    /// TUI receives UI events from this.
    pub ui_rx: mpsc::UnboundedReceiver<UiEvent>,
    /// TUI sends user actions through this.
    pub action_tx: mpsc::UnboundedSender<UserAction>,
    /// Agent receives user actions from this.
    pub action_rx: mpsc::UnboundedReceiver<UserAction>,
}

impl UiChannels {
    /// Create a new pair of channels for agent <-> TUI communication.
    pub fn new() -> Self {
        let (ui_tx, ui_rx) = mpsc::unbounded_channel();
        let (action_tx, action_rx) = mpsc::unbounded_channel();
        Self {
            ui_tx,
            ui_rx,
            action_tx,
            action_rx,
        }
    }

    /// Split into agent-side and TUI-side halves.
    pub fn split(self) -> (AgentSide, TuiSide) {
        (
            AgentSide {
                ui_tx: self.ui_tx,
                action_rx: self.action_rx,
            },
            TuiSide {
                ui_rx: self.ui_rx,
                action_tx: self.action_tx,
            },
        )
    }
}

/// The agent's half of the channel pair.
pub struct AgentSide {
    /// Send UI events to the TUI.
    pub ui_tx: mpsc::UnboundedSender<UiEvent>,
    /// Receive user actions from the TUI.
    pub action_rx: mpsc::UnboundedReceiver<UserAction>,
}

/// The TUI's half of the channel pair.
pub struct TuiSide {
    /// Receive UI events from the agent.
    pub ui_rx: mpsc::UnboundedReceiver<UiEvent>,
    /// Send user actions to the agent.
    pub action_tx: mpsc::UnboundedSender<UserAction>,
}
