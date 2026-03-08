mod agent;
mod approval;
mod auth;
mod config;
mod error;
mod goals;
mod ingest;
mod learning;
mod llm;
mod memory;
mod render;
mod safety;
mod scheduler;
mod tools;
mod tui;
mod types;

use learning::{experience, learned, trajectory};

use config::Config;
use error::AgentError;
use rustyline::DefaultEditor;
use types::Message;

#[tokio::main]
async fn main() {
    // Load .env from runtime data directory (~/.maven-runtime/ or source tree)
    let runtime_dir = config::runtime_dir();
    let _ = dotenvy::from_path(runtime_dir.join(".env"));

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("runtime=info".parse().unwrap()),
        )
        .with_target(false)
        .without_time()
        .init();

    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            render::error(&format!("Failed to load config: {e}"));
            std::process::exit(1);
        }
    };

    // Check for --daemon flag — run scheduler loop instead of REPL
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--daemon") {
        scheduler::run_daemon(&config).await;
        return; // run_daemon loops forever, but this satisfies the compiler
    }

    // Item 1: Install Ctrl+C handler that sets cancellation flag
    // This prevents the default SIGINT behavior (kill process).
    // During streaming: sets the cancel flag so stream_chat aborts.
    // During readline: rustyline handles SIGINT itself (returns Interrupted).
    tokio::spawn(async {
        loop {
            if tokio::signal::ctrl_c().await.is_ok() {
                llm::cancel();
            }
        }
    });

    // Run memory maintenance (decay old facts, prune dead entries)
    if let Ok(conn) = memory::open_db(&runtime_dir) {
        memory::maintain(&conn);
    }

    let system_prompt = load_system_prompt(&config);

    // Item 9: Show schema/skill counts in banner
    let schema_count = count_files_in_dir(&runtime_dir.join("memory/schemas"), &["json", "txt"]);
    let skill_count = tools::list_available_skills().len();
    render::banner(&config.default_model, schema_count, skill_count);

    let mut messages: Vec<Message> = vec![Message::system(&system_prompt)];
    let mut session_tokens_sent: u64 = 0;
    let mut session_tokens_received: u64 = 0;
    let mut session_cache_read: u64 = 0;
    let mut session_tool_uses: u32 = 0;
    let mut session_cost: f64 = 0.0;
    let mut turn_count: usize = 0;

    // Readline with persistent history
    let mut rl = DefaultEditor::new().expect("Failed to init readline");
    let history_path = dirs_history_path();
    if let Some(ref path) = history_path {
        let _ = rl.load_history(path);
    }

    loop {
        // Item 4: Dynamic prompt with turn count and context pressure
        let total_tokens = session_tokens_sent + session_tokens_received;
        let token_pct = total_tokens as f64 / config.context_window as f64;
        let prompt = render::prompt(turn_count, token_pct);

        let input = match rl.readline(&prompt) {
            Ok(line) => line,
            Err(
                rustyline::error::ReadlineError::Interrupted
                | rustyline::error::ReadlineError::Eof,
            ) => {
                println!();
                break;
            }
            Err(e) => {
                render::error(&format!("Input error: {e}"));
                continue;
            }
        };

        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        let _ = rl.add_history_entry(input);

        match input {
            "/help" => {
                render::help();
                continue;
            }
            "/clear" => {
                messages = vec![Message::system(&system_prompt)];
                session_tokens_sent = 0;
                session_tokens_received = 0;
                session_cache_read = 0;
                session_tool_uses = 0;
                session_cost = 0.0;
                turn_count = 0;
                render::dim("  Conversation cleared.\n");
                continue;
            }
            // Item 6: /compact — trim older messages to free context
            "/compact" => {
                let before = messages.len();
                if before <= 5 {
                    render::dim("  Nothing to compact.\n");
                    continue;
                }
                // Keep system prompt + last 4 messages
                let system = messages[0].clone();
                let keep_count = 4.min(before - 1);
                let recent: Vec<_> = messages[before.saturating_sub(keep_count)..].to_vec();
                let removed = before - 1 - recent.len();
                messages.clear();
                messages.push(system);
                messages.push(Message::user("[Earlier conversation was compacted to free context. Continue from what follows.]"));
                messages.extend(recent);
                // Rough token estimate for what was freed
                let tokens_freed = (removed as u64) * 150; // rough estimate per message
                render::compact_result(removed, messages.len(), tokens_freed);
                continue;
            }
            // Item 7: /undo — remove last exchange (also marks trajectory as retried)
            "/undo" => {
                trajectory::mark_retried(&runtime_dir);
                // Remove messages from the end until we've removed one user + subsequent assistant/tool messages
                let mut removed = 0;
                while messages.len() > 1 {
                    match messages.last() {
                        Some(Message::System(_)) => break,
                        Some(Message::User(_)) => {
                            messages.pop();
                            removed += 1;
                            break; // stop after removing the user message
                        }
                        _ => {
                            messages.pop();
                            removed += 1;
                        }
                    }
                }
                if removed > 0 {
                    turn_count = turn_count.saturating_sub(1);
                    render::undo_result(removed);
                } else {
                    render::dim("  Nothing to undo.\n");
                }
                continue;
            }
            // Item 7: /retry — re-send last user message
            "/retry" => {
                // Phase 1: Mark previous trajectory as retried
                trajectory::mark_retried(&runtime_dir);

                // Find the last user message, undo everything after it (inclusive), then re-send
                let mut last_user_msg = None;
                for i in (0..messages.len()).rev() {
                    if matches!(messages[i], Message::User(_)) {
                        if let Message::User(u) = &messages[i] {
                            last_user_msg = Some((i, u.content.clone()));
                        }
                        break;
                    }
                }
                if let Some((idx, content)) = last_user_msg {
                    // Remove from the user message onward
                    messages.truncate(idx);
                    render::dim("  Retrying last message...\n");
                    messages.push(Message::user(&content));
                    println!();
                    turn_count = turn_count.saturating_sub(1);
                    // Fall through to execute
                } else {
                    render::dim("  No previous message to retry.\n");
                    continue;
                }
            }
            "/model" => {
                println!("  {}", config.default_model);
                continue;
            }
            "/usage" | "/cost" => {
                render::session_usage(
                    session_tokens_sent,
                    session_tokens_received,
                    session_tokens_sent + session_tokens_received,
                    session_cache_read,
                    session_tool_uses,
                    session_cost,
                );
                continue;
            }
            "/save" => {
                let path = save_conversation(&messages);
                render::dim(&format!("  Saved to {path}\n"));
                continue;
            }
            "/auth" => {
                render::dim("  Available providers: google, microsoft\n");
                render::dim("  Usage: /auth google  or  /auth microsoft\n");
                continue;
            }
            _ if input.starts_with("/auth ") => {
                let provider_name = input.strip_prefix("/auth ").unwrap().trim();
                let provider = match provider_name {
                    "google" => Some(auth::Provider::Google),
                    "microsoft" => Some(auth::Provider::Microsoft),
                    _ => {
                        render::error(&format!("Unknown provider: {provider_name}. Use 'google' or 'microsoft'."));
                        None
                    }
                };
                if let Some(provider) = provider {
                    match auth::initiate_flow(&runtime_dir, provider).await {
                        Ok(_tokens) => {
                            render::dim(&format!("  {} authorization successful!\n", provider_name));
                        }
                        Err(e) => {
                            render::error(&format!("Auth failed: {e}"));
                        }
                    }
                }
                continue;
            }
            // --- Schedule management ---
            "/schedule" => {
                println!("{}", scheduler::format_schedule_list(&runtime_dir));
                continue;
            }
            _ if input.starts_with("/schedule ") => {
                let rest = input.strip_prefix("/schedule ").unwrap().trim();
                let parts: Vec<&str> = rest.splitn(2, ' ').collect();
                match parts.first().copied() {
                    Some("list") => {
                        println!("{}", scheduler::format_schedule_list(&runtime_dir));
                    }
                    Some("add") => {
                        // /schedule add <id> <name> <cron> <command>
                        // Parse: id, name (quoted), cron (quoted), command (rest)
                        render::dim("  Usage: /schedule add <id> \"<name>\" \"<cron>\" <command>\n");
                        render::dim("  Example: /schedule add morning-brief \"Morning Briefing\" \"0 8 * * 1-5\" /briefing\n");
                    }
                    Some("remove") => {
                        if let Some(id) = parts.get(1) {
                            println!("  {}", scheduler::remove_schedule(&runtime_dir, id.trim()));
                        } else {
                            render::dim("  Usage: /schedule remove <id>\n");
                        }
                    }
                    Some("enable") => {
                        if let Some(id) = parts.get(1) {
                            println!("  {}", scheduler::toggle_schedule(&runtime_dir, id.trim(), true));
                        } else {
                            render::dim("  Usage: /schedule enable <id>\n");
                        }
                    }
                    Some("disable") => {
                        if let Some(id) = parts.get(1) {
                            println!("  {}", scheduler::toggle_schedule(&runtime_dir, id.trim(), false));
                        } else {
                            render::dim("  Usage: /schedule disable <id>\n");
                        }
                    }
                    _ => {
                        render::dim("  Schedule commands: list, add, remove, enable, disable\n");
                        render::dim("  Run with --daemon to start the scheduler.\n");
                    }
                }
                continue;
            }
            // --- Goal tracking ---
            "/goals" => {
                println!("{}", goals::format_goals_summary(&runtime_dir));
                continue;
            }
            // --- Approval queue ---
            "/pending" => {
                println!("{}", approval::list_pending(&runtime_dir));
                continue;
            }
            _ if input.starts_with("/approve ") => {
                let id = input.strip_prefix("/approve ").unwrap().trim();
                if id == "all" {
                    let result = approval::approve_all(&runtime_dir).await;
                    println!("{}", result);
                } else {
                    let result = approval::approve(&runtime_dir, id).await;
                    println!("{}", result);
                }
                continue;
            }
            _ if input.starts_with("/reject ") => {
                let rest = input.strip_prefix("/reject ").unwrap().trim();
                let (id, reason) = match rest.find(' ') {
                    Some(pos) => (&rest[..pos], rest[pos + 1..].trim()),
                    None => (rest, ""),
                };
                println!("{}", approval::reject(&runtime_dir, id, reason));
                continue;
            }
            // --- Synthesized tools ---
            "/synth" => {
                println!("{}", learning::synthesis::format_synth_list(&runtime_dir, None));
                continue;
            }
            _ if input.starts_with("/synth ") => {
                let rest = input.strip_prefix("/synth ").unwrap().trim();
                let parts: Vec<&str> = rest.splitn(2, ' ').collect();
                match parts.first().copied() {
                    Some("list") => {
                        println!("{}", learning::synthesis::format_synth_list(&runtime_dir, None));
                    }
                    Some("approve") => {
                        if let Some(name) = parts.get(1) {
                            println!("  {}", learning::synthesis::approve_synth(&runtime_dir, name.trim()));
                        } else {
                            render::dim("  Usage: /synth approve <tool_name>\n");
                        }
                    }
                    Some("reject") => {
                        if let Some(name) = parts.get(1) {
                            println!("  {}", learning::synthesis::reject_synth(&runtime_dir, name.trim()));
                        } else {
                            render::dim("  Usage: /synth reject <tool_name>\n");
                        }
                    }
                    _ => {
                        render::dim("  Synth commands: list, approve <name>, reject <name>\n");
                    }
                }
                continue;
            }
            // --- Webhook management ---
            "/webhook" => {
                println!("{}", ingest::format_webhook_list(&runtime_dir));
                continue;
            }
            _ if input.starts_with("/webhook ") => {
                let rest = input.strip_prefix("/webhook ").unwrap().trim();
                let parts: Vec<&str> = rest.splitn(2, ' ').collect();
                match parts.first().copied() {
                    Some("list") => {
                        println!("{}", ingest::format_webhook_list(&runtime_dir));
                    }
                    Some("remove") => {
                        if let Some(name) = parts.get(1) {
                            println!("  {}", ingest::remove_webhook(&runtime_dir, name.trim()));
                        } else {
                            render::dim("  Usage: /webhook remove <name>\n");
                        }
                    }
                    _ => {
                        render::dim("  Webhook commands: list, remove <name>\n");
                        render::dim("  Add webhooks in ~/.maven-runtime/webhooks.json\n");
                    }
                }
                continue;
            }
            // --- File watcher management ---
            "/watcher" => {
                println!("{}", ingest::format_watcher_list(&runtime_dir));
                continue;
            }
            _ if input.starts_with("/watcher ") => {
                let rest = input.strip_prefix("/watcher ").unwrap().trim();
                let parts: Vec<&str> = rest.splitn(2, ' ').collect();
                match parts.first().copied() {
                    Some("list") => {
                        println!("{}", ingest::format_watcher_list(&runtime_dir));
                    }
                    Some("remove") => {
                        if let Some(id) = parts.get(1) {
                            println!("  {}", ingest::remove_watcher(&runtime_dir, id.trim()));
                        } else {
                            render::dim("  Usage: /watcher remove <id>\n");
                        }
                    }
                    _ => {
                        render::dim("  Watcher commands: list, remove <id>\n");
                        render::dim("  Add watchers in ~/.maven-runtime/watchers.json\n");
                    }
                }
                continue;
            }
            "/quit" | "/exit" => break,
            _ => {
                // Check for /skill-name invocation
                if input.starts_with('/') {
                    let rest = &input[1..];
                    let (skill_name, user_request) = match rest.find(' ') {
                        Some(pos) => (&rest[..pos], rest[pos + 1..].trim()),
                        None => (rest, ""),
                    };

                    if let Some(skill_prompt) = load_skill_prompt(skill_name, user_request) {
                        render::dim(&format!("  Loading skill: {skill_name}\n"));

                        // Phase 2: Inject experience context with bandits
                        let bandits = crate::learning::bandit::BanditStore::load(&runtime_dir);
                        let request_type = trajectory::classify_request_fast(user_request);
                        let features = crate::learning::bandit::RequestFeatures::extract(user_request);
                        let exp_context = experience::generate_context_with_bandits(&runtime_dir, &request_type, Some(&bandits), Some(&features));
                        let msg = if exp_context.is_empty() {
                            format!(
                                "[SKILL: {skill_name}]\n{skill_prompt}\n\n---\nUser request: {user_request}"
                            )
                        } else {
                            format!(
                                "[SKILL: {skill_name}]\n{skill_prompt}\n\n---\n{exp_context}\n---\nUser request: {user_request}"
                            )
                        };
                        messages.push(Message::user(&msg));
                        println!();

                        turn_count += 1;
                        match agent::run(&config, &mut messages, &mut rl, user_request).await {
                            Ok(stats) => {
                                session_tokens_sent += stats.tokens_sent;
                                session_tokens_received += stats.tokens_received;
                                session_cache_read += stats.cache_read;
                                session_tool_uses += stats.tool_uses;
                                session_cost += stats.cost;
                            }
                            Err(AgentError::Cancelled) => {
                                render::dim("\n  (cancelled)\n");
                            }
                            Err(AgentError::Aborted) => {
                                render::dim("\n  (aborted)\n");
                            }
                            Err(e) => {
                                render::newline();
                                render::error(&e.to_string());
                            }
                        }

                        println!();
                        continue;
                    }
                    // Not a known skill — fall through to normal input
                }

                // Item 8: Better multiline input — detect unclosed delimiters
                let full_input = if needs_continuation(input) {
                    let mut lines = vec![input.to_string()];
                    loop {
                        match rl.readline("  ... ") {
                            Ok(line) => {
                                lines.push(line.clone());
                                let joined = lines.join("\n");
                                if !needs_continuation(&joined) {
                                    break;
                                }
                            }
                            _ => break,
                        }
                    }
                    lines.join("\n")
                } else if input.ends_with('\\') {
                    // Legacy backslash continuation
                    let mut lines = vec![input.trim_end_matches('\\').to_string()];
                    loop {
                        match rl.readline("  ... ") {
                            Ok(line) => {
                                let line = line.trim();
                                if line.ends_with('\\') {
                                    lines.push(line.trim_end_matches('\\').to_string());
                                } else {
                                    lines.push(line.to_string());
                                    break;
                                }
                            }
                            _ => break,
                        }
                    }
                    lines.join("\n")
                } else {
                    input.to_string()
                };

                // Phase 4: Detect implicit signals from user's new message
                // about the previous agent response (corrections, satisfaction, etc.)
                if turn_count > 0 {
                    let signals = trajectory::ImplicitSignals::detect(&full_input);
                    if signals.correction || signals.satisfaction {
                        trajectory::apply_implicit_signals(&runtime_dir, &signals);
                    }
                }

                // Phase 2: Inject experience context with bandits
                let bandits = crate::learning::bandit::BanditStore::load(&runtime_dir);
                let request_type = trajectory::classify_request_fast(&full_input);
                let features = crate::learning::bandit::RequestFeatures::extract(&full_input);
                let exp_context = experience::generate_context_with_bandits(&runtime_dir, &request_type, Some(&bandits), Some(&features));
                if !exp_context.is_empty() {
                    // Append experience context as a system-level hint
                    let enriched = format!("{full_input}\n\n---\n{exp_context}");
                    messages.push(Message::user(&enriched));
                } else {
                    messages.push(Message::user(&full_input));
                }
            }
        }

        // Execute agent (shared path for normal input and /retry)
        // Extract user request text for trajectory logging
        let user_request = messages.last()
            .and_then(|m| match m {
                Message::User(u) => Some(u.content.clone()),
                _ => None,
            })
            .unwrap_or_default();

        println!();
        turn_count += 1;

        match agent::run(&config, &mut messages, &mut rl, &user_request).await {
            Ok(stats) => {
                session_tokens_sent += stats.tokens_sent;
                session_tokens_received += stats.tokens_received;
                session_cache_read += stats.cache_read;
                session_tool_uses += stats.tool_uses;
                session_cost += stats.cost;
            }
            Err(AgentError::Cancelled) => {
                // Already printed "(cancelled)" in agent.rs
            }
            Err(AgentError::Aborted) => {
                render::dim("\n  (aborted)\n");
            }
            Err(e) => {
                render::newline();
                let msg = e.to_string();
                if msg.contains("context length") || msg.contains("maximum context") {
                    render::error("Context window exceeded. Clearing older messages to free space.");
                    let len = messages.len();
                    if len > 6 {
                        let system = messages[0].clone();
                        let recent: Vec<_> = messages[len.saturating_sub(4)..].to_vec();
                        messages.clear();
                        messages.push(system);
                        messages.push(Message::user("[Earlier conversation was removed to fit context window. Continue from what follows.]"));
                        messages.extend(recent);
                        render::dim("  Trimmed conversation. You can retry your last request.\n");
                    }
                } else {
                    render::error(&msg);
                }
            }
        }

        println!();
    }

    // Save history on exit
    if let Some(ref path) = history_path {
        let _ = rl.save_history(path);
    }
}

