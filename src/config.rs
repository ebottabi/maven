use crate::error::{AgentError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Returns the runtime data directory.
/// Priority: $MAVEN_RUNTIME_DIR > ~/.maven-runtime/ > compile-time fallback (dev mode)
pub fn runtime_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MAVEN_RUNTIME_DIR") {
        return PathBuf::from(dir);
    }
    if let Ok(home) = std::env::var("HOME") {
        let dir = PathBuf::from(home).join(".maven-runtime");
        if dir.exists() {
            return dir;
        }
    }
    // Fallback for development: use the source tree
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[derive(Debug, Clone)]
pub struct Config {
    pub openrouter_api_key: String,
    pub default_model: String,
    pub max_tokens: u64,
    /// Pause and ask user every N turns (0 = never pause)
    pub checkpoint_interval: u32,
    /// Estimated context window size for auto-compaction
    pub context_window: u64,
    pub system_prompt_path: String,
    /// Model for classification, distillation, and other meta-tasks.
    /// Defaults to default_model if UTILITY_MODEL not set in .env
    pub utility_model: String,
}

impl Config {
    /// Load config from environment variables (.env loaded by dotenvy at startup)
    pub fn from_env() -> Result<Self> {
        let api_key = std::env::var("OPENROUTER_API_KEY")
            .map_err(|_| AgentError::Config("OPENROUTER_API_KEY not set".into()))?;

        let default_model = std::env::var("DEFAULT_MODEL")
            .map_err(|_| AgentError::Config("DEFAULT_MODEL not set in .env".into()))?;

        let utility_model = std::env::var("UTILITY_MODEL")
            .unwrap_or_else(|_| default_model.clone());

        Ok(Self {
            openrouter_api_key: api_key,
            default_model,
            max_tokens: std::env::var("MAX_TOKENS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(32_768),
            checkpoint_interval: std::env::var("CHECKPOINT_INTERVAL")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(25),
            context_window: std::env::var("CONTEXT_WINDOW")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(200_000),
            system_prompt_path: std::env::var("SYSTEM_PROMPT")
                .unwrap_or_else(|_| "prompts/system.md".into()),
            utility_model,
        })
    }
}

/// User profile loaded from `<runtime_dir>/profile.json`.
/// Contains identity, preferences, and constraints that shape agent behavior.
/// All fields are optional — the agent works fine without a profile, it just
/// has less context about the user.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Profile {
    /// User's name — used in greetings and personalized responses.
    #[serde(default)]
    pub name: String,

    /// IANA timezone (e.g. "Africa/Lagos"). Used to interpret relative time
    /// references like "tomorrow morning" and to display times correctly.
    #[serde(default)]
    pub timezone: String,

    /// Locale tag (e.g. "en-NG"). Affects number formatting, date formatting,
    /// and default currency assumptions.
    #[serde(default)]
    pub locale: String,

    /// User preferences — currency, date format, communication style, etc.
    #[serde(default)]
    pub preferences: HashMap<String, String>,

    /// Operating constraints — work hours, scope (work/personal), etc.
    #[serde(default)]
    pub constraints: HashMap<String, String>,

    /// Contextual information — company, role, team, projects.
    #[serde(default)]
    pub context: HashMap<String, String>,
}

/// Tracks which external service credentials are available.
/// Used for capability-based tool filtering — only expose tools for services
/// the user has actually configured credentials for.
pub struct AuthState {
    /// Set of available capability keys: "openrouter", "clickhouse", "tavily",
    /// "google", "microsoft"
    available: HashSet<String>,
}

impl AuthState {
    /// Build AuthState by checking which API keys/credentials are configured.
    /// For Google/Microsoft, checks the encrypted vault for stored tokens.
    pub fn from_env(base: &Path) -> Self {
        let mut available = HashSet::new();

        if std::env::var("OPENROUTER_API_KEY").is_ok() {
            available.insert("openrouter".into());
        }
        if std::env::var("CLICKHOUSE_HOST").is_ok() {
            available.insert("clickhouse".into());
        }
        if std::env::var("TAVILY_API_KEY").is_ok() {
            available.insert("tavily".into());
        }
        if std::env::var("GOOGLE_CLIENT_ID").is_ok() {
            available.insert("google".into());
        }
        if std::env::var("MICROSOFT_CLIENT_ID").is_ok() {
            available.insert("microsoft".into());
        }

        // Check vault for stored OAuth tokens
        let valid_providers = crate::auth::vault::list_valid_providers(base);
        for provider in valid_providers {
            available.insert(provider.as_str().to_string());
        }

        Self { available }
    }

    /// Check if a specific capability key is available.
    pub fn has_key(&self, key: &str) -> bool {
        self.available.contains(key)
    }

    /// Whether Google services (Gmail, Calendar, Drive, Contacts, Tasks) are available.
    pub fn has_google(&self) -> bool {
        self.available.contains("google")
    }

    /// Whether Microsoft services (Outlook, Calendar, OneDrive, To Do) are available.
    pub fn has_microsoft(&self) -> bool {
        self.available.contains("microsoft")
    }
}

impl Profile {
    /// Load from `<base>/profile.json`. Returns None if file is missing.
    /// Returns default Profile (empty fields) if file exists but is malformed,
    /// so the agent never crashes on a bad profile.
    pub fn load(base: &Path) -> Option<Self> {
        let path = base.join("profile.json");
        let content = std::fs::read_to_string(&path).ok()?;
        Some(serde_json::from_str(&content).unwrap_or_default())
    }

    /// Generate a section for system prompt injection.
    /// Returns empty string if the profile has no useful content.
    pub fn to_prompt_section(&self) -> String {
        if self.name.is_empty() && self.timezone.is_empty() && self.context.is_empty() {
            return String::new();
        }

        let mut lines = Vec::new();
        lines.push("## User Profile".to_string());

        if !self.name.is_empty() {
            lines.push(format!("- **Name:** {}", self.name));
        }
        if !self.timezone.is_empty() {
            lines.push(format!("- **Timezone:** {}", self.timezone));
        }
        if !self.locale.is_empty() {
            lines.push(format!("- **Locale:** {}", self.locale));
        }

        if !self.preferences.is_empty() {
            lines.push(String::new());
            lines.push("**Preferences:**".to_string());
            for (key, value) in &self.preferences {
                lines.push(format!("- {}: {}", key, value));
            }
        }

        if !self.constraints.is_empty() {
            lines.push(String::new());
            lines.push("**Constraints:**".to_string());
            for (key, value) in &self.constraints {
                lines.push(format!("- {}: {}", key, value));
            }
        }

        if !self.context.is_empty() {
            lines.push(String::new());
            lines.push("**Context:**".to_string());
            for (key, value) in &self.context {
                lines.push(format!("- {}: {}", key, value));
            }
        }

        lines.join("\n")
    }
}
