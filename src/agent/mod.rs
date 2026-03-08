use crate::learning::bandit::BanditStore;
use crate::learning::trajectory::{self, TrajectoryBuilder};
use crate::config::Config;
use crate::error::{AgentError, Result};
use crate::llm;
use crate::render;
use crate::safety;
use crate::tools;
use crate::types::*;
use futures::stream::FuturesUnordered;
use futures::StreamExt;
use rustyline::DefaultEditor;
use std::path::Path;
use std::pin::Pin;
use std::time::Instant;

pub struct RunStats {
    pub tokens_sent: u64,
    pub tokens_received: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub tool_uses: u32,
    pub duration_secs: f64,
    pub cost: f64,
}

/// Result from a sub-agent run, with buffered activity log
struct SubAgentResult {
    output: String,
    stats: RunStats,
    tools_used: Vec<String>,
}

pub async fn run(
    config: &Config,
    messages: &mut Vec<Message>,
    rl: &mut DefaultEditor,
    user_request: &str,
) -> Result<RunStats> {
    let base = crate::config::runtime_dir();
    let tool_defs = tools::definitions();
    let mut stats = RunStats {
        tokens_sent: 0,
        tokens_received: 0,
        cache_read: 0,
        cache_write: 0,
        tool_uses: 0,
        duration_secs: 0.0,
        cost: 0.0,
    };
    let run_start = Instant::now();
    let mut turn = 0u32;

    // Load safety limits and create trackers
    let limits_config = crate::safety::limits::LimitsConfig::load(&base);
    let spending = crate::safety::limits::SpendingTracker::new(limits_config.daily_spend_usd);
    let rate_limiter = crate::safety::limits::RateLimiter::new(limits_config.rate_limits.clone());
    let action_logger = crate::safety::action_log::ActionLogger::new(&base);

    // Fast keyword classification — no API call, no latency
    let request_type = trajectory::classify_request_fast(user_request);

    // Phase 1: Start trajectory tracking
    let mut traj = TrajectoryBuilder::new(user_request, &request_type);

    // Phase 4: Load bandits for decision-making
    let bandits = BanditStore::load(&base);

    // Phase C: Extract request features for contextual bandits
    let request_features = crate::learning::bandit::RequestFeatures::extract(user_request);

    // === Bandit decision 1: Auto-load skill ===
    // Uses contextual bandit (LinUCB) if enough data, falls back to Thompson Sampling.
    let mut auto_loaded_skill = false;
    if let Some(true) = bandits.should_load_skill_contextual(&request_type, &request_features) {
        if let Some((skill_name, avg_score)) =
            crate::learning::experience::best_skill_for_type(&base, &request_type)
        {
            // Load the skill prompt (searches flat + subdirectories)
            let skill_content = tools::resolve_skill_path(&skill_name)
                .and_then(|p| std::fs::read_to_string(&p).ok());
            if let Some(skill_content) = skill_content {
                // Inject as a system-level hint in the last user message
                if let Some(last_msg) = messages.last_mut() {
                    if let Message::User(u) = last_msg {
                        u.content = format!(
                            "{}\n\n---\n[Auto-loaded /{} skill based on past success for {} tasks. Follow this methodology:]\n\n{}",
                            u.content, skill_name, request_type, skill_content
                        );
                    }
                }
                render::auto_skill(&skill_name, avg_score * 100.0);
                traj.record_skill(&skill_name);
                auto_loaded_skill = true;
            }
        }
    }
    // Track whether skill was auto-loaded for bandit update
    let _ = auto_loaded_skill;

    // === Bandit decision 2: Probe-first flag ===
    // Stored here, checked when executing probeable tool calls
    let do_probe_first = bandits.should_probe_first_contextual(&request_type, &request_features).unwrap_or(false);
    let mut _did_probe = false;

    loop {
        turn += 1;

        // Checkpoint: pause every N turns to let user decide
        if config.checkpoint_interval > 0
            && turn > 1
            && (turn - 1) % config.checkpoint_interval == 0
        {
            render::checkpoint(turn - 1, &stats_summary(&stats, run_start.elapsed().as_secs_f64()));
            match rl.readline(&render::checkpoint_prompt()) {
                Ok(line) => {
                    let answer = line.trim().to_lowercase();
                    if answer == "n" || answer == "no" || answer == "q" {
                        let trajectory = traj.finish(
                            stats.tokens_sent + stats.tokens_received,
                            stats.cost,
                            run_start.elapsed().as_secs_f64(),
                            "user_stopped",
                        );
                        trajectory::save(&trajectory, &base);
                        update_bandits(&base, &trajectory, &request_features);
                        render::dim("  Stopped.\n");
                        return Ok(stats);
                    }
                }
                Err(_) => {
                    // Ctrl+C or EOF at checkpoint = stop
                    let trajectory = traj.finish(
                        stats.tokens_sent + stats.tokens_received,
                        stats.cost,
                        run_start.elapsed().as_secs_f64(),
                        "user_stopped",
                    );
                    trajectory::save(&trajectory, &base);
                    return Ok(stats);
                }
            }
        }

        // Auto-compact if context pressure is high (>80% of window)
        let total_tokens = stats.tokens_sent + stats.tokens_received;
        if total_tokens > (config.context_window as f64 * 0.80) as u64 && messages.len() > 6 {
            let before = messages.len();
            let system = messages[0].clone();
            let keep = 6.min(before - 1);
            let recent: Vec<_> = messages[before.saturating_sub(keep)..].to_vec();
            let removed = before - 1 - recent.len();
            messages.clear();
            messages.push(system);
            messages.push(Message::user(
                "[Earlier conversation was auto-compacted due to context pressure. Continue from what follows.]",
            ));
            messages.extend(recent);
            render::compact_result(removed, messages.len(), (removed as u64) * 150);
        }

        // Check spending limit before LLM call
        if let Err(msg) = spending.check() {
            render::error(&msg);
            let trajectory = traj.finish(
                stats.tokens_sent + stats.tokens_received,
                stats.cost,
                run_start.elapsed().as_secs_f64(),
                "spending_limit",
            );
            trajectory::save(&trajectory, &base);
            return Err(AgentError::Safety(msg));
        }

        // ================================================================
        // Streaming tool dispatch: execute tools while LLM still generates
        // ================================================================
        //
        // Instead of waiting for the full response before dispatching tools,
        // we use `tokio::select!` to interleave stream processing with tool
        // execution. Non-interactive tools start as soon as their arguments
        // are fully streamed, overlapping with remaining LLM output.

        let spinner = render::Spinner::start("Thinking...");
        let mut first_token = true;
        let mut spinner_holder = Some(spinner);
        let ttft_start = Instant::now();
        let mut ttft_ms: u128 = 0;
        let mut had_text_output = false;

        llm::reset_cancel();

        // Start the HTTP stream (non-blocking — returns immediately with byte stream)
        let stream_result = llm::prepare_stream(config, messages, &tool_defs).await;
        let mut byte_stream = match stream_result {
            Ok(s) => s,
            Err(e) => {
                if let Some(s) = spinner_holder.take() { s.stop(); }
                return Err(e);
            }
        };

        let mut processor = llm::StreamProcessor::new(&config.default_model);

        // FuturesUnordered for early tool execution (runs on same task, no Send required)
        type EarlyToolFuture = Pin<Box<dyn std::future::Future<Output = (ToolCall, crate::error::Result<String>, u128)>>>;
        let mut early_tool_futs: FuturesUnordered<EarlyToolFuture> = FuturesUnordered::new();
        let mut early_results: Vec<(ToolCall, crate::error::Result<String>, u128)> = Vec::new();

        let interactive_tools = ["bash", "ask_user", "think", "reflect", "spawn_agent"];

        // === Main select! loop: stream + tool execution interleaved ===
        let stream_error: Option<AgentError> = loop {
            tokio::select! {
                biased; // Prefer stream processing to keep it flowing

                chunk = byte_stream.next() => {
                    match chunk {
                        Some(Ok(bytes)) => {
                            let feed_result = processor.feed(&bytes, &mut |text| {
                                if first_token {
                                    ttft_ms = ttft_start.elapsed().as_millis();
                                    if let Some(s) = spinner_holder.take() {
                                        s.stop();
                                    }
                                    first_token = false;
                                }
                                if !text.is_empty() {
                                    had_text_output = true;
                                }
                                render::text_delta(text);
                            });

                            if let Err(e) = feed_result {
                                break Some(e);
                            }

                            // Check for newly completed tool calls — start executing immediately
                            for tc in processor.take_ready_tools() {
                                if !interactive_tools.contains(&tc.name.as_str()) {
                                    render::tool_start(&tc.name, 0, 0);
                                    let tc_clone = tc.clone();
                                    early_tool_futs.push(Box::pin(async move {
                                        let start = Instant::now();
                                        let result = tools::execute(&tc_clone.name, &tc_clone.arguments).await;
                                        let ms = start.elapsed().as_millis();
                                        (tc_clone, result, ms)
                                    }));
                                }
                                // Interactive tools are deferred to after streaming
                            }

                            if processor.is_done() {
                                break None;
                            }
                        }
                        Some(Err(e)) => {
                            break Some(AgentError::Provider(format!("Stream error: {e}")));
                        }
                        None => {
                            // Stream ended without [DONE] — process what we have
                            break None;
                        }
                    }
                }

                // Collect early tool results while streaming continues
                Some(result) = early_tool_futs.next(), if !early_tool_futs.is_empty() => {
                    early_results.push(result);
                }
            }
        };

        // Ensure spinner is stopped
        if let Some(s) = spinner_holder.take() { s.stop(); }
        render::end_streaming();
        if had_text_output { render::ensure_newline(); }

        // Drain any remaining early tool futures that completed after the stream ended
        while let Some(result) = early_tool_futs.next().await {
            early_results.push(result);
        }

        // Handle stream errors / cancellation
        if let Some(err) = stream_error {
            if matches!(err, AgentError::Cancelled) {
                if had_text_output { render::ensure_newline(); }
                render::dim("\n  (cancelled)\n");
                let trajectory = traj.finish(
                    stats.tokens_sent + stats.tokens_received,
                    stats.cost,
                    run_start.elapsed().as_secs_f64(),
                    "cancelled",
                );
                trajectory::save(&trajectory, &base);
                return Err(AgentError::Cancelled);
            }
            return Err(err);
        }

        let (response, truncated) = processor.finish();

        // Accumulate stats
        stats.tokens_sent += response.usage.prompt_tokens;
        stats.tokens_received += response.usage.completion_tokens;
        stats.cache_read += response.usage.cache_read_tokens;
        stats.cache_write += response.usage.cache_write_tokens;
        let call_cost = llm::estimate_cost(&config.default_model, &response.usage);
        stats.cost += call_cost;

        if let Err(msg) = spending.record_spend(call_cost) {
            render::dim(&format!("\n  Warning: {msg}\n"));
        }

        // No tool calls — check if done or truncated
        if response.tool_calls.is_empty() {
            if truncated {
                render::dim("\n  (continuing...)\n");
                messages.push(Message::Assistant(response));
                messages.push(Message::user("Continue from where you left off. Do not repeat what you already said."));
                continue;
            }
            messages.push(Message::Assistant(response));
            stats.duration_secs = run_start.elapsed().as_secs_f64();
            render::turn_summary(
                stats.tokens_sent,
                stats.tokens_received,
                stats.cache_read,
                stats.cache_write,
                stats.tool_uses,
                stats.duration_secs,
                ttft_ms,
                stats.cost,
            );

            let trajectory = traj.finish(
                stats.tokens_sent + stats.tokens_received,
                stats.cost,
                stats.duration_secs,
                "completed",
            );
            trajectory::save(&trajectory, &base);
            update_bandits(&base, &trajectory, &request_features);
            maybe_reaggregate(&base);

            {
                let bg_config = config.clone();
                let bg_base = base.clone();
                let bg_trajectory = trajectory.clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("bg runtime");
                    rt.block_on(async {
                        maybe_distill(&bg_config, &bg_base, &bg_trajectory).await;
                        maybe_synthesize_skill(&bg_config, &bg_base, &bg_trajectory.request_type).await;
                    });
                });
            }

            return Ok(stats);
        }

        // === Has tool calls — process them ===
        let tool_calls = response.tool_calls.clone();
        let num_tools = tool_calls.len();
        messages.push(Message::Assistant(response));

        // Build a set of tool call IDs that were already started during streaming
        let early_ids: std::collections::HashSet<String> = early_results.iter()
            .map(|(tc, _, _)| tc.id.clone())
            .collect();

        // Process early results first — these tools already finished while streaming
        for (tc, result, tool_ms) in &early_results {
            let summary = render::tool_args_summary(&tc.name, &tc.arguments);
            stats.tool_uses += 1;

            match result {
                Ok(output) => {
                    render::tool_result_box(&tc.name, &summary, output, *tool_ms, false);
                    messages.push(Message::tool_result(&tc.id, output));
                    traj.record_tool(&tc.name, &summary, *tool_ms, true, output.len());

                    if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                        let preview = &output[..output.len().min(200)];
                        action_logger.log(&tc.name, &summary, true, preview);
                    }
                }
                Err(e) => {
                    let err_msg = e.to_string();
                    render::tool_result_box(&tc.name, &summary, &err_msg, *tool_ms, true);
                    messages.push(Message::tool_result(&tc.id, &err_msg));
                    traj.record_tool(&tc.name, &summary, *tool_ms, false, 0);

                    if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                        let preview = &err_msg[..err_msg.len().min(200)];
                        action_logger.log(&tc.name, &summary, false, preview);
                    }
                }
            }
        }

        // Collect remaining non-interactive tools that weren't started during streaming
        let mut remaining_parallel: Vec<&ToolCall> = Vec::new();
        let mut spawn_calls: Vec<&ToolCall> = Vec::new();
        let mut interactive_batch: Vec<(usize, &ToolCall)> = Vec::new();

        for (idx, tc) in tool_calls.iter().enumerate() {
            if early_ids.contains(&tc.id) {
                continue; // Already handled
            }
            if tc.name == "spawn_agent" {
                spawn_calls.push(tc);
            } else if interactive_tools.contains(&tc.name.as_str()) {
                interactive_batch.push((idx, tc));
            } else {
                remaining_parallel.push(tc);
            }
        }

        // === Run remaining non-interactive tools in parallel ===
        if !remaining_parallel.is_empty() {
            let mut parallel_tasks: Vec<(&ToolCall, String)> = Vec::new();

            for tc in &remaining_parallel {
                let summary = render::tool_args_summary(&tc.name, &tc.arguments);

                if let Err(msg) = rate_limiter.check_and_increment(&tc.name) {
                    render::tool_blocked_box(&tc.name, &summary, &msg);
                    messages.push(Message::tool_result(&tc.id, &msg));
                    stats.tool_uses += 1;
                    traj.record_tool(&tc.name, &summary, 0, false, 0);
                    continue;
                }

                if tc.name == "load_skill" {
                    if let Ok(args) = serde_json::from_str::<serde_json::Value>(&tc.arguments) {
                        if let Some(skill) = args["skill"].as_str() {
                            traj.record_skill(skill);
                        }
                    }
                }

                render::tool_start(&tc.name, 0, num_tools);
                parallel_tasks.push((tc, summary));
            }

            if !parallel_tasks.is_empty() {
                let futs: Vec<_> = parallel_tasks
                    .iter()
                    .map(|(tc, _)| async {
                        let start = Instant::now();
                        let result = tools::execute(&tc.name, &tc.arguments).await;
                        let ms = start.elapsed().as_millis();
                        (result, ms)
                    })
                    .collect();

                let results = futures::future::join_all(futs).await;

                for (i, (result, tool_ms)) in results.into_iter().enumerate() {
                    let (tc, summary) = &parallel_tasks[i];
                    stats.tool_uses += 1;

                    match result {
                        Ok(output) => {
                            render::tool_result_box(&tc.name, summary, &output, tool_ms, false);
                            messages.push(Message::tool_result(&tc.id, &output));
                            traj.record_tool(&tc.name, summary, tool_ms, true, output.len());

                            if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                                let preview = &output[..output.len().min(200)];
                                action_logger.log(&tc.name, summary, true, preview);
                            }
                        }
                        Err(e) => {
                            let err_msg = e.to_string();
                            render::tool_result_box(&tc.name, summary, &err_msg, tool_ms, true);
                            messages.push(Message::tool_result(&tc.id, &err_msg));
                            traj.record_tool(&tc.name, summary, tool_ms, false, 0);

                            if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                                let preview = &err_msg[..err_msg.len().min(200)];
                                action_logger.log(&tc.name, summary, false, preview);
                            }
                        }
                    }
                }
            }
        }

        // === Run sub-agents concurrently ===
        if !spawn_calls.is_empty() {
            let spawn_tasks: Vec<(&str, String, Option<String>)> = spawn_calls
                .iter()
                .map(|tc| {
                    let args: serde_json::Value =
                        serde_json::from_str(&tc.arguments).unwrap_or_default();
                    let task = args["task"].as_str().unwrap_or_default().to_string();
                    let context = args["context"].as_str().map(String::from);
                    (tc.id.as_str(), task, context)
                })
                .collect();

            for _ in &spawn_tasks { traj.record_spawn(); }

            let task_names: Vec<String> = spawn_tasks.iter().map(|(_, t, _)| t.clone()).collect();
            let progress = render::SubAgentProgress::start(&task_names);
            let progress_ref = &progress;

            let futs: Vec<_> = spawn_tasks
                .iter()
                .enumerate()
                .map(|(agent_idx, (_, task, context))| async move {
                    let start = Instant::now();
                    let result = run_sub_agent(config, task, context.as_deref()).await;
                    let duration_ms = start.elapsed().as_millis();
                    match &result {
                        Ok(sub) => {
                            let tokens = sub.stats.tokens_sent + sub.stats.tokens_received;
                            progress_ref.mark_done(agent_idx, sub.stats.tool_uses as usize, tokens, duration_ms);
                        }
                        Err(e) => progress_ref.mark_error(agent_idx, &e.to_string()),
                    }
                    result
                })
                .collect();

            let results = futures::future::join_all(futs).await;
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            progress.stop();

            for (i, result) in results.into_iter().enumerate() {
                let (tc_id, _, _) = &spawn_tasks[i];
                stats.tool_uses += 1;
                traj.record_tool("spawn_agent", &spawn_tasks[i].1, 0, true, 0);

                match result {
                    Ok(sub) => {
                        stats.tokens_sent += sub.stats.tokens_sent;
                        stats.tokens_received += sub.stats.tokens_received;
                        stats.cache_read += sub.stats.cache_read;
                        stats.cache_write += sub.stats.cache_write;
                        stats.tool_uses += sub.stats.tool_uses;
                        stats.cost += sub.stats.cost;
                        messages.push(Message::tool_result(tc_id, &sub.output));
                    }
                    Err(e) => {
                        messages.push(Message::tool_result(tc_id, &format!("Sub-agent error: {e}")));
                    }
                }
            }
        }

        // === Sequential: interactive tools (bash, ask_user, think, reflect) ===
        for (idx, tc) in interactive_batch {
            let summary = render::tool_args_summary(&tc.name, &tc.arguments);

            if tc.name == "think" {
                let args: serde_json::Value =
                    serde_json::from_str(&tc.arguments).unwrap_or_default();
                let thought = args["thought"].as_str().unwrap_or_default();
                render::thought_display(thought);
                messages.push(Message::tool_result(&tc.id, thought));
                stats.tool_uses += 1;
                traj.record_tool("think", "", 0, true, thought.len());
                continue;
            }

            if tc.name == "reflect" {
                let args: serde_json::Value =
                    serde_json::from_str(&tc.arguments).unwrap_or_default();
                let observation = args["observation"].as_str().unwrap_or_default();
                let assessment = args["assessment"].as_str().unwrap_or("continue");
                let result =
                    format!("[observation] {observation}\n[assessment] {assessment}");
                render::reflect_display(observation, assessment);
                messages.push(Message::tool_result(&tc.id, &result));
                stats.tool_uses += 1;
                traj.record_tool("reflect", assessment, 0, true, result.len());
                traj.record_reflect(assessment);
                continue;
            }

            if tc.name == "ask_user" {
                let args: serde_json::Value =
                    serde_json::from_str(&tc.arguments).unwrap_or_default();
                let question = args["question"].as_str().unwrap_or("Can you clarify?");
                let options: Vec<String> = args["options"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();

                render::ask_user_prompt(question, &options);

                let answer = match rl.readline("  ↪ ") {
                    Ok(line) => {
                        let trimmed = line.trim().to_string();
                        if trimmed.is_empty() {
                            "(no response)".to_string()
                        } else {
                            trimmed
                        }
                    }
                    Err(_) => "(user skipped)".to_string(),
                };

                messages.push(Message::tool_result(&tc.id, &answer));
                stats.tool_uses += 1;
                traj.record_tool("ask_user", question, 0, true, answer.len());
                continue;
            }

            // === bash: sequential with confirmation ===
            if let Err(msg) = rate_limiter.check_and_increment(&tc.name) {
                render::tool_blocked_box(&tc.name, &summary, &msg);
                messages.push(Message::tool_result(&tc.id, &msg));
                stats.tool_uses += 1;
                traj.record_tool(&tc.name, &summary, 0, false, 0);
                continue;
            }

            render::tool_start(&tc.name, idx + 1, num_tools);

            if tc.name == "bash" {
                if let Ok(args) = serde_json::from_str::<serde_json::Value>(&tc.arguments) {
                    if let Some(cmd) = args["command"].as_str() {
                        if let Some(violation) = safety::check_sql(cmd) {
                            render::tool_blocked_box(&tc.name, &summary, &violation);
                            messages.push(Message::tool_result(&tc.id, &violation));
                            stats.tool_uses += 1;
                            traj.record_tool("bash", cmd, 0, false, 0);
                            continue;
                        }

                        let prompt_str = render::bash_confirm_prompt(cmd);
                        match rl.readline(&prompt_str) {
                            Ok(line) => {
                                let answer = line.trim().to_lowercase();
                                if answer == "n" || answer == "no" {
                                    let msg = "User declined to run this command.";
                                    render::dim(&format!("  {msg}\n"));
                                    messages.push(Message::tool_result(&tc.id, msg));
                                    stats.tool_uses += 1;
                                    traj.record_tool("bash", cmd, 0, false, 0);
                                    continue;
                                }
                            }
                            Err(_) => {
                                let msg = "User declined to run this command.";
                                messages.push(Message::tool_result(&tc.id, msg));
                                stats.tool_uses += 1;
                                traj.record_tool("bash", cmd, 0, false, 0);
                                continue;
                            }
                        }
                    }
                }
            }

            // Probe-first for probeable tools
            if do_probe_first && tools::probe::is_probeable(&tc.name) {
                if let Some(probe_result) = tools::probe::probe(&tc.name, &tc.arguments).await {
                    _did_probe = true;
                    match probe_result {
                        tools::probe::ProbeResult::Pass { ref detail, duration_ms } => {
                            render::probe_result(true, detail, duration_ms);
                        }
                        tools::probe::ProbeResult::Fail { ref detail, duration_ms } => {
                            render::probe_result(false, detail, duration_ms);
                            render::tool_result_box(&tc.name, &summary, detail, duration_ms, true);
                            messages.push(Message::tool_result(&tc.id, detail));
                            stats.tool_uses += 1;
                            traj.record_tool(&tc.name, &summary, duration_ms, false, 0);
                            continue;
                        }
                        tools::probe::ProbeResult::NotApplicable => {}
                    }
                }
            }

            let tool_spinner =
                render::Spinner::start(&format!("Running {}...", tc.name));
            let tool_start = Instant::now();
            let result = tools::execute(&tc.name, &tc.arguments).await;
            let tool_ms = tool_start.elapsed().as_millis();
            tool_spinner.stop();

            stats.tool_uses += 1;

            match &result {
                Ok(output) => {
                    render::tool_result_box(
                        &tc.name, &summary, output, tool_ms, false,
                    );
                    messages.push(Message::tool_result(&tc.id, output));
                    traj.record_tool(&tc.name, &summary, tool_ms, true, output.len());

                    if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                        let result_preview = &output[..output.len().min(200)];
                        action_logger.log(&tc.name, &summary, true, result_preview);
                    }
                }
                Err(e) => {
                    let err_msg = e.to_string();
                    render::tool_result_box(
                        &tc.name, &summary, &err_msg, tool_ms, true,
                    );
                    messages.push(Message::tool_result(&tc.id, &err_msg));
                    traj.record_tool(&tc.name, &summary, tool_ms, false, 0);

                    if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                        let err_preview = &err_msg[..err_msg.len().min(200)];
                        action_logger.log(&tc.name, &summary, false, err_preview);
                    }
                }
            }
        }
    }
}