/// Item 8: Check if input has unclosed delimiters that need continuation
fn needs_continuation(input: &str) -> bool {
    let mut backtick_count = 0;
    let mut in_triple_backtick = false;
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if i + 2 < len && chars[i] == '`' && chars[i + 1] == '`' && chars[i + 2] == '`' {
            in_triple_backtick = !in_triple_backtick;
            i += 3;
            continue;
        }
        if chars[i] == '`' && !in_triple_backtick {
            backtick_count += 1;
        }
        i += 1;
    }

    // Unclosed triple backtick block
    if in_triple_backtick {
        return true;
    }

    // Unclosed single backticks (odd count)
    if backtick_count % 2 != 0 {
        return true;
    }

    // Check brackets/parens balance
    let mut parens = 0i32;
    let mut brackets = 0i32;
    let mut braces = 0i32;
    for c in input.chars() {
        match c {
            '(' => parens += 1,
            ')' => parens -= 1,
            '[' => brackets += 1,
            ']' => brackets -= 1,
            '{' => braces += 1,
            '}' => braces -= 1,
            _ => {}
        }
    }

    parens > 0 || brackets > 0 || braces > 0
}

fn load_system_prompt(config: &Config) -> String {
    let base = config::runtime_dir();
    let path = base.join(&config.system_prompt_path);
    let mut prompt = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(_) => {
            render::dim(&format!("  (no system prompt at {})\n", path.display()));
            String::new()
        }
    };

    // Append context files with template variable substitution
    let context_dir = base.join("prompts/context");
    if context_dir.exists() {
        // Business context with date template variables
        let biz_path = context_dir.join("business_context.md");
        if let Ok(content) = std::fs::read_to_string(&biz_path) {
            let rendered = render_business_context(&content);
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&rendered);
        }

        // Schema context — inject cached schemas if available
        let schema_path = context_dir.join("schema_injection.md");
        if let Ok(content) = std::fs::read_to_string(&schema_path) {
            let schemas = load_cached_schemas(&base);
            if !schemas.is_empty() {
                let rendered = content.replace("{{schemas}}", &schemas);
                prompt.push_str("\n\n---\n\n");
                prompt.push_str(&rendered);
            }
        }

        // Query history — inject if available
        let query_path = context_dir.join("query_history.md");
        if let Ok(content) = std::fs::read_to_string(&query_path) {
            let queries = load_cached_queries(&base);
            if !queries.is_empty() {
                let rendered = content.replace("{{queries}}", &queries);
                prompt.push_str("\n\n---\n\n");
                prompt.push_str(&rendered);
            }
        }
    }

    // Phase 3: Inject learned patterns from trajectory history
    let learned_section = learned::generate_prompt_section(&base);
    if !learned_section.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&learned_section);
    }

    // Inject user profile if present
    if let Some(profile) = config::Profile::load(&base) {
        let profile_section = profile.to_prompt_section();
        if !profile_section.is_empty() {
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&profile_section);
        }
    }

    // Inject active goals so the agent is always aware of ongoing objectives
    let goals_section = goals::generate_prompt_section(&base);
    if !goals_section.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&goals_section);
    }

    prompt
}

