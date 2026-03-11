mod bash;
mod browser;
mod calendar;
mod file_gen;
mod clickhouse;
mod code_edit;
mod contacts;
mod currency;
mod document;
mod email;
mod files;
mod git;
mod glob_tool;
mod grep;
mod http;
mod maps;
mod memory;
mod notification;
pub mod probe;
mod reasoning;
pub(crate) mod sandbox;
mod skill;
mod tasks;
mod weather;
mod web;

use crate::error::Result;
use crate::types::ToolDef;

/// Concurrency category for a tool — determines how it can be scheduled
/// relative to other concurrent tool calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCategory {
    /// Safe to run in parallel with other ReadOnly tools (no side effects).
    ReadOnly,
    /// Mutates state — must run sequentially (file writes, bash, git, etc.).
    StateMutating,
    /// Blocks on user input — only one at a time, pauses the agent loop.
    Interactive,
}

/// Classify a tool by its concurrency category.
pub fn tool_category(name: &str) -> ToolCategory {
    match name {
        // Interactive — block on user input
        "ask_user" => ToolCategory::Interactive,

        // Read-only — safe to parallelize
        "read_file" | "list_files" | "grep_search" | "glob_search"
        | "clickhouse_query" | "schema_discover"
        | "web_search" | "web_fetch" | "http_request"
        | "think" | "reflect" | "load_skill"
        | "memory_search" | "memory_entities"
        | "email_read" | "calendar_read" | "contacts_lookup"
        | "task_list" | "document_read"
        | "maps_search" | "maps_directions"
        | "weather_forecast" | "currency_convert"
        | "goal_list" | "tool_list_synthesized"
        | "browser_open" | "browser_action" => ToolCategory::ReadOnly,

        // State-mutating — run sequentially
        "bash" | "write_file" | "code_edit" | "git"
        | "memory_store" | "email_send" | "calendar_write"
        | "task_create" | "notification_send"
        | "code_execute" | "file_generate"
        | "goal_create" | "goal_update"
        | "propose_action" | "tool_synthesize"
        | "spawn_agent" => ToolCategory::StateMutating,

        // Unknown tools default to state-mutating for safety
        _ => ToolCategory::StateMutating,
    }
}

/// Execute a tool call by name. Some tools are async (HTTP-based).
/// Note: `think`, `reflect`, `ask_user`, and `spawn_agent` are handled specially in agent.rs
pub async fn execute(name: &str, arguments: &str) -> Result<String> {
    let start = std::time::Instant::now();
    let args_preview = if arguments.len() > 200 {
        format!("{}...", &arguments[..197])
    } else {
        arguments.to_string()
    };
    tracing::debug!(tool = name, args = %args_preview, "Tool dispatch: executing");

    let result = match name {
        "bash" => bash::execute(arguments),
        "read_file" => files::read(arguments),
        "write_file" => files::write(arguments),
        "list_files" => files::list(arguments),
        "code_edit" => code_edit::execute(arguments),
        "grep_search" => grep::search(arguments),
        "glob_search" => glob_tool::search(arguments),
        "git" => git::execute(arguments),
        "http_request" => http::request(arguments).await,
        "clickhouse_query" => clickhouse::query(arguments).await,
        "schema_discover" => clickhouse::schema_discover(arguments).await,
        "web_search" => web::search(arguments).await,
        "web_fetch" => web::fetch(arguments).await,
        "load_skill" => skill::load(arguments),
        "think" => reasoning::think(arguments),
        "reflect" => reasoning::reflect(arguments),
        "ask_user" => Ok("(ask_user should be handled in agent loop)".into()),
        "memory_store" => memory::store(arguments),
        "memory_search" => memory::search(arguments),
        "memory_entities" => memory::entities(arguments),
        "email_read" => email::read(arguments).await,
        "email_send" => email::send(arguments).await,
        "calendar_read" => calendar::read(arguments).await,
        "calendar_write" => calendar::write(arguments).await,
        "contacts_lookup" => contacts::lookup(arguments).await,
        "task_list" => tasks::list(arguments).await,
        "task_create" => tasks::create(arguments).await,
        "document_read" => document::read(arguments).await,
        "maps_search" => maps::search(arguments).await,
        "maps_directions" => maps::directions(arguments).await,
        "weather_forecast" => weather::forecast(arguments).await,
        "currency_convert" => currency::convert(arguments).await,
        "notification_send" => notification::send(arguments).await,
        "code_execute" => sandbox::execute(arguments).await,
        "goal_create" => crate::goals::create(arguments),
        "goal_update" => crate::goals::update(arguments),
        "goal_list" => crate::goals::list(arguments),
        "propose_action" => crate::approval::propose(arguments),
        "browser_open" => browser::open(arguments).await,
        "browser_action" => browser::action(arguments).await,
        "file_generate" => file_gen::generate(arguments).await,
        "tool_synthesize" => crate::learning::synthesis::propose_tool(arguments),
        "tool_list_synthesized" => crate::learning::synthesis::list_synthesized(arguments),
        _ => {
            tracing::debug!(tool = name, "Tool dispatch: unknown tool, checking synthesized");
            let base = crate::config::runtime_dir();
            let approved = crate::learning::synthesis::load_approved_tools(&base);
            if approved.iter().any(|t| t.name == name) {
                tracing::debug!(tool = name, "Tool dispatch: executing synthesized tool");
                crate::learning::synthesis::execute_synth_tool(&base, name, arguments).await
            } else {
                tracing::warn!(tool = name, "Tool dispatch: unknown tool");
                Ok(format!("Unknown tool: {name}"))
            }
        }
    };

    let elapsed_ms = start.elapsed().as_millis();
    match &result {
        Ok(output) => {
            tracing::debug!(
                tool = name,
                elapsed_ms,
                output_len = output.len(),
                "Tool dispatch: success"
            );
        }
        Err(e) => {
            tracing::warn!(
                tool = name,
                elapsed_ms,
                error = %e,
                "Tool dispatch: error"
            );
        }
    }

    result
}