fn stats_summary(stats: &RunStats, elapsed: f64) -> String {
    let tokens = stats.tokens_sent + stats.tokens_received;
    let tok_str = if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    };
    format!(
        "{} tools · {tok_str} tokens · {elapsed:.0}s · ${:.4}",
        stats.tool_uses, stats.cost
    )
}

// === Phase 4: Bandit updates ===

fn update_bandits(
    base: &Path,
    traj: &trajectory::Trajectory,
    features: &crate::learning::bandit::RequestFeatures,
) {
    let mut bandits = BanditStore::load(&base);
    let reward = traj.rewards.total;

    // Update Thompson Sampling bandits
    let spawned = traj.sub_agents_spawned > 0;
    bandits.update_spawn(&traj.request_type, spawned, reward);

    let loaded_skill = !traj.skills_loaded.is_empty();
    bandits.update_skill(&traj.request_type, loaded_skill, reward);

    // Update probe-first bandit
    let used_probeable = traj.tool_calls.iter().any(|tc| crate::tools::probe::is_probeable(&tc.tool));
    if used_probeable {
        let had_probeable_errors = traj.tool_calls.iter()
            .filter(|tc| crate::tools::probe::is_probeable(&tc.tool))
            .any(|tc| !tc.success);
        let probe_reward = if had_probeable_errors { reward * 0.5 } else { reward };
        let probed = bandits.should_probe_first(&traj.request_type).unwrap_or(false);
        bandits.update_probe_first(&traj.request_type, probed, probe_reward);
    }

    // Phase C: Update contextual bandits (LinUCB)
    bandits.update_spawn_contextual(&traj.request_type, features, spawned, reward);
    bandits.update_skill_contextual(&traj.request_type, features, loaded_skill, reward);

    // Phase C: Update contextual probe bandit
    if used_probeable {
        let had_probeable_errors = traj.tool_calls.iter()
            .filter(|tc| crate::tools::probe::is_probeable(&tc.tool))
            .any(|tc| !tc.success);
        let probe_reward = if had_probeable_errors { reward * 0.5 } else { reward };
        let probed = bandits.should_probe_first(&traj.request_type).unwrap_or(false);
        bandits.update_probe_first_contextual(&traj.request_type, features, probed, probe_reward);
    }

    bandits.save(base);
}

