//! Docker-based code sandbox for safe execution of user-requested scripts.
//!
//! Provides isolated execution environments using Docker containers.
//! Supports Python, Node.js, and shell scripts with timeout enforcement.
//!
//! Configuration:
//! - `SANDBOX_ENABLED` — enable/disable sandbox (default: false)
//! - `SANDBOX_IMAGE` — Docker image to use (default: "maven-sandbox")
//! - `SANDBOX_TIMEOUT` — max execution time in seconds (default: 30)

use crate::error::{AgentError, Result};
use std::path::PathBuf;
use std::time::Duration;

/// Result of a sandbox execution.
#[derive(Debug, Clone)]
pub struct SandboxResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub duration_ms: u128,
    /// Files created or modified during execution (relative to workspace).
    pub output_files: Vec<String>,
}

/// Sandbox trait — abstraction for code execution environments.
#[async_trait::async_trait]
pub trait Sandbox: Send + Sync {
    /// Execute code in the sandbox.
    async fn exec(&self, lang: &str, code: &str, timeout: Duration) -> Result<SandboxResult>;

    /// Read a file from the sandbox workspace.
    #[allow(dead_code)]
    async fn read_file(&self, path: &str) -> Result<Vec<u8>>;

    /// List files in a directory within the sandbox workspace.
    async fn list_files(&self, dir: &str) -> Result<Vec<String>>;
}

/// Docker-based sandbox implementation.
pub struct DockerSandbox {
    image: String,
    timeout: Duration,
    workspace: PathBuf,
}

impl DockerSandbox {
    /// Create a new Docker sandbox for a conversation.
    pub fn new(conv_id: &str) -> Self {
        let image = std::env::var("SANDBOX_IMAGE")
            .unwrap_or_else(|_| "maven-sandbox".to_string());
        let timeout_secs: u64 = std::env::var("SANDBOX_TIMEOUT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);
        let runtime_dir = crate::config::runtime_dir();
        let workspace = runtime_dir.join("output").join("sandbox").join(conv_id);

        // Ensure workspace directory exists
        let _ = std::fs::create_dir_all(&workspace);

        Self {
            image,
            timeout: Duration::from_secs(timeout_secs),
            workspace,
        }
    }

    /// Check if sandbox is enabled via environment variable.
    pub fn is_enabled() -> bool {
        std::env::var("SANDBOX_ENABLED")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false)
    }

    /// Get the workspace path for this sandbox.
    #[allow(dead_code)]
    pub fn workspace_path(&self) -> &PathBuf {
        &self.workspace
    }

    /// Detect language from file extension or explicit lang parameter.
    fn detect_runner(lang: &str) -> (&'static str, &'static str) {
        match lang.to_lowercase().as_str() {
            "python" | "py" => ("python3", "script.py"),
            "javascript" | "js" | "node" => ("node", "script.js"),
            "typescript" | "ts" => ("npx tsx", "script.ts"),
            "bash" | "sh" | "shell" => ("bash", "script.sh"),
            "ruby" | "rb" => ("ruby", "script.rb"),
            _ => ("bash", "script.sh"),
        }
    }
}