/// Resolve a skill name to its file path (searches flat + subdirectories).
pub fn resolve_skill_path(name: &str) -> Option<std::path::PathBuf> {
    skill::resolve_skill_path(name)
}

/// List all available skill names across all subdirectories.
pub fn list_available_skills() -> Vec<String> {
    skill::list_available()
}

/// Run a test query with LIMIT 10 against ClickHouse.
/// Returns Ok((row_count, duration_ms)) on success, Err(message) on failure.
pub async fn clickhouse_test_query(sql: &str) -> std::result::Result<(usize, u128), String> {
    clickhouse::test_query(sql).await
}

/// Return tool definitions for sub-agents (no ask_user, no spawn_agent)
pub fn sub_agent_definitions() -> Vec<ToolDef> {
    definitions()
        .into_iter()
        .filter(|t| t.name != "ask_user" && t.name != "spawn_agent")
        .collect()
}

/// Return all tool definitions for the LLM
pub fn definitions() -> Vec<ToolDef> {
    let mut defs = vec![
        ToolDef {
            name: "clickhouse_query".into(),
            description: "Execute a read-only SQL query against the ClickHouse database (brails). Returns results as CSV. Only SELECT queries allowed. LIMIT is auto-injected if missing (default 10000). Use this instead of bash+curl for all database queries.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "sql": {
                        "type": "string",
                        "description": "The SQL SELECT query to execute"
                    },
                    "format": {
                        "type": "string",
                        "enum": ["CSVWithNames", "Pretty", "JSON"],
                        "description": "Output format. Default: CSVWithNames"
                    }
                },
                "required": ["sql"]
            }),
        },
        ToolDef {
            name: "schema_discover".into(),
            description: "Discover and cache table schemas from ClickHouse. Returns column names, types, and comments. Results are cached to disk so repeated calls are fast. Use this before writing queries against unfamiliar tables.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "table": {
                        "type": "string",
                        "description": "Table name to discover. Use '*' or omit to list all tables."
                    }
                },
                "required": []
            }),
        },
        ToolDef {
            name: "bash".into(),
            description: "Execute a bash command and return stdout/stderr. Use for system commands, file processing, and tools not available as native functions.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "The bash command to execute"
                    }
                },
                "required": ["command"]
            }),
        },
        ToolDef {
            name: "read_file".into(),
            description: "Read the contents of a file.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the file (absolute or relative to runtime/)"
                    }
                },
                "required": ["path"]
            }),
        },
        ToolDef {
            name: "write_file".into(),
            description: "Write content to a file. Creates parent directories if needed. Use output/ for intermediate data, reports/ for final reports.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the file"
                    },
                    "content": {
                        "type": "string",
                        "description": "Content to write"
                    }
                },
                "required": ["path", "content"]
            }),
        },
        ToolDef {
            name: "list_files".into(),
            description: "List files and directories at a path.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Directory path to list"
                    }
                },
                "required": ["path"]
            }),
        },
        ToolDef {
            name: "code_edit".into(),
            description: "Apply a targeted edit to a file by replacing exact text. Safer than write_file for modifications — only changes what you specify. Fails if old_text is not found or appears multiple times (unless replace_all is true).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the file to edit"
                    },
                    "old_text": {
                        "type": "string",
                        "description": "Exact text to find in the file (must be unique unless replace_all is true)"
                    },
                    "new_text": {
                        "type": "string",
                        "description": "Text to replace old_text with"
                    },
                    "replace_all": {
                        "type": "boolean",
                        "description": "Replace all occurrences of old_text (default: false)"
                    }
                },
                "required": ["path", "old_text", "new_text"]
            }),
        },
        ToolDef {
            name: "grep_search".into(),
            description: "Search file contents for a pattern (text or regex). Returns matching lines with file paths and line numbers. Skips binary files, hidden directories, node_modules, and target/.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "Text or regex pattern to search for"
                    },
                    "path": {
                        "type": "string",
                        "description": "Directory to search in (default: current directory)"
                    },
                    "file_glob": {
                        "type": "string",
                        "description": "Optional file pattern filter (e.g. '*.rs', '*.py', '*.ts')"
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Maximum matches to return (default: 50)"
                    }
                },
                "required": ["pattern"]
            }),
        },
        ToolDef {
            name: "glob_search".into(),
            description: "Find files matching a glob pattern. Use to discover project structure, find files by extension, or locate specific files. Returns up to 100 results.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "Glob pattern (e.g. '**/*.rs', 'src/**/*.py', '*.json')"
                    },
                    "path": {
                        "type": "string",
                        "description": "Root directory to search from (default: current directory)"
                    }
                },
                "required": ["pattern"]
            }),
        },
        ToolDef {
            name: "git".into(),
            description: "Run git commands safely. Common: status, diff, log, branch, show, blame, stash. Destructive operations (push --force, reset --hard, clean -f, branch -D) are blocked — use bash with user confirmation for those.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "Git subcommand and arguments (e.g. 'status', 'log --oneline -20', 'diff HEAD~1', 'branch -a')"
                    }
                },
                "required": ["command"]
            }),
        },
        ToolDef {
            name: "http_request".into(),
            description: "Make an HTTP request. Use for API calls, webhook testing, health checks, fetching structured data. Returns status code, key headers, and response body. 30-second timeout. Body truncated at 10KB.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "method": {
                        "type": "string",
                        "enum": ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD"],
                        "description": "HTTP method (default: GET)"
                    },
                    "url": {
                        "type": "string",
                        "description": "URL to request"
                    },
                    "headers": {
                        "type": "object",
                        "description": "Optional HTTP headers as key-value pairs"
                    },
                    "body": {
                        "type": "string",
                        "description": "Optional request body"
                    }
                },
                "required": ["url"]
            }),
        },
        ToolDef {
            name: "web_search".into(),
            description: "Search the web for information. Returns titles, URLs, and snippets. Use for market data, benchmarks, FX rates, competitor info, regulatory news.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query"
                    },
                    "num_results": {
                        "type": "integer",
                        "description": "Number of results (default 5, max 10)"
                    }
                },
                "required": ["query"]
            }),
        },
        ToolDef {
            name: "load_skill".into(),
            description: "Load detailed execution instructions for a specialist skill. Call this before executing tasks that match a skill's domain. The skill contains step-by-step methodology, validation criteria, and output format.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "skill": {
                        "type": "string",
                        "description": "Skill name from the catalog (e.g. 'analyze', 'forecast', 'cohort')"
                    },
                    "reason": {
                        "type": "string",
                        "description": "Brief reason why this skill is needed for the current task"
                    }
                },
                "required": ["skill"]
            }),
        },
        ToolDef {
            name: "think".into(),
            description: "Internal reasoning scratchpad. Use this to plan your approach, decompose complex requests, or reason step-by-step before acting. Your thought is returned to you as context. No side effects.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "thought": {
                        "type": "string",
                        "description": "Your internal reasoning, plan, or analysis"
                    }
                },
                "required": ["thought"]
            }),
        },
        ToolDef {
            name: "reflect".into(),
            description: "Self-evaluation checkpoint. Use after getting results to assess whether they make sense before presenting to the user. If assessment is 'adjust', modify your approach and retry.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "observation": {
                        "type": "string",
                        "description": "What you observed in the results"
                    },
                    "assessment": {
                        "type": "string",
                        "enum": ["continue", "adjust", "escalate"],
                        "description": "'continue' if results look correct, 'adjust' if you need to retry with a different approach, 'escalate' if you need to ask the user"
                    }
                },
                "required": ["observation"]
            }),
        },
        ToolDef {
            name: "ask_user".into(),
            description: "Ask the user a clarifying question and wait for their response. Use when the request is ambiguous, you need to choose between multiple valid interpretations, or you need approval before a significant action. Do NOT use for rhetorical questions.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "question": {
                        "type": "string",
                        "description": "The question to ask the user"
                    },
                    "options": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Optional: specific options for the user to choose from"
                    }
                },
                "required": ["question"]
            }),
        },
        ToolDef {
            name: "spawn_agent".into(),
            description: "Spawn a sub-agent to handle a task in its own context. The sub-agent has the same tools (except ask_user and spawn_agent). Use for: parallel data gathering, deep research, isolated analysis, report sections. The sub-agent runs to completion and returns its result as text.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "task": {
                        "type": "string",
                        "description": "Clear description of what the sub-agent should accomplish"
                    },
                    "context": {
                        "type": "string",
                        "description": "Optional context data: CSV results, previous findings, schema info"
                    }
                },
                "required": ["task"]
            }),
        },
        ToolDef {
            name: "memory_store".into(),
            description: "Save information to persistent memory. Use for facts, user preferences, entity details, and relationships. Duplicate detection prevents redundant entries — if a very similar fact already exists, it is updated instead of creating a new one. Categories: fact, preference, entity, relationship, state.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "content": {
                        "type": "string",
                        "description": "The fact or information to store"
                    },
                    "category": {
                        "type": "string",
                        "enum": ["fact", "preference", "entity", "relationship", "state"],
                        "description": "Category of information (default: fact)"
                    },
                    "source": {
                        "type": "string",
                        "enum": ["user_stated", "agent_inferred"],
                        "description": "Whether the user stated this directly or you inferred it (default: agent_inferred)"
                    },
                    "entities": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": {"type": "string"},
                                "type": {"type": "string", "description": "person, company, project, place, event, etc."},
                                "properties": {"type": "object"}
                            },
                            "required": ["name", "type"]
                        },
                        "description": "Optional entities to store alongside the fact"
                    },
                    "relationships": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "from": {"type": "string"},
                                "from_type": {"type": "string"},
                                "type": {"type": "string", "description": "Relationship label (e.g. works_at, manages, owns)"},
                                "to": {"type": "string"},
                                "to_type": {"type": "string"},
                                "properties": {"type": "object"}
                            },
                            "required": ["from", "type", "to"]
                        },
                        "description": "Optional relationships between entities"
                    }
                },
                "required": ["content"]
            }),
        },
        ToolDef {
            name: "memory_search".into(),
            description: "Search persistent memory for relevant facts. Uses semantic similarity (vector search) with keyword fallback. Results ranked by relevance × confidence × access frequency. Use to recall user preferences, past findings, entity details.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "What to search for"
                    },
                    "category": {
                        "type": "string",
                        "enum": ["fact", "preference", "entity", "relationship", "state"],
                        "description": "Optional: filter by category"
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Max results to return (default: 5)"
                    }
                },
                "required": ["query"]
            }),
        },
        ToolDef {
            name: "memory_entities".into(),
            description: "Query the entity-relationship graph. Find entities (people, companies, projects, places) and their connections. Use to explore how entities relate to each other.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "entity": {
                        "type": "string",
                        "description": "Entity name to search for (fuzzy match)"
                    },
                    "type": {
                        "type": "string",
                        "description": "Optional: filter by entity type (person, company, project, etc.)"
                    },
                    "depth": {
                        "type": "integer",
                        "description": "How many relationship hops to traverse (default: 1)"
                    }
                },
                "required": ["entity"]
            }),
        },
        ToolDef {
            name: "email_read".into(),
            description: "Read and search emails from Gmail or Outlook. Returns subject, sender, date, and snippet for each matching message. Supports Gmail search syntax (e.g. 'from:boss is:unread', 'subject:invoice after:2024/01/01'). Auto-detects Google or Microsoft based on available credentials.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query (Gmail syntax or Outlook search). Leave empty to list recent emails."
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Maximum emails to return (default: 10, max: 50)"
                    }
                },
                "required": []
            }),
        },
        ToolDef {
            name: "email_send".into(),
            description: "Send an email via Gmail or Outlook. Supports plain text and HTML body, CC recipients. Requires OAuth credentials — run /auth google or /auth microsoft first. This is a side-effect action that sends a real email.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "to": {
                        "type": "string",
                        "description": "Recipient email address (comma-separated for multiple)"
                    },
                    "subject": {
                        "type": "string",
                        "description": "Email subject line"
                    },
                    "body": {
                        "type": "string",
                        "description": "Email body (plain text or HTML)"
                    },
                    "cc": {
                        "type": "string",
                        "description": "CC recipients (comma-separated)"
                    },
                    "html": {
                        "type": "boolean",
                        "description": "Whether body is HTML (default: false, plain text)"
                    }
                },
                "required": ["to", "subject", "body"]
            }),
        },
        ToolDef {
            name: "calendar_read".into(),
            description: "List calendar events from Google Calendar or Outlook within a date range. Returns event title, time, location, description, and attendees. Defaults to next 7 days if no range specified. Auto-detects available provider.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "start": {
                        "type": "string",
                        "description": "Start of date range (ISO 8601 / RFC 3339). Default: now"
                    },
                    "end": {
                        "type": "string",
                        "description": "End of date range (ISO 8601 / RFC 3339). Default: 7 days from now"
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Maximum events to return (default: 20, max: 50)"
                    }
                },
                "required": []
            }),
        },
        ToolDef {
            name: "calendar_write".into(),
            description: "Create a new calendar event in Google Calendar or Outlook. Specify title, start/end times, optional location, description, and attendees. Times must be ISO 8601 format. This is a side-effect action that creates a real calendar event.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Event title/summary"
                    },
                    "start": {
                        "type": "string",
                        "description": "Start time (ISO 8601, e.g. '2024-03-15T09:00:00Z')"
                    },
                    "end": {
                        "type": "string",
                        "description": "End time (ISO 8601, e.g. '2024-03-15T10:00:00Z')"
                    },
                    "location": {
                        "type": "string",
                        "description": "Event location"
                    },
                    "description": {
                        "type": "string",
                        "description": "Event description/notes"
                    },
                    "attendees": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Email addresses of attendees to invite"
                    }
                },
                "required": ["title", "start", "end"]
            }),
        },
        ToolDef {
            name: "contacts_lookup".into(),
            description: "Search contacts by name, email, or phone number via Google Contacts or Microsoft People. Returns name, email addresses, phone numbers, and organization for each match. Auto-detects available provider.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Name, email, or phone to search for"
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Maximum contacts to return (default: 10, max: 50)"
                    }
                },
                "required": ["query"]
            }),
        },
        ToolDef {
            name: "task_list".into(),
            description: "List tasks from Google Tasks or Microsoft To Do. Returns task title, status (complete/incomplete), due date, and notes. Defaults to showing incomplete tasks only.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "max_results": {
                        "type": "integer",
                        "description": "Maximum tasks to return (default: 20, max: 100)"
                    },
                    "show_completed": {
                        "type": "boolean",
                        "description": "Include completed tasks (default: false)"
                    }
                },
                "required": []
            }),
        },
        ToolDef {
            name: "task_create".into(),
            description: "Create a new task in Google Tasks or Microsoft To Do. Specify title, optional notes, and optional due date. This is a side-effect action that creates a real task.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Task title"
                    },
                    "notes": {
                        "type": "string",
                        "description": "Additional notes or description"
                    },
                    "due": {
                        "type": "string",
                        "description": "Due date (ISO 8601, e.g. '2024-03-20T00:00:00Z')"
                    }
                },
                "required": ["title"]
            }),
        },
        ToolDef {
            name: "document_read".into(),
            description: "Search for and read documents from Google Drive or OneDrive. Search by name to find documents, or provide a file_id to read a specific file. Supports Google Docs (exported as text), spreadsheets (exported as CSV), PDFs, and plain text files. Content truncated at 10KB.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search for documents by name"
                    },
                    "file_id": {
                        "type": "string",
                        "description": "Specific file ID to read (from a previous search result)"
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Maximum search results (default: 5, max: 20)"
                    }
                },
                "required": []
            }),
        },
        ToolDef {
            name: "maps_search".into(),
            description: "Search for places using Google Maps. Returns place name, address, rating, open/closed status, and place ID for each result. Use for finding restaurants, hotels, attractions, businesses, or any location-based search.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "What to search for (e.g. 'restaurants near Victoria Island Lagos', 'hotels in Abuja')"
                    },
                    "location": {
                        "type": "string",
                        "description": "Optional: center point as 'lat,lng' to bias results"
                    },
                    "radius": {
                        "type": "integer",
                        "description": "Search radius in meters from location (default: 5000)"
                    }
                },
                "required": ["query"]
            }),
        },
        ToolDef {
            name: "maps_directions".into(),
            description: "Get directions between two locations via Google Maps. Returns route distance, duration, and turn-by-turn steps. Supports driving, walking, bicycling, and transit modes.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "origin": {
                        "type": "string",
                        "description": "Starting point (address, place name, or 'lat,lng')"
                    },
                    "destination": {
                        "type": "string",
                        "description": "Destination (address, place name, or 'lat,lng')"
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["driving", "walking", "bicycling", "transit"],
                        "description": "Travel mode (default: driving)"
                    }
                },
                "required": ["origin", "destination"]
            }),
        },
        ToolDef {
            name: "weather_forecast".into(),
            description: "Get current weather and 48-hour forecast for a city via OpenWeatherMap. Returns temperature, humidity, wind speed, conditions, and a forecast table. Supports metric and imperial units.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "city": {
                        "type": "string",
                        "description": "City name with optional country code (e.g. 'Lagos,NG', 'London,UK', 'New York,US')"
                    },
                    "units": {
                        "type": "string",
                        "enum": ["metric", "imperial"],
                        "description": "Temperature units: metric (Celsius) or imperial (Fahrenheit). Default: metric"
                    }
                },
                "required": ["city"]
            }),
        },
        ToolDef {
            name: "currency_convert".into(),
            description: "Convert between currencies using live exchange rates from ExchangeRate-API. Returns converted amount, exchange rate, and last update time. Supports all major and minor currency codes (USD, EUR, GBP, NGN, etc.).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "from": {
                        "type": "string",
                        "description": "Source currency code (e.g. 'USD', 'EUR', 'NGN')"
                    },
                    "to": {
                        "type": "string",
                        "description": "Target currency code (e.g. 'NGN', 'GBP', 'BTC')"
                    },
                    "amount": {
                        "type": "number",
                        "description": "Amount to convert (default: 1)"
                    }
                },
                "required": ["from", "to"]
            }),
        },
        ToolDef {
            name: "notification_send".into(),
            description: "Send a push notification to the user's phone or desktop via Ntfy.sh or Pushover. Use to alert the user when a long-running task completes, when something important happens, or when action is needed. This is a side-effect action.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "message": {
                        "type": "string",
                        "description": "Notification message body"
                    },
                    "title": {
                        "type": "string",
                        "description": "Notification title (default: 'Maven Runtime')"
                    },
                    "priority": {
                        "type": "string",
                        "enum": ["min", "low", "default", "high", "urgent"],
                        "description": "Notification priority (default: 'default')"
                    },
                    "url": {
                        "type": "string",
                        "description": "Optional URL to open when notification is tapped"
                    }
                },
                "required": ["message"]
            }),
        },
        ToolDef {
            name: "code_execute".into(),
            description: "Execute Python or JavaScript code in a sandboxed subprocess. Use for calculations, data processing, chart generation, API testing, or any computation that benefits from a real programming environment. 30-second timeout. Output truncated at 50KB. Set SANDBOX_DOCKER=true in .env for Docker isolation with no network access.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "code": {
                        "type": "string",
                        "description": "Source code to execute"
                    },
                    "language": {
                        "type": "string",
                        "enum": ["python", "javascript"],
                        "description": "Programming language (default: python)"
                    },
                    "timeout": {
                        "type": "integer",
                        "description": "Execution timeout in seconds (default: 30, max: 60)"
                    }
                },
                "required": ["code"]
            }),
        },
        ToolDef {
            name: "web_fetch".into(),
            description: "Fetch the content of a web page. Returns extracted text by default. Supports text, html, and links extraction modes. Use for reading articles, documentation, reports.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "url": {
                        "type": "string",
                        "description": "URL to fetch"
                    },
                    "extract": {
                        "type": "string",
                        "enum": ["text", "html", "links"],
                        "description": "What to extract: 'text' (default) for readable text, 'html' for raw HTML, 'links' for all hyperlinks"
                    }
                },
                "required": ["url"]
            }),
        },
        ToolDef {
            name: "goal_create".into(),
            description: "Create a persistent goal that spans multiple sessions. Goals are tracked across conversations and injected into the system prompt so you always remember ongoing objectives. Use for multi-step projects, recurring responsibilities, or anything the user wants tracked long-term.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Goal title (concise, actionable)"
                    },
                    "description": {
                        "type": "string",
                        "description": "Detailed description of what needs to be accomplished"
                    },
                    "due_date": {
                        "type": "string",
                        "description": "Optional deadline (ISO 8601 date, e.g. '2024-04-01')"
                    }
                },
                "required": ["title"]
            }),
        },
        ToolDef {
            name: "goal_update".into(),
            description: "Update an existing goal — add progress notes, change status (active/paused/completed), or modify details. Use to track incremental progress on long-running objectives.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "Goal ID (e.g. 'goal_abc12345')"
                    },
                    "progress": {
                        "type": "string",
                        "description": "Progress note to add (what was accomplished)"
                    },
                    "status": {
                        "type": "string",
                        "enum": ["active", "paused", "completed"],
                        "description": "New status for the goal"
                    },
                    "description": {
                        "type": "string",
                        "description": "Updated description"
                    },
                    "due_date": {
                        "type": "string",
                        "description": "Updated due date"
                    }
                },
                "required": ["id"]
            }),
        },
        ToolDef {
            name: "goal_list".into(),
            description: "List all goals, optionally filtered by status. Shows title, status, due date, and last progress entry. Use to review current objectives and their state.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "status": {
                        "type": "string",
                        "enum": ["active", "paused", "completed"],
                        "description": "Optional: filter by status (default: show all)"
                    }
                },
                "required": []
            }),
        },
        ToolDef {
            name: "propose_action".into(),
            description: "Propose a side-effect action for user approval instead of executing it immediately. Use when the action is high-stakes (sending emails to external contacts, creating calendar events, making API calls with real consequences). The user reviews proposals via /pending and can /approve or /reject them.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "tool": {
                        "type": "string",
                        "description": "Tool that would be called (e.g. 'email_send', 'calendar_write')"
                    },
                    "arguments": {
                        "type": "object",
                        "description": "Arguments for the tool call (same format as calling the tool directly)"
                    },
                    "summary": {
                        "type": "string",
                        "description": "Human-readable summary of what this action does"
                    },
                    "reason": {
                        "type": "string",
                        "description": "Why you want to perform this action"
                    }
                },
                "required": ["tool", "summary"]
            }),
        },
        ToolDef {
            name: "browser_open".into(),
            description: "Open a URL in a headless browser and return the page content with interactive elements. Returns page title, URL (may differ from input due to redirects), visible text content (truncated to 10KB), and a numbered list of interactive elements (links, buttons, inputs) that can be clicked via browser_action. Use for JavaScript-heavy sites, SPAs, sites requiring interaction, or when web_fetch doesn't return useful content.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "url": {
                        "type": "string",
                        "description": "URL to navigate to"
                    },
                    "wait": {
                        "type": "integer",
                        "description": "Seconds to wait for page load (default: 2)"
                    }
                },
                "required": ["url"]
            }),
        },
        ToolDef {
            name: "file_generate".into(),
            description: "Generate a structured output file (XLSX spreadsheet, PDF document, or CSV). Provide data as JSON arrays. For XLSX: creates formatted spreadsheets with bold headers, borders, and auto-fit columns via Python openpyxl. For PDF: creates documents with title, paragraphs, and tables via Python fpdf2. For CSV: generates properly escaped CSV files natively. Files saved to output/ by default.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "format": {
                        "type": "string",
                        "enum": ["xlsx", "pdf", "csv"],
                        "description": "Output format"
                    },
                    "path": {
                        "type": "string",
                        "description": "Output file path (default: output/<title>.<format>)"
                    },
                    "title": {
                        "type": "string",
                        "description": "Document or sheet title"
                    },
                    "headers": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Column header names"
                    },
                    "data": {
                        "type": "array",
                        "items": {"type": "array"},
                        "description": "Data rows as arrays of values (e.g. [[\"Alice\", 30], [\"Bob\", 25]])"
                    },
                    "content": {
                        "type": "string",
                        "description": "Text content for PDF documents (paragraphs separated by newlines)"
                    },
                    "sheet_name": {
                        "type": "string",
                        "description": "Sheet name for XLSX (default: 'Sheet1')"
                    }
                },
                "required": ["format"]
            }),
        },
        ToolDef {
            name: "tool_synthesize".into(),
            description: "Propose a new tool implementation when you identify a capability gap. Write the tool as Python or JavaScript code that will be executed via the code sandbox. The proposal is saved for user review — they must approve it via /synth approve before it becomes available. Use this when no existing tool can accomplish what's needed and you can write code to fill the gap.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Tool name in snake_case (e.g. 'slack_send', 'jira_create')"
                    },
                    "description": {
                        "type": "string",
                        "description": "What this tool does"
                    },
                    "language": {
                        "type": "string",
                        "enum": ["python", "javascript"],
                        "description": "Implementation language (default: python)"
                    },
                    "code": {
                        "type": "string",
                        "description": "Complete source code. Access user arguments via ARGS dict/object (auto-injected). Print output to stdout."
                    },
                    "parameters": {
                        "type": "object",
                        "description": "JSON schema for the tool's parameters (same format as other tool definitions)"
                    }
                },
                "required": ["name", "description", "code"]
            }),
        },
        ToolDef {
            name: "tool_list_synthesized".into(),
            description: "List all synthesized tool proposals and their status (pending, approved, rejected). Use to check what custom tools have been created and which are available for use.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "status": {
                        "type": "string",
                        "enum": ["pending", "approved", "rejected"],
                        "description": "Optional: filter by status"
                    }
                },
                "required": []
            }),
        },
        ToolDef {
            name: "browser_action".into(),
            description: "Perform an action on the current browser page (opened via browser_open). Supports: click (by element index or CSS selector), type (fill input fields), scroll (up/down), extract (get text from a specific CSS selector), wait (pause for dynamic content), back/forward (history navigation). Element indices come from the interactive elements list in browser_open output.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["click", "type", "scroll", "extract", "wait", "back", "forward"],
                        "description": "Action to perform"
                    },
                    "index": {
                        "type": "integer",
                        "description": "Element index to click (from browser_open's interactive elements list)"
                    },
                    "selector": {
                        "type": "string",
                        "description": "CSS selector for click, type, or extract actions"
                    },
                    "text": {
                        "type": "string",
                        "description": "Text to type into the selected input field (for 'type' action)"
                    },
                    "direction": {
                        "type": "string",
                        "enum": ["up", "down"],
                        "description": "Scroll direction (for 'scroll' action, default: down)"
                    },
                    "amount": {
                        "type": "integer",
                        "description": "Scroll amount in pixels (for 'scroll' action, default: 500)"
                    },
                    "seconds": {
                        "type": "integer",
                        "description": "Seconds to wait (for 'wait' action, default: 2, max: 10)"
                    }
                },
                "required": ["action"]
            }),
        },
    ];

    // Inject approved synthesized tools as dynamic definitions
    let base = crate::config::runtime_dir();
    let approved = crate::learning::synthesis::load_approved_tools(&base);
    for tool in approved {
        defs.push(ToolDef {
            name: tool.name.clone(),
            description: format!(
                "[Synthesized] {} (runs as {} via code sandbox)",
                tool.description, tool.language
            ),
            parameters: tool.parameters_schema.clone(),
        });
    }

    defs
}