/// Re-aggregate learned patterns every ~20 trajectories.
/// Also triggers Phase A distillation and Phase 4 skill synthesis.
fn maybe_reaggregate(base: &Path) {
    let dir = base.join("memory/trajectories");
    if !dir.exists() {
        return;
    }

    let count = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .count();

    // Reaggregate every 20 trajectories (check via count % 20)
    if count > 0 && count % 20 == 0 {
        crate::learning::learned::aggregate(base);
    }
}

/// Phase 4: Check if any request types are ready for skill synthesis.
/// Called after trajectory save, alongside distillation.
async fn maybe_synthesize_skill(config: &Config, base: &Path, request_type: &str) {
    if crate::learning::synthesis::should_synthesize_skill(base, request_type) {
        if let Some(_content) = crate::learning::synthesis::synthesize_skill(config, base, request_type).await {
            tracing::info!(
                request_type,
                "Auto-synthesized new skill from high-scoring trajectories"
            );
        }
    }
}

/// Phase A: Trigger insight distillation for a request type if enough new data.
/// Phase B: Reflect on failures for verbal RL.
/// Called after trajectory save.
async fn maybe_distill(config: &Config, base: &Path, trajectory: &trajectory::Trajectory) {
    // Phase A: Distill insights from trajectory groups
    if crate::learning::distill::should_distill(base, &trajectory.request_type) {
        if let Some(insights) = crate::learning::distill::distill_insights(config, base, &trajectory.request_type).await {
            tracing::debug!(
                request_type = trajectory.request_type,
                count = insights.len(),
                "Distilled new insights"
            );
        }
    }

    // Phase B: Reflect on failures
    if crate::learning::distill::should_reflect(trajectory) {
        if let Some(reflection) = crate::learning::distill::reflect_on_failure(config, base, trajectory).await {
            tracing::debug!(
                request_type = trajectory.request_type,
                wrong = reflection.what_went_wrong,
                "Reflected on failure"
            );
        }
    }
}