/// Substitute date template variables in business context
fn render_business_context(template: &str) -> String {
    use chrono::{Datelike, NaiveDate, Utc};

    let now = Utc::now();
    let today = now.date_naive();
    let yesterday = today - chrono::Duration::days(1);

    // Week: Monday-based
    let days_since_monday = today.weekday().num_days_from_monday() as i64;
    let week_start = today - chrono::Duration::days(days_since_monday);
    let last_week_start = week_start - chrono::Duration::days(7);
    let last_week_end = week_start - chrono::Duration::days(1);

    // Month
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let last_month_end = month_start - chrono::Duration::days(1);
    let last_month_start =
        NaiveDate::from_ymd_opt(last_month_end.year(), last_month_end.month(), 1)
            .unwrap_or(last_month_end);

    // Quarter
    let quarter_month = ((today.month() - 1) / 3) * 3 + 1;
    let quarter_start =
        NaiveDate::from_ymd_opt(today.year(), quarter_month, 1).unwrap_or(today);

    let year_start = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today);

    let day_of_week = format!("{:?}", today.weekday());

    template
        .replace("{{current_date}}", &today.to_string())
        .replace("{{yesterday}}", &yesterday.to_string())
        .replace("{{day_of_week}}", &day_of_week)
        .replace("{{week_start}}", &week_start.to_string())
        .replace("{{last_week_start}}", &last_week_start.to_string())
        .replace("{{last_week_end}}", &last_week_end.to_string())
        .replace("{{month_start}}", &month_start.to_string())
        .replace("{{last_month_start}}", &last_month_start.to_string())
        .replace("{{last_month_end}}", &last_month_end.to_string())
        .replace("{{quarter_start}}", &quarter_start.to_string())
        .replace("{{year_start}}", &year_start.to_string())
        .replace(
            "{{seven_days_ago}}",
            &(today - chrono::Duration::days(7)).to_string(),
        )
        .replace(
            "{{thirty_days_ago}}",
            &(today - chrono::Duration::days(30)).to_string(),
        )
        .replace(
            "{{ninety_days_ago}}",
            &(today - chrono::Duration::days(90)).to_string(),
        )
        .replace(
            "{{active_sources}}",
            "- ClickHouse (brails) — analytical warehouse, HTTP interface on port 8123\n- Bash — shell commands, CLI tools, scripts\n- Web — search and fetch for research",
        )
}

