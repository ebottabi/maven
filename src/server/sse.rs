use crate::events::{ArtifactType, UiEvent, PlanStepStatus, FormField, SandboxFile};
use serde::{Deserialize, Serialize};

/// Wire-format plan step for SSE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStepPayload {
    pub title: String,
    pub description: Option<String>,
}

/// SSE event payload sent to web clients.
/// Each variant maps to an `event:` type in the SSE stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", content = "data")]
pub enum SsePayload {
    #[serde(rename = "stream_start")]
    StreamStart,

    #[serde(rename = "text_delta")]
    TextDelta { text: String },

    #[serde(rename = "stream_end")]
    StreamEnd { had_text: bool },

    #[serde(rename = "tool_start")]
    ToolStart { name: String, args: String },

    #[serde(rename = "tool_result")]
    ToolResult {
        name: String,
        output: String,
        duration_ms: u128,
        is_error: bool,
    },

    #[serde(rename = "tool_blocked")]
    ToolBlocked { name: String, reason: String },

    #[serde(rename = "bash_confirm")]
    BashConfirm { command: String, confirm_id: String },

    #[serde(rename = "ask_user")]
    AskUser {
        question: String,
        options: Vec<String>,
        confirm_id: String,
    },

    #[serde(rename = "checkpoint")]
    Checkpoint {
        turns: u32,
        summary: String,
        confirm_id: String,
    },

    #[serde(rename = "sub_agent_start")]
    SubAgentStart { tasks: Vec<String> },

    #[serde(rename = "sub_agent_update")]
    SubAgentUpdate { index: usize, status: String },

    #[serde(rename = "sub_agent_done")]
    SubAgentDone,

    #[serde(rename = "thinking_delta")]
    ThinkingDelta { text: String },

    #[serde(rename = "thinking_end")]
    ThinkingEnd { duration_ms: u64, summary: Option<String> },

    #[serde(rename = "thought")]
    Thought { text: String },

    #[serde(rename = "reflect")]
    Reflect {
        observation: String,
        assessment: String,
    },

    #[serde(rename = "plan_start")]
    PlanStart { steps: Vec<PlanStepPayload> },

    #[serde(rename = "plan_step_update")]
    PlanStepUpdate { index: usize, status: String, detail: Option<String> },

    #[serde(rename = "plan_complete")]
    PlanComplete,

    #[serde(rename = "artifact")]
    Artifact {
        id: String,
        artifact_type: String,
        title: String,
        content: String,
        language: Option<String>,
        version: u32,
    },

    #[serde(rename = "browser_screenshot")]
    BrowserScreenshot { path: String },

    #[serde(rename = "browser_handoff")]
    BrowserHandoff {
        screenshot_path: String,
        url: String,
        fields: Vec<FormField>,
        confirm_id: String,
    },

    #[serde(rename = "sandbox_output")]
    SandboxOutput {
        files: Vec<SandboxFile>,
        stdout: String,
        stderr: String,
        exit_code: i32,
    },

    #[serde(rename = "turn_summary")]
    TurnSummary {
        tokens_sent: u64,
        tokens_recv: u64,
        cache_read: u64,
        tool_uses: u32,
        duration_secs: f64,
        cost: f64,
    },

    #[serde(rename = "bandit_action")]
    BanditAction { action: String, confidence: f64 },

    #[serde(rename = "context_update")]
    ContextUpdate { context_pct: f64 },

    #[serde(rename = "error")]
    Error { message: String },

    #[serde(rename = "info")]
    Info { message: String },

    #[serde(rename = "done")]
    Done,
}