#[async_trait::async_trait]
impl Sandbox for DockerSandbox {
    async fn exec(&self, lang: &str, code: &str, timeout: Duration) -> Result<SandboxResult> {
        let start = std::time::Instant::now();
        let (runner, filename) = Self::detect_runner(lang);
        let timeout = if timeout.as_secs() > 0 { timeout } else { self.timeout };

        // Write the script to the workspace
        let script_path = self.workspace.join(filename);
        tokio::fs::write(&script_path, code).await.map_err(|e| AgentError::Tool {
            tool: "sandbox".into(),
            message: format!("Failed to write script: {e}"),
        })?;

        // List files before execution to detect new outputs
        let files_before: std::collections::HashSet<String> = self.list_files(".")
            .await
            .unwrap_or_default()
            .into_iter()
            .collect();

        // Run Docker container
        let output = tokio::process::Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network=none",
                &format!("--memory=512m"),
                &format!("--cpus=1"),
                &format!("--stop-timeout={}", timeout.as_secs()),
                "-v",
                &format!("{}:/workspace", self.workspace.display()),
                "-w",
                "/workspace",
                &self.image,
                "bash",
                "-c",
                &format!("timeout {} {} {}", timeout.as_secs(), runner, filename),
            ])
            .output()
            .await
            .map_err(|e| AgentError::Tool {
                tool: "sandbox".into(),
                message: format!("Failed to run Docker: {e}. Is Docker installed and running?"),
            })?;

        let duration_ms = start.elapsed().as_millis();

        // List files after execution to detect new outputs
        let files_after = self.list_files(".")
            .await
            .unwrap_or_default();
        let output_files: Vec<String> = files_after
            .into_iter()
            .filter(|f| !files_before.contains(f) && f != filename)
            .collect();

        // Clean up the script file
        let _ = tokio::fs::remove_file(&script_path).await;

        Ok(SandboxResult {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            exit_code: output.status.code().unwrap_or(-1),
            duration_ms,
            output_files,
        })
    }

    async fn read_file(&self, path: &str) -> Result<Vec<u8>> {
        let full_path = self.workspace.join(path);
        // Security: prevent path traversal
        if !full_path.starts_with(&self.workspace) {
            return Err(AgentError::Tool {
                tool: "sandbox".into(),
                message: "Path traversal not allowed".into(),
            });
        }
        tokio::fs::read(&full_path).await.map_err(|e| AgentError::Tool {
            tool: "sandbox".into(),
            message: format!("Failed to read file: {e}"),
        })
    }

    async fn list_files(&self, dir: &str) -> Result<Vec<String>> {
        let full_path = self.workspace.join(dir);
        if !full_path.starts_with(&self.workspace) {
            return Err(AgentError::Tool {
                tool: "sandbox".into(),
                message: "Path traversal not allowed".into(),
            });
        }

        let mut files = Vec::new();
        let mut entries = match tokio::fs::read_dir(&full_path).await {
            Ok(e) => e,
            Err(_) => return Ok(files),
        };

        while let Ok(Some(entry)) = entries.next_entry().await {
            if let Ok(name) = entry.file_name().into_string() {
                if entry.file_type().await.map(|t| t.is_file()).unwrap_or(false) {
                    files.push(name);
                }
            }
        }

        Ok(files)
    }
}

/// Execute code in the sandbox. This is the tool-facing function called from mod.rs.
pub async fn execute(arguments: &str) -> Result<String> {
    if !DockerSandbox::is_enabled() {
        return Err(AgentError::Tool {
            tool: "sandbox_exec".into(),
            message: "Sandbox is not enabled. Set SANDBOX_ENABLED=true to enable Docker sandboxing.".into(),
        });
    }

    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let lang = args["language"].as_str().unwrap_or("python");
    let code = args["code"].as_str().unwrap_or_default();
    let conv_id = args["conversation_id"].as_str().unwrap_or("default");
    let timeout_secs: u64 = args["timeout"].as_u64().unwrap_or(30);

    if code.is_empty() {
        return Err(AgentError::Tool {
            tool: "sandbox_exec".into(),
            message: "No code provided".into(),
        });
    }

    let sandbox = DockerSandbox::new(conv_id);
    let result = sandbox.exec(lang, code, Duration::from_secs(timeout_secs)).await?;

    let mut output = String::new();

    if !result.stdout.is_empty() {
        output.push_str(&format!("--- stdout ---\n{}\n", result.stdout.trim()));
    }
    if !result.stderr.is_empty() {
        output.push_str(&format!("--- stderr ---\n{}\n", result.stderr.trim()));
    }

    output.push_str(&format!(
        "\nExit code: {} | Duration: {}ms",
        result.exit_code, result.duration_ms
    ));

    if !result.output_files.is_empty() {
        output.push_str(&format!(
            "\nOutput files: {}",
            result.output_files.join(", ")
        ));
        // Report paths relative to the served files directory
        for file in &result.output_files {
            output.push_str(&format!(
                "\nFile: output/sandbox/{}/{}",
                conv_id, file
            ));
        }
    }

    Ok(output)
}