/// Load cached schemas from memory/schemas/ directory
fn load_cached_schemas(base: &std::path::Path) -> String {
    let schemas_dir = base.join("memory/schemas");
    if !schemas_dir.exists() {
        return String::new();
    }

    let mut output = String::new();
    let mut entries: Vec<_> = std::fs::read_dir(&schemas_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.path().extension().is_some_and(|ext| ext == "json" || ext == "txt")
        })
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        if let Ok(content) = std::fs::read_to_string(entry.path()) {
            let name = entry.file_name().to_string_lossy().to_string();
            output.push_str(&format!("### {name}\n```\n{content}\n```\n\n"));
        }
    }

    output
}

/// Load cached queries from memory/queries/ directory
fn load_cached_queries(base: &std::path::Path) -> String {
    let queries_dir = base.join("memory/queries");
    if !queries_dir.exists() {
        return String::new();
    }

    let mut output = String::new();
    let mut entries: Vec<_> = std::fs::read_dir(&queries_dir)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries.iter().take(20) {
        if let Ok(content) = std::fs::read_to_string(entry.path()) {
            let name = entry.file_name().to_string_lossy().to_string();
            output.push_str(&format!("#### {name}\n```sql\n{content}\n```\n\n"));
        }
    }

    output
}

/// Load a skill prompt and inject the user's request
fn load_skill_prompt(skill: &str, user_input: &str) -> Option<String> {
    let path = tools::resolve_skill_path(skill)?;
    let content = std::fs::read_to_string(&path).ok()?;
    Some(content.replace("{{user_input}}", user_input))
}

fn dirs_history_path() -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    Some(format!("{home}/.agentic_history"))
}

fn save_conversation(messages: &[Message]) -> String {
    let ts = chrono::Utc::now().format("%Y%m%d_%H%M%S");
    let base = config::runtime_dir();
    let dir = base.join("conversations");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{ts}.json"));
    let json = serde_json::to_string_pretty(messages).unwrap_or_default();
    let _ = std::fs::write(&path, json);
    path.display().to_string()
}

/// Count files with given extensions in a directory
fn count_files_in_dir(dir: &std::path::Path, extensions: &[&str]) -> usize {
    if !dir.exists() {
        return 0;
    }
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|ext| extensions.iter().any(|x| ext == *x))
        })
        .count()
}
