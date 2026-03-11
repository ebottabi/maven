use crate::learning::bandit::BanditStore;
use crate::learning::trajectory::{self, TrajectoryBuilder};
use crate::config::Config;
use crate::error::{AgentError, Result};
use crate::llm;
use crate::render;
use crate::safety;
use crate::tools;
use crate::events::{ArtifactType, UiEvent, SubAgentStatus as TuiSubAgentStatus};
use crate::types::*;
use futures::stream::FuturesUnordered;
use futures::StreamExt;
use std::path::Path;
use std::pin::Pin;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot};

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
    _tools_used: Vec<String>,
}

pub async fn run(
    config: &Config,
    messages: &mut Vec<Message>,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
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
    let mut retries_left: u32 = 2;
    let mut plan_emitted = false;
    let mut artifact_versions: std::collections::HashMap<String, u32> = std::collections::HashMap::new();

    let request_preview = if user_request.len() > 100 {
        format!("{}...", &user_request[..97])
    } else {
        user_request.to_string()
    };
    tracing::info!(
        request = %request_preview,
        messages = messages.len(),
        tool_count = tool_defs.len(),
        "Agent: run starting"
    );

    let _ = ui_tx.send(UiEvent::Info("Initializing agent...".into()));

    // Load safety limits and create trackers
    let limits_config = crate::safety::limits::LimitsConfig::load(&base);
    tracing::debug!(
        daily_spend = limits_config.daily_spend_usd,
        rate_limits = ?limits_config.rate_limits.len(),
        "Agent: safety limits loaded"
    );
    let spending = crate::safety::limits::SpendingTracker::new(limits_config.daily_spend_usd);
    let rate_limiter = crate::safety::limits::RateLimiter::new(limits_config.rate_limits.clone());
    let action_logger = crate::safety::action_log::ActionLogger::new(&base);

    // Fast keyword classification — no API call, no latency
    let request_type = trajectory::classify_request_fast(user_request);
    tracing::info!(request_type = %request_type, "Agent: request classified");
    let _ = ui_tx.send(UiEvent::Info(format!("Classified as: {request_type}")));

    // === Enforced think (code-level) ===
    // Emit a minimal thinking event before any tool calls for multi-step tasks.
    let forced_thought = format!(
        "Planning approach and potential risks for: {}",
        if user_request.len() > 120 { format!("{}...", &user_request[..117]) } else { user_request.to_string() }
    );
    let _ = ui_tx.send(UiEvent::ThinkingDelta(forced_thought.clone()));
    let _ = ui_tx.send(UiEvent::ThinkingEnd { duration_ms: 0, summary: Some("Planning approach".into()) });

    // Phase 1: Start trajectory tracking
    let mut traj = TrajectoryBuilder::new(user_request, &request_type);

    // Phase 4: Load bandits for decision-making
    let bandits = BanditStore::load(&base);
    tracing::debug!("Agent: bandit store loaded");
    let _ = ui_tx.send(UiEvent::Info("Loading experience & bandits...".into()));

    // Phase C: Extract request features for contextual bandits
    let request_features = crate::learning::bandit::RequestFeatures::extract(user_request);
    tracing::debug!(features = ?request_features, "Agent: request features extracted");

    // === Bandit decision 1: Auto-load skill ===
    let mut auto_loaded_skill = false;
    let skill_decision = bandits.should_load_skill_contextual(&request_type, &request_features);
    tracing::debug!(decision = ?skill_decision, request_type = %request_type, "Agent: bandit skill decision");
    if let Some(true) = skill_decision {
        if let Some((skill_name, avg_score)) =
            crate::learning::experience::best_skill_for_type(&base, &request_type)
        {
            let skill_content = tools::resolve_skill_path(&skill_name)
                .and_then(|p| std::fs::read_to_string(&p).ok());
            if let Some(skill_content) = skill_content {
                tracing::info!(
                    skill = %skill_name,
                    avg_score = %format!("{:.2}", avg_score),
                    request_type = %request_type,
                    "Agent: auto-loading skill based on bandit decision"
                );
                if let Some(last_msg) = messages.last_mut() {
                    if let Message::User(u) = last_msg {
                        u.content = format!(
                            "{}\n\n---\n[Auto-loaded /{} skill based on past success for {} tasks. Follow this methodology:]\n\n{}",
                            u.content, skill_name, request_type, skill_content
                        );
                    }
                }
                let _ = ui_tx.send(UiEvent::BanditAction {
                    action: format!("/{skill_name}"),
                    confidence: avg_score * 100.0,
                });
                traj.record_skill(&skill_name);
                auto_loaded_skill = true;
            }
        }
    }
    let _ = auto_loaded_skill;

    // === Bandit decision 2: Probe-first flag ===
    let do_probe_first = bandits.should_probe_first_contextual(&request_type, &request_features).unwrap_or(false);
    tracing::debug!(probe_first = do_probe_first, "Agent: bandit probe decision");
    let mut _did_probe = false;

    // === Enforced pre-plan pass (code-level enforcement) ===
    if !plan_emitted {
        if let Some(system_msg) = messages.first().cloned() {
            if let Some(steps) = generate_plan_prepass(config, system_msg, user_request).await {
                let _ = ui_tx.send(UiEvent::PlanStart { steps });
                plan_emitted = true;
            }
        }
    }

    loop {
        turn += 1;
        tracing::info!(
            turn,
            messages = messages.len(),
            tokens_sent = stats.tokens_sent,
            tokens_recv = stats.tokens_received,
            tool_uses = stats.tool_uses,
            cost = %format!("{:.4}", stats.cost),
            "Agent: === turn {} starting ===",
            turn
        );

        // Checkpoint: pause every N turns to let user decide
        if config.checkpoint_interval > 0
            && turn > 1
            && (turn - 1) % config.checkpoint_interval == 0
        {
            tracing::info!(turn, interval = config.checkpoint_interval, "Agent: checkpoint triggered");
            let summary = stats_summary(&stats, run_start.elapsed().as_secs_f64());
            let (resp_tx, resp_rx) = oneshot::channel();
            let _ = ui_tx.send(UiEvent::Checkpoint {
                turns: turn - 1,
                summary,
                response_tx: resp_tx,
            });
            match resp_rx.await {
                Ok(true) => {
                    tracing::info!(turn, "Agent: checkpoint — user chose to continue");
                }
                _ => {
                    tracing::info!(turn, "Agent: checkpoint — user stopped");
                    let trajectory = traj.finish(
                        stats.tokens_sent + stats.tokens_received,
                        stats.cost,
                        run_start.elapsed().as_secs_f64(),
                        "user_stopped",
                    );
                    trajectory::save(&trajectory, &base);
                    update_bandits(&base, &trajectory, &request_features);
                    let _ = ui_tx.send(UiEvent::Info("Stopped.".into()));
                    return Ok(stats);
                }
            }
        }

        // Auto-compact if context pressure is high (>80% of window)
        let total_tokens = stats.tokens_sent + stats.tokens_received;
        let context_pct = total_tokens as f64 / config.context_window as f64;
        if total_tokens > (config.context_window as f64 * 0.80) as u64 && messages.len() > 6 {
            let before = messages.len();
            tracing::warn!(
                turn,
                context_pct = %format!("{:.1}%", context_pct * 100.0),
                total_tokens,
                context_window = config.context_window,
                messages_before = before,
                "Agent: context pressure high, auto-compacting"
            );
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
            tracing::info!(
                removed,
                remaining = messages.len(),
                "Agent: compaction complete"
            );
            let _ = ui_tx.send(UiEvent::Info(
                format!("Compacted: {removed} removed, {} left", messages.len()),
            ));
        }

        // Check spending limit before LLM call
        if let Err(msg) = spending.check() {
            tracing::error!(
                turn,
                cost = %format!("{:.4}", stats.cost),
                error = %msg,
                "Agent: spending limit exceeded"
            );
            let _ = ui_tx.send(UiEvent::Error(msg.clone()));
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

        tracing::info!(turn, model = %config.default_model, "Agent: calling LLM");
        if turn == 1 {
            let _ = ui_tx.send(UiEvent::Info(format!("Calling {}...", config.default_model)));
        }
        let _ = ui_tx.send(UiEvent::StreamStart);
        let mut first_token = true;
        let ttft_start = Instant::now();
        let mut ttft_ms: u128 = 0;
        let mut had_text_output = false;
        let mut stream_text = String::new();
        let mut in_plan_block = false;

        llm::reset_cancel();

        // Start the HTTP stream
        let stream_result = llm::prepare_stream(config, messages, &tool_defs).await;
        let mut byte_stream = match stream_result {
            Ok(s) => {
                tracing::debug!(turn, "Agent: LLM stream connected");
                s
            }
            Err(e) => {
                tracing::error!(turn, error = %e, "Agent: LLM stream failed to connect");
                let _ = ui_tx.send(UiEvent::StreamEnd { had_text: false });
                return Err(e);
            }
        };

        let mut processor = llm::StreamProcessor::new(&config.default_model);

        // FuturesUnordered for early tool execution
        type EarlyToolFuture = Pin<Box<dyn std::future::Future<Output = (ToolCall, crate::error::Result<String>, u128)>>>;
        let mut early_tool_futs: FuturesUnordered<EarlyToolFuture> = FuturesUnordered::new();
        let mut early_results: Vec<(ToolCall, crate::error::Result<String>, u128)> = Vec::new();

        let interactive_tools = ["bash", "ask_user", "think", "reflect", "spawn_agent"];

        // === Main select! loop: stream + tool execution interleaved ===
        let stream_error: Option<AgentError> = loop {
            tokio::select! {
                biased;

                chunk = byte_stream.next() => {
                    match chunk {
                        Some(Ok(bytes)) => {
                            let feed_result = processor.feed(&bytes, &mut |text| {
                                if first_token {
                                    ttft_ms = ttft_start.elapsed().as_millis();
                                    first_token = false;
                                }
                                if !text.is_empty() {
                                    had_text_output = true;
                                    // Accumulate streaming text to detect <plan> blocks early.
                                    if !plan_emitted {
                                        stream_text.push_str(text);
                                        // Keep buffer bounded to avoid unbounded growth.
                                        if let Some(start) = stream_text.find("<plan>") {
                                            if stream_text.len() - start > 20000 {
                                                stream_text = stream_text[start..].to_string();
                                            }
                                        } else if stream_text.len() > 20000 {
                                            let cut = stream_text.len() - 20000;
                                            stream_text = stream_text[cut..].to_string();
                                        }
                                        if stream_text.contains("</plan>") {
                                            if let Some(plan_steps) = parse_plan_block(&stream_text) {
                                                let _ = ui_tx.send(UiEvent::PlanStart { steps: plan_steps });
                                                plan_emitted = true;
                                            }
                                        }
                                    }
                                    // Filter out <plan>...</plan> from user-visible streaming text
                                    let filtered = filter_plan_text_chunk(text, &mut in_plan_block);
                                    if !filtered.is_empty() {
                                        let _ = ui_tx.send(UiEvent::TextDelta(filtered));
                                    }
                                }
                            });

                            if let Err(e) = feed_result {
                                break Some(e);
                            }

                            // Check for newly completed tool calls — start executing immediately
                            for tc in processor.take_ready_tools() {
                                if !interactive_tools.contains(&tc.name.as_str()) {
                                    let _ = ui_tx.send(UiEvent::ToolStart {
                                        name: tc.name.clone(),
                                        args_summary: render::tool_args_summary(&tc.name, &tc.arguments),
                                    });
                                    let tc_clone = tc.clone();
                                    early_tool_futs.push(Box::pin(async move {
                                        let start = Instant::now();
                                        let result = tools::execute(&tc_clone.name, &tc_clone.arguments).await;
                                        let ms = start.elapsed().as_millis();
                                        (tc_clone, result, ms)
                                    }));
                                }
                            }

                            if processor.is_done() {
                                break None;
                            }
                        }
                        Some(Err(e)) => {
                            break Some(AgentError::Provider(format!("Stream error: {e}")));
                        }
                        None => {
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

        let stream_elapsed = ttft_start.elapsed().as_millis();
        tracing::info!(
            turn,
            stream_ms = stream_elapsed,
            ttft_ms,
            had_text = had_text_output,
            early_tools = early_results.len(),
            "Agent: LLM stream ended"
        );
        let _ = ui_tx.send(UiEvent::StreamEnd { had_text: had_text_output });

        // Drain any remaining early tool futures
        while let Some(result) = early_tool_futs.next().await {
            early_results.push(result);
        }

        // Handle stream errors / cancellation
        if let Some(err) = stream_error {
            if matches!(err, AgentError::Cancelled) {
                tracing::info!(turn, "Agent: cancelled by user during streaming");
                let _ = ui_tx.send(UiEvent::Info("(cancelled)".into()));
                let trajectory = traj.finish(
                    stats.tokens_sent + stats.tokens_received,
                    stats.cost,
                    run_start.elapsed().as_secs_f64(),
                    "cancelled",
                );
                trajectory::save(&trajectory, &base);
                return Err(AgentError::Cancelled);
            }

            // Retry transient provider errors (e.g. Cerebras "server_error") up to 2 times
            if matches!(&err, AgentError::Provider(_)) && retries_left > 0 {
                retries_left -= 1;
                let wait_secs = (3 - retries_left as u64) * 2; // 2s, 4s
                tracing::warn!(
                    turn,
                    error = %err,
                    retries_left,
                    wait_secs,
                    "Agent: provider error, retrying after backoff"
                );
                let _ = ui_tx.send(UiEvent::Info(format!(
                    "Provider error, retrying in {wait_secs}s... ({retries_left} retries left)"
                )));
                tokio::time::sleep(std::time::Duration::from_secs(wait_secs)).await;
                continue; // retry the current turn
            }

            tracing::error!(turn, error = %err, "Agent: stream error (no retries left)");
            return Err(err);
        }

        let (response, truncated) = processor.finish();
        retries_left = 2; // reset retries on successful stream

        // Accumulate stats
        stats.tokens_sent += response.usage.prompt_tokens;
        stats.tokens_received += response.usage.completion_tokens;
        stats.cache_read += response.usage.cache_read_tokens;
        stats.cache_write += response.usage.cache_write_tokens;
        let call_cost = llm::estimate_cost(&config.default_model, &response.usage);
        stats.cost += call_cost;

        tracing::info!(
            turn,
            prompt_tokens = response.usage.prompt_tokens,
            completion_tokens = response.usage.completion_tokens,
            cache_read = response.usage.cache_read_tokens,
            cache_write = response.usage.cache_write_tokens,
            call_cost = %format!("{:.4}", call_cost),
            cumulative_cost = %format!("{:.4}", stats.cost),
            tool_calls = response.tool_calls.len(),
            truncated,
            "Agent: turn {} LLM response received",
            turn
        );

        if let Err(msg) = spending.record_spend(call_cost) {
            tracing::warn!(cost = %format!("{:.4}", call_cost), warning = %msg, "Agent: spending warning");
            let _ = ui_tx.send(UiEvent::Info(format!("Warning: {msg}")));
        }

        // No tool calls — check if done or truncated
        if response.tool_calls.is_empty() {
            if truncated {
                tracing::info!(turn, "Agent: response truncated (max_tokens), continuing");
                let _ = ui_tx.send(UiEvent::Info("(continuing...)".into()));
                messages.push(Message::Assistant(response));
                messages.push(Message::user("Continue from where you left off. Do not repeat what you already said."));
                continue;
            }
            tracing::info!(turn, "Agent: no tool calls, completing");
            messages.push(Message::Assistant(response));
            stats.duration_secs = run_start.elapsed().as_secs_f64();
            let _ = ui_tx.send(UiEvent::TurnSummary {
                tokens_sent: stats.tokens_sent,
                tokens_recv: stats.tokens_received,
                cache_read: stats.cache_read,
                tool_uses: stats.tool_uses,
                duration_secs: stats.duration_secs,
                cost: stats.cost,
            });

            let trajectory = traj.finish(
                stats.tokens_sent + stats.tokens_received,
                stats.cost,
                stats.duration_secs,
                "completed",
            );
            tracing::info!(
                turns = turn,
                tokens_sent = stats.tokens_sent,
                tokens_recv = stats.tokens_received,
                cache_read = stats.cache_read,
                tool_uses = stats.tool_uses,
                cost = %format!("${:.4}", stats.cost),
                duration = %format!("{:.1}s", stats.duration_secs),
                request_type = %request_type,
                reward = %format!("{:.3}", trajectory.rewards.total),
                "Agent: === run completed ==="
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
        let tool_names: Vec<&str> = tool_calls.iter().map(|tc| tc.name.as_str()).collect();
        tracing::info!(
            turn,
            count = num_tools,
            tools = ?tool_names,
            "Agent: processing tool calls"
        );
        // Strip <plan> blocks from assistant content before persisting/returning.
        let mut cleaned = response.clone();
        if let Some(text) = cleaned.content.clone() {
            let stripped = strip_plan_blocks(&text);
            cleaned.content = Some(stripped);
        }
        messages.push(Message::Assistant(cleaned));

        // Detect <plan> block in assistant text (Sprint 3: planning)
        // Only emit once per run — plans can appear on any turn, not just the first.
        if !plan_emitted {
            if let Some(text) = messages.last()
                .and_then(|m| match m { Message::Assistant(a) => a.content.clone(), _ => None })
            {
                if let Some(plan_steps) = parse_plan_block(&text) {
                    let _ = ui_tx.send(UiEvent::PlanStart { steps: plan_steps });
                    plan_emitted = true;
                }
            }
        }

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
                    let _ = ui_tx.send(UiEvent::ToolResult {
                        name: tc.name.clone(),
                        output: output.clone(),
                        duration_ms: *tool_ms,
                        is_error: false,
                    });
                    maybe_emit_artifact(&tc.name, &tc.arguments, output, false, &ui_tx, &mut artifact_versions);
                    messages.push(Message::tool_result(&tc.id, output));
                    traj.record_tool(&tc.name, &summary, *tool_ms, true, output.len());

                    if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                        let preview = &output[..output.len().min(200)];
                        action_logger.log(&tc.name, &summary, true, preview);
                    }
                }
                Err(e) => {
                    let err_msg = e.to_string();
                    let _ = ui_tx.send(UiEvent::ToolResult {
                        name: tc.name.clone(),
                        output: err_msg.clone(),
                        duration_ms: *tool_ms,
                        is_error: true,
                    });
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
                continue;
            }
            if tc.name == "spawn_agent" {
                spawn_calls.push(tc);
            } else if interactive_tools.contains(&tc.name.as_str()) {
                interactive_batch.push((idx, tc));
            } else {
                remaining_parallel.push(tc);
            }
        }

        tracing::debug!(
            turn,
            early = early_results.len(),
            parallel = remaining_parallel.len(),
            spawn = spawn_calls.len(),
            interactive = interactive_batch.len(),
            "Agent: tool call classification"
        );

        // === Run remaining non-interactive tools in parallel ===
        if !remaining_parallel.is_empty() {
            let mut parallel_tasks: Vec<(&ToolCall, String)> = Vec::new();

            for tc in &remaining_parallel {
                let summary = render::tool_args_summary(&tc.name, &tc.arguments);

                if let Err(msg) = rate_limiter.check_and_increment(&tc.name) {
                    let _ = ui_tx.send(UiEvent::ToolBlocked {
                        name: tc.name.clone(),
                        reason: msg.clone(),
                    });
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

                let _ = ui_tx.send(UiEvent::ToolStart {
                    name: tc.name.clone(),
                    args_summary: summary.clone(),
                });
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
                            let _ = ui_tx.send(UiEvent::ToolResult {
                                name: tc.name.clone(),
                                output: output.clone(),
                                duration_ms: tool_ms,
                                is_error: false,
                            });
                            maybe_emit_artifact(&tc.name, &tc.arguments, &output, false, &ui_tx, &mut artifact_versions);
                            messages.push(Message::tool_result(&tc.id, &output));
                            traj.record_tool(&tc.name, summary, tool_ms, true, output.len());

                            if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                                let preview = &output[..output.len().min(200)];
                                action_logger.log(&tc.name, summary, true, preview);
                            }
                        }
                        Err(e) => {
                            let err_msg = e.to_string();
                            let _ = ui_tx.send(UiEvent::ToolResult {
                                name: tc.name.clone(),
                                output: err_msg.clone(),
                                duration_ms: tool_ms,
                                is_error: true,
                            });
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
            tracing::info!(turn, count = spawn_calls.len(), "Agent: spawning sub-agents");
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
            let _ = ui_tx.send(UiEvent::SubAgentStart { tasks: task_names });

            let ui_tx_sub = ui_tx.clone();
            let futs: Vec<_> = spawn_tasks
                .iter()
                .enumerate()
                .map(|(agent_idx, (_, task, context))| {
                    let ui_tx_inner = ui_tx_sub.clone();
                    async move {
                        let start = Instant::now();
                        let result = run_sub_agent(config, task, context.as_deref(), Some(ui_tx_inner.clone())).await;
                        let duration_ms = start.elapsed().as_millis();
                        match &result {
                            Ok(sub) => {
                                let tokens = sub.stats.tokens_sent + sub.stats.tokens_received;
                                let _ = ui_tx_inner.send(UiEvent::SubAgentUpdate {
                                    index: agent_idx,
                                    status: TuiSubAgentStatus::Done {
                                        tool_uses: sub.stats.tool_uses as usize,
                                        tokens,
                                        duration_ms,
                                    },
                                });
                            }
                            Err(e) => {
                                let _ = ui_tx_inner.send(UiEvent::SubAgentUpdate {
                                    index: agent_idx,
                                    status: TuiSubAgentStatus::Error(e.to_string()),
                                });
                            }
                        }
                        result
                    }
                })
                .collect();

            let results = futures::future::join_all(futs).await;
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let _ = ui_tx.send(UiEvent::SubAgentDone);

            for (i, result) in results.into_iter().enumerate() {
                let (tc_id, task_desc, _) = &spawn_tasks[i];
                stats.tool_uses += 1;
                traj.record_tool("spawn_agent", &spawn_tasks[i].1, 0, true, 0);

                match result {
                    Ok(sub) => {
                        tracing::info!(
                            turn,
                            agent_index = i,
                            task = %task_desc,
                            tokens = sub.stats.tokens_sent + sub.stats.tokens_received,
                            tool_uses = sub.stats.tool_uses,
                            cost = %format!("{:.4}", sub.stats.cost),
                            output_len = sub.output.len(),
                            "Agent: sub-agent completed"
                        );
                        stats.tokens_sent += sub.stats.tokens_sent;
                        stats.tokens_received += sub.stats.tokens_received;
                        stats.cache_read += sub.stats.cache_read;
                        stats.cache_write += sub.stats.cache_write;
                        stats.tool_uses += sub.stats.tool_uses;
                        stats.cost += sub.stats.cost;
                        messages.push(Message::tool_result(tc_id, &sub.output));
                    }
                    Err(e) => {
                        tracing::error!(turn, agent_index = i, task = %task_desc, error = %e, "Agent: sub-agent failed");
                        messages.push(Message::tool_result(tc_id, &format!("Sub-agent error: {e}")));
                    }
                }
            }
        }

        // === Sequential: interactive tools (bash, ask_user, think, reflect) ===
        for (_idx, tc) in interactive_batch {
            let summary = render::tool_args_summary(&tc.name, &tc.arguments);

            if tc.name == "think" {
                let think_start = Instant::now();
                let args: serde_json::Value =
                    serde_json::from_str(&tc.arguments).unwrap_or_default();
                let thought = args["thought"].as_str().unwrap_or_default();
                // Emit thinking as delta chunks for progressive rendering
                let _ = ui_tx.send(UiEvent::ThinkingDelta(thought.to_string()));
                let duration_ms = think_start.elapsed().as_millis() as u64;
                let summary = thought.lines().next().map(|l| {
                    if l.len() > 80 { format!("{}...", &l[..77]) } else { l.to_string() }
                });
                let _ = ui_tx.send(UiEvent::ThinkingEnd { duration_ms, summary });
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
                let _ = ui_tx.send(UiEvent::Reflect {
                    observation: observation.to_string(),
                    assessment: assessment.to_string(),
                });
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
                let options: Vec<String> = if let Some(arr) = args["options"].as_array() {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                } else if let Some(s) = args["options"].as_str() {
                    // Some models return options as a stringified array, e.g. "[\"yes\", \"no\"]"
                    serde_json::from_str::<Vec<String>>(s).unwrap_or_default()
                } else {
                    Vec::new()
                };

                let (resp_tx, resp_rx) = oneshot::channel();
                let _ = ui_tx.send(UiEvent::AskUser {
                    question: question.to_string(),
                    options: options.clone(),
                    response_tx: resp_tx,
                });

                let answer = match resp_rx.await {
                    Ok(ans) if !ans.is_empty() => ans,
                    Ok(_) => "(no response)".to_string(),
                    Err(_) => "(user skipped)".to_string(),
                };

                messages.push(Message::tool_result(&tc.id, &answer));
                stats.tool_uses += 1;
                traj.record_tool("ask_user", question, 0, true, answer.len());
                continue;
            }

            // === bash: sequential with confirmation ===
            if let Err(msg) = rate_limiter.check_and_increment(&tc.name) {
                let _ = ui_tx.send(UiEvent::ToolBlocked {
                    name: tc.name.clone(),
                    reason: msg.clone(),
                });
                messages.push(Message::tool_result(&tc.id, &msg));
                stats.tool_uses += 1;
                traj.record_tool(&tc.name, &summary, 0, false, 0);
                continue;
            }

            let _ = ui_tx.send(UiEvent::ToolStart {
                name: tc.name.clone(),
                args_summary: summary.clone(),
            });

            if tc.name == "bash" {
                if let Ok(args) = serde_json::from_str::<serde_json::Value>(&tc.arguments) {
                    if let Some(cmd) = args["command"].as_str() {
                        if let Some(violation) = safety::check_sql(cmd) {
                            tracing::warn!(turn, command = %cmd, violation = %violation, "Agent: bash blocked by SQL safety");
                            let _ = ui_tx.send(UiEvent::ToolBlocked {
                                name: tc.name.clone(),
                                reason: violation.clone(),
                            });
                            messages.push(Message::tool_result(&tc.id, &violation));
                            stats.tool_uses += 1;
                            traj.record_tool("bash", cmd, 0, false, 0);
                            continue;
                        }

                        tracing::debug!(turn, command = %cmd, "Agent: bash awaiting user approval");
                        let (resp_tx, resp_rx) = oneshot::channel();
                        let _ = ui_tx.send(UiEvent::BashConfirm {
                            command: cmd.to_string(),
                            response_tx: resp_tx,
                        });

                        match resp_rx.await {
                            Ok(true) => {
                                tracing::info!(turn, command = %cmd, "Agent: bash approved by user");
                            }
                            _ => {
                                tracing::info!(turn, command = %cmd, "Agent: bash denied by user");
                                let msg = "User declined to run this command.";
                                let _ = ui_tx.send(UiEvent::Info(msg.into()));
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
                tracing::debug!(turn, tool = %tc.name, "Agent: running probe before execution");
                if let Some(probe_result) = tools::probe::probe(&tc.name, &tc.arguments).await {
                    _did_probe = true;
                    match probe_result {
                        tools::probe::ProbeResult::Pass { ref detail, duration_ms } => {
                            tracing::debug!(turn, tool = %tc.name, detail = %detail, duration_ms, "Agent: probe passed");
                            let _ = ui_tx.send(UiEvent::Info(
                                format!("probe: OK ({detail}, {}ms)", duration_ms),
                            ));
                        }
                        tools::probe::ProbeResult::Fail { ref detail, duration_ms } => {
                            tracing::warn!(turn, tool = %tc.name, detail = %detail, duration_ms, "Agent: probe failed");
                            let _ = ui_tx.send(UiEvent::Info(
                                format!("probe: FAIL ({detail}, {}ms) — skipping", duration_ms),
                            ));
                            let _ = ui_tx.send(UiEvent::ToolResult {
                                name: tc.name.clone(),
                                output: detail.clone(),
                                duration_ms,
                                is_error: true,
                            });
                            messages.push(Message::tool_result(&tc.id, detail));
                            stats.tool_uses += 1;
                            traj.record_tool(&tc.name, &summary, duration_ms, false, 0);
                            continue;
                        }
                        tools::probe::ProbeResult::NotApplicable => {}
                    }
                }
            }

            let tool_start = Instant::now();
            let result = tools::execute(&tc.name, &tc.arguments).await;
            let tool_ms = tool_start.elapsed().as_millis();

            stats.tool_uses += 1;

            match &result {
                Ok(output) => {
                    let _ = ui_tx.send(UiEvent::ToolResult {
                        name: tc.name.clone(),
                        output: output.clone(),
                        duration_ms: tool_ms,
                        is_error: false,
                    });
                    maybe_emit_artifact(&tc.name, &tc.arguments, output, false, &ui_tx, &mut artifact_versions);
                    messages.push(Message::tool_result(&tc.id, output));
                    traj.record_tool(&tc.name, &summary, tool_ms, true, output.len());

                    if crate::safety::action_log::ActionLogger::is_side_effect_tool(&tc.name) {
                        let result_preview = &output[..output.len().min(200)];
                        action_logger.log(&tc.name, &summary, true, result_preview);
                    }
                }
                Err(e) => {
                    let err_msg = e.to_string();
                    let _ = ui_tx.send(UiEvent::ToolResult {
                        name: tc.name.clone(),
                        output: err_msg.clone(),
                        duration_ms: tool_ms,
                        is_error: true,
                    });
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
    tracing::debug!(
        request_type = %traj.request_type,
        reward = %format!("{:.3}", traj.rewards.total),
        spawned = traj.sub_agents_spawned > 0,
        skills = ?traj.skills_loaded,
        "Agent: updating bandits"
    );
    let mut bandits = BanditStore::load(&base);
    let reward = traj.rewards.total;

    let spawned = traj.sub_agents_spawned > 0;
    bandits.update_spawn(&traj.request_type, spawned, reward);

    let loaded_skill = !traj.skills_loaded.is_empty();
    bandits.update_skill(&traj.request_type, loaded_skill, reward);

    let used_probeable = traj.tool_calls.iter().any(|tc| crate::tools::probe::is_probeable(&tc.tool));
    if used_probeable {
        let had_probeable_errors = traj.tool_calls.iter()
            .filter(|tc| crate::tools::probe::is_probeable(&tc.tool))
            .any(|tc| !tc.success);
        let probe_reward = if had_probeable_errors { reward * 0.5 } else { reward };
        let probed = bandits.should_probe_first(&traj.request_type).unwrap_or(false);
        bandits.update_probe_first(&traj.request_type, probed, probe_reward);
    }

    bandits.update_spawn_contextual(&traj.request_type, features, spawned, reward);
    bandits.update_skill_contextual(&traj.request_type, features, loaded_skill, reward);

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

    if count > 0 && count % 20 == 0 {
        tracing::info!(trajectory_count = count, "Agent: reaggregating learned patterns (every 20)");
        crate::learning::learned::aggregate(base);
    }
}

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

async fn maybe_distill(config: &Config, base: &Path, trajectory: &trajectory::Trajectory) {
    if crate::learning::distill::should_distill(base, &trajectory.request_type) {
        if let Some(insights) = crate::learning::distill::distill_insights(config, base, &trajectory.request_type).await {
            tracing::debug!(
                request_type = trajectory.request_type,
                count = insights.len(),
                "Distilled new insights"
            );
        }
    }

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
pub async fn run_headless(config: &Config, command: &str) -> Result<(String, RunStats)> {
    let result = run_sub_agent(config, command, None, None).await?;
    Ok((result.output, result.stats))
}

// === Sub-agent execution (fully buffered, no terminal output) ===

const SUB_AGENT_SYSTEM: &str = r#"You are a focused sub-agent executing a specific task. You have access to tools (bash, read_file, write_file, list_files, clickhouse_query, schema_discover, web_search, web_fetch, load_skill, think, reflect) but NOT ask_user or spawn_agent.

Execute the task efficiently. Return your findings as clear, structured text. Do not ask questions — work with what you have. If something is ambiguous, make the most reasonable assumption and note it.

Follow all safety rules: database queries are read-only (SELECT only, always LIMIT, always timeout). No secrets in output."#;

async fn run_sub_agent(
    config: &Config,
    task: &str,
    context: Option<&str>,
    ui_tx: Option<tokio::sync::mpsc::UnboundedSender<UiEvent>>,
) -> Result<SubAgentResult> {
    let task_preview = if task.len() > 100 { format!("{}...", &task[..97]) } else { task.to_string() };
    tracing::info!(
        task = %task_preview,
        has_context = context.is_some(),
        "Sub-agent: starting"
    );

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
        tracing::debug!(turn = _turn + 1, max = max_turns, "Sub-agent: LLM call");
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
                tracing::debug!(turn = _turn + 1, "Sub-agent: truncated, continuing");
                messages.push(Message::Assistant(response));
                messages.push(Message::user("Continue."));
                continue;
            }
            tracing::info!(
                turns = _turn + 1,
                tool_uses = stats.tool_uses,
                tokens = stats.tokens_sent + stats.tokens_received,
                cost = %format!("{:.4}", stats.cost),
                output_len = accumulated_text.len(),
                "Sub-agent: completed"
            );
            return Ok(SubAgentResult {
                output: accumulated_text,
                stats,
                _tools_used: tools_used,
            });
        }

        let tool_calls = response.tool_calls.clone();
        messages.push(Message::Assistant(response));

        for tc in &tool_calls {
            if tc.name == "ask_user" || tc.name == "spawn_agent" {
                messages.push(Message::tool_result(
                    &tc.id,
                    &format!("{} is not available in sub-agent context", tc.name),
                ));
                continue;
            }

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

            tools_used.push(tc.name.clone());
            // Emit tool_start event so the frontend can show activity
            if let Some(ref tx) = ui_tx {
                let args_summary = tc.arguments.chars().take(200).collect::<String>();
                let _ = tx.send(UiEvent::ToolStart { name: tc.name.clone(), args_summary });
            }
            let tool_start = std::time::Instant::now();
            match tools::execute(&tc.name, &tc.arguments).await {
                Ok(output) => {
                    let dur = tool_start.elapsed().as_millis();
                    if let Some(ref tx) = ui_tx {
                        let _ = tx.send(UiEvent::ToolResult {
                            name: tc.name.clone(),
                            output: output.chars().take(500).collect(),
                            duration_ms: dur,
                            is_error: false,
                        });
                    }
                    messages.push(Message::tool_result(&tc.id, &output));
                }
                Err(e) => {
                    let dur = tool_start.elapsed().as_millis();
                    if let Some(ref tx) = ui_tx {
                        let _ = tx.send(UiEvent::ToolResult {
                            name: tc.name.clone(),
                            output: e.to_string(),
                            duration_ms: dur,
                            is_error: true,
                        });
                    }
                    messages.push(Message::tool_result(&tc.id, &e.to_string()));
                }
            }
            stats.tool_uses += 1;
        }
    }

    if accumulated_text.is_empty() {
        tracing::warn!("Sub-agent: reached max turns without final output");
        accumulated_text =
            "(sub-agent reached max turns without final output)".to_string();
    } else {
        tracing::info!(
            turns = max_turns,
            tool_uses = stats.tool_uses,
            tokens = stats.tokens_sent + stats.tokens_received,
            cost = %format!("{:.4}", stats.cost),
            "Sub-agent: completed at max turns"
        );
    }
    Ok(SubAgentResult {
        output: accumulated_text,
        stats,
        _tools_used: tools_used,
    })
}

/// Parse a `<plan>` XML block from assistant text into plan steps.
/// Accepts numbered lines like:
/// ```
/// <plan>
/// 1. Read the auth module
/// 2. Identify the bug
/// 3. Fix and test
/// </plan>
/// ```
fn parse_plan_block(text: &str) -> Option<Vec<crate::events::PlanStep>> {
    let start = text.find("<plan>")?;
    let end = text.find("</plan>")?;
    if end <= start { return None; }
    let block = &text[start + 6..end];
    let steps: Vec<crate::events::PlanStep> = block
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .filter_map(|l| {
            // Strip leading number + dot/paren: "1. Do X" or "1) Do X"
            let stripped = l.trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches(|c: char| matches!(c, '.' | ')' | '-' | ' '))
                .trim();
            if stripped.is_empty() { return None; }
            Some(crate::events::PlanStep {
                title: stripped.to_string(),
                description: None,
            })
        })
        .collect();
    if steps.is_empty() { None } else { Some(steps) }
}

/// Strip <plan>...</plan> blocks from text (single or multiple).
fn strip_plan_blocks(text: &str) -> String {
    let mut output = String::new();
    let mut remaining = text;
    loop {
        if let Some(start) = remaining.find("<plan>") {
            output.push_str(&remaining[..start]);
            if let Some(end) = remaining.find("</plan>") {
                remaining = &remaining[end + 7..];
            } else {
                break;
            }
        } else {
            output.push_str(remaining);
            break;
        }
    }
    output.trim().to_string()
}

/// Filter a streaming text chunk, removing content inside <plan>...</plan>.
fn filter_plan_text_chunk(chunk: &str, in_plan: &mut bool) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < chunk.len() {
        if !*in_plan {
            if let Some(start) = chunk[i..].find("<plan>") {
                out.push_str(&chunk[i..i + start]);
                i += start + "<plan>".len();
                *in_plan = true;
            } else {
                out.push_str(&chunk[i..]);
                break;
            }
        } else {
            if let Some(end) = chunk[i..].find("</plan>") {
                i += end + "</plan>".len();
                *in_plan = false;
            } else {
                break;
            }
        }
    }
    out
}

/// Pre-pass: ask the model for a <plan> block only (no tools).
async fn generate_plan_prepass(
    config: &Config,
    system_msg: Message,
    user_request: &str,
) -> Option<Vec<crate::events::PlanStep>> {
    let mut collected = String::new();
    let mut on_text = |t: &str| {
        collected.push_str(t);
    };

    let prompt = format!(
        "You MUST output only a <plan>...</plan> block with 3-7 numbered steps. \
No other text. Do NOT call tools. Task:\n{}",
        user_request
    );

    let messages = vec![system_msg, Message::user(&prompt)];
    let tools: Vec<ToolDef> = Vec::new();

    match llm::stream_chat(config, &messages, &tools, &mut on_text).await {
        Ok((assistant, _truncated)) => {
            let text = assistant.content.unwrap_or_else(|| collected);
            parse_plan_block(&text)
        }
        Err(_) => None,
    }
}

/// Minimum number of lines for a tool output to qualify as an artifact.
const ARTIFACT_MIN_LINES: usize = 10;

/// Check if a tool result qualifies as an artifact and emit the event.
/// Returns true if an artifact was emitted.
fn maybe_emit_artifact(
    tool_name: &str,
    args: &str,
    _output: &str,
    is_error: bool,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
    versions: &mut std::collections::HashMap<String, u32>,
) -> bool {
    if is_error { return false; }

    // Only write_file and code_edit produce artifacts
    let file_path = match tool_name {
        "write_file" => {
            let parsed: serde_json::Value = serde_json::from_str(args).unwrap_or_default();
            parsed["path"].as_str().map(|s| s.to_string())
        }
        "code_edit" => {
            let parsed: serde_json::Value = serde_json::from_str(args).unwrap_or_default();
            parsed["file_path"].as_str().map(|s| s.to_string())
        }
        _ => return false,
    };

    let file_path = match file_path {
        Some(p) => p,
        None => return false,
    };

    // Extract extension
    let ext = match Path::new(&file_path).extension().and_then(|e| e.to_str()) {
        Some(e) => e.to_lowercase(),
        None => return false,
    };

    // Check if this extension maps to an artifact type
    let artifact_type = match ArtifactType::from_extension(&ext) {
        Some(t) => t,
        None => return false,
    };

    // For write_file, we need to get the actual content from args
    // For code_edit, the output is just a confirmation — we'd need to read the file
    let content = if tool_name == "write_file" {
        let parsed: serde_json::Value = serde_json::from_str(args).unwrap_or_default();
        parsed["content"].as_str().unwrap_or_default().to_string()
    } else {
        // code_edit: output typically says "Edited file" — not useful as artifact content
        // Skip code_edit for now; artifacts come from write_file
        return false;
    };

    // Minimum content threshold
    if content.lines().count() < ARTIFACT_MIN_LINES {
        return false;
    }

    let language = ArtifactType::language_from_extension(&ext);
    let title = Path::new(&file_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&file_path)
        .to_string();

    // Track versions per file path
    let version = versions.entry(file_path.clone()).or_insert(0);
    *version += 1;

    let id = format!("artifact-{}", file_path.replace(['/', '\\', '.'], "-"));

    let _ = ui_tx.send(UiEvent::Artifact {
        id,
        artifact_type,
        title,
        content,
        language,
        version: *version,
    });

    true
}