/// Convert a UiEvent into an SSE payload + optional pending interactive state.
/// Returns None for events that need special handling (interactive ones store the oneshot).
pub fn ui_event_to_sse(event: UiEvent, _confirm_counter: &mut u64) -> Option<SsePayload> {
    match event {
        UiEvent::StreamStart => Some(SsePayload::StreamStart),
        UiEvent::TextDelta(text) => Some(SsePayload::TextDelta { text }),
        UiEvent::StreamEnd { had_text } => Some(SsePayload::StreamEnd { had_text }),
        UiEvent::ToolStart { name, args_summary } => {
            Some(SsePayload::ToolStart {
                name,
                args: args_summary,
            })
        }
        UiEvent::ToolResult {
            name,
            output,
            duration_ms,
            is_error,
        } => Some(SsePayload::ToolResult {
            name,
            output,
            duration_ms,
            is_error,
        }),
        UiEvent::ToolBlocked { name, reason } => {
            Some(SsePayload::ToolBlocked { name, reason })
        }
        // Interactive events are handled directly by the worker forwarder.
        UiEvent::BashConfirm { .. }
        | UiEvent::AskUser { .. }
        | UiEvent::Checkpoint { .. }
        | UiEvent::BrowserHandoff { .. } => None,
        UiEvent::BrowserScreenshot { path } => Some(SsePayload::BrowserScreenshot { path }),
        UiEvent::SandboxOutput { files, stdout, stderr, exit_code } => {
            Some(SsePayload::SandboxOutput { files, stdout, stderr, exit_code })
        }
        UiEvent::SubAgentStart { tasks } => Some(SsePayload::SubAgentStart { tasks }),
        UiEvent::SubAgentUpdate { index, status } => {
            let status_str = format!("{:?}", status);
            Some(SsePayload::SubAgentUpdate {
                index,
                status: status_str,
            })
        }
        UiEvent::SubAgentDone => Some(SsePayload::SubAgentDone),
        UiEvent::ThinkingDelta(text) => Some(SsePayload::ThinkingDelta { text }),
        UiEvent::ThinkingEnd { duration_ms, summary } => {
            Some(SsePayload::ThinkingEnd { duration_ms, summary })
        }
        UiEvent::Thought(text) => Some(SsePayload::Thought { text }),
        UiEvent::Reflect {
            observation,
            assessment,
        } => Some(SsePayload::Reflect {
            observation,
            assessment,
        }),
        UiEvent::PlanStart { steps } => {
            let payload_steps = steps.into_iter().map(|s| PlanStepPayload {
                title: s.title,
                description: s.description,
            }).collect();
            Some(SsePayload::PlanStart { steps: payload_steps })
        }
        UiEvent::PlanStepUpdate { index, status, detail } => {
            let status_str = match status {
                PlanStepStatus::Pending => "pending",
                PlanStepStatus::InProgress => "in_progress",
                PlanStepStatus::Completed => "completed",
                PlanStepStatus::Failed => "failed",
                PlanStepStatus::Skipped => "skipped",
            }.to_string();
            Some(SsePayload::PlanStepUpdate { index, status: status_str, detail })
        }
        UiEvent::PlanComplete => Some(SsePayload::PlanComplete),
        UiEvent::Artifact { id, artifact_type, title, content, language, version } => {
            let type_str = match artifact_type {
                ArtifactType::Code => "code",
                ArtifactType::Document => "document",
                ArtifactType::Html => "html",
                ArtifactType::Svg => "svg",
                ArtifactType::Diagram => "diagram",
            }.to_string();
            Some(SsePayload::Artifact { id, artifact_type: type_str, title, content, language, version })
        }
        UiEvent::TurnSummary {
            tokens_sent,
            tokens_recv,
            cache_read,
            tool_uses,
            duration_secs,
            cost,
        } => Some(SsePayload::TurnSummary {
            tokens_sent,
            tokens_recv,
            cache_read,
            tool_uses,
            duration_secs,
            cost,
        }),
        UiEvent::BanditAction { action, confidence } => {
            Some(SsePayload::BanditAction { action, confidence })
        }
        UiEvent::ContextUpdate { context_pct } => {
            Some(SsePayload::ContextUpdate { context_pct })
        }
        UiEvent::Error(message) => Some(SsePayload::Error { message }),
        UiEvent::Info(message) => Some(SsePayload::Info { message }),
    }
}

/// Format an SsePayload as an SSE text frame: `event: <type>\ndata: <json>\n\n`
#[allow(dead_code)]
pub fn format_sse(payload: &SsePayload) -> String {
    let event_name = match payload {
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

    let data = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    format!("event: {event_name}\ndata: {data}\n\n")
}