/// Run the agent headlessly (no REPL, no terminal interaction).
/// Used by the scheduler daemon for automated task execution.
/// Returns the accumulated text output and run stats.
pub async fn run_headless(config: &Config, command: &str) -> Result<(String, RunStats)> {
    let result = run_sub_agent(config, command, None).await?;
    Ok((result.output, result.stats))
}

// === Sub-agent execution (fully buffered, no terminal output) ===

const SUB_AGENT_SYSTEM: &str = r#"You are a focused sub-agent executing a specific task. You have access to tools (bash, read_file, write_file, list_files, clickhouse_query, schema_discover, web_search, web_fetch, load_skill, think, reflect) but NOT ask_user or spawn_agent.

Execute the task efficiently. Return your findings as clear, structured text. Do not ask questions — work with what you have. If something is ambiguous, make the most reasonable assumption and note it.

Follow all safety rules: database queries are read-only (SELECT only, always LIMIT, always timeout). No secrets in output."#;

/// Run a sub-agent with its own message history.
/// All output is buffered — nothing prints to the terminal.
async fn run_sub_agent(
    config: &Config,
    task: &str,
    context: Option<&str>,
) -> Result<SubAgentResult> {
    let tool_defs = tools::sub_agent_definitions();
    let mut stats = RunStats {
        tokens_sent: 0,
        tokens_received: 0,
        cache_read: 0,
        cache_write: 0,
        tool_uses: 0,
        duration_secs: 0.0,
        cost: 0.0,
    };
    let mut tools_used: Vec<String> = Vec::new();

    let mut messages = vec![Message::system(SUB_AGENT_SYSTEM)];

    let user_msg = match context {
        Some(ctx) => format!("{task}\n\n--- Context ---\n{ctx}"),
        None => task.to_string(),
    };
    messages.push(Message::user(&user_msg));

    let mut accumulated_text = String::new();
    let max_turns: u32 = 15;

    for _turn in 0..max_turns {
        let (response, truncated) =
            llm::stream_chat(config, &messages, &tool_defs, &mut |text| {
                accumulated_text.push_str(text);
            })
            .await?;

        stats.tokens_sent += response.usage.prompt_tokens;
        stats.tokens_received += response.usage.completion_tokens;
        stats.cache_read += response.usage.cache_read_tokens;
        stats.cache_write += response.usage.cache_write_tokens;
        stats.cost += llm::estimate_cost(&config.default_model, &response.usage);

        if response.tool_calls.is_empty() {
            if truncated {
                messages.push(Message::Assistant(response));
                messages.push(Message::user("Continue."));
                continue;
            }
            return Ok(SubAgentResult {
                output: accumulated_text,
                stats,
                tools_used,
            });
        }

        // Execute tools (silently — no render calls)
        let tool_calls = response.tool_calls.clone();
        messages.push(Message::Assistant(response));

        for tc in &tool_calls {
            // Blocked tools in sub-agent context
            if tc.name == "ask_user" || tc.name == "spawn_agent" {
                messages.push(Message::tool_result(
                    &tc.id,
                    &format!("{} is not available in sub-agent context", tc.name),
                ));
                continue;
            }

            // think/reflect — execute silently
            if tc.name == "think" || tc.name == "reflect" {
                match tools::execute(&tc.name, &tc.arguments).await {
                    Ok(output) => messages.push(Message::tool_result(&tc.id, &output)),
                    Err(e) => {
                        messages.push(Message::tool_result(&tc.id, &e.to_string()))
                    }
                }
                stats.tool_uses += 1;
                continue;
            }

            // Safety check for bash
            if tc.name == "bash" {
                if let Ok(args) =
                    serde_json::from_str::<serde_json::Value>(&tc.arguments)
                {
                    if let Some(cmd) = args["command"].as_str() {
                        if let Some(violation) = safety::check_sql(cmd) {
                            messages
                                .push(Message::tool_result(&tc.id, &violation));
                            stats.tool_uses += 1;
                            continue;
                        }
                    }
                }
            }

            // Execute the tool (buffered — no terminal output)
            tools_used.push(tc.name.clone());
            match tools::execute(&tc.name, &tc.arguments).await {
                Ok(output) => {
                    messages.push(Message::tool_result(&tc.id, &output));
                }
                Err(e) => {
                    messages.push(Message::tool_result(&tc.id, &e.to_string()));
                }
            }
            stats.tool_uses += 1;
        }
    }

    // Hit max turns
    if accumulated_text.is_empty() {
        accumulated_text =
            "(sub-agent reached max turns without final output)".to_string();
    }
    Ok(SubAgentResult {
        output: accumulated_text,
        stats,
        tools_used,
    })
}
