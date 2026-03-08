use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Message {
    System(SystemMsg),
    User(UserMsg),
    Assistant(AssistantMsg),
    Tool(ToolMsg),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemMsg {
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserMsg {
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssistantMsg {
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default)]
    pub usage: TokenUsage,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolMsg {
    pub tool_call_id: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

impl Message {
    pub fn system(content: &str) -> Self {
        Message::System(SystemMsg {
            content: content.to_string(),
        })
    }

    pub fn user(content: &str) -> Self {
        Message::User(UserMsg {
            content: content.to_string(),
        })
    }

    pub fn tool_result(tool_call_id: &str, content: &str) -> Self {
        Message::Tool(ToolMsg {
            tool_call_id: tool_call_id.to_string(),
            content: content.to_string(),
        })
    }
}
