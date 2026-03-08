use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Track whether the last character printed to stdout was a newline.
static LAST_WAS_NEWLINE: AtomicBool = AtomicBool::new(true);
/// Track whether streaming cursor is currently displayed
static CURSOR_SHOWN: AtomicBool = AtomicBool::new(false);

// ── Color palette ──────────────────────────────────────────────────
// Cohesive muted palette: primary=blue/cyan, accent=magenta, warn=yellow, err=red

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const ITALIC: &str = "\x1b[3m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const BLUE: &str = "\x1b[34m";
const MAGENTA: &str = "\x1b[35m";
const CYAN: &str = "\x1b[36m";
const WHITE: &str = "\x1b[37m";
const BG_DIM: &str = "\x1b[48;5;236m"; // subtle dark background for code blocks

const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

// ── Terminal width ─────────────────────────────────────────────────

fn term_width() -> usize {
    terminal_size::terminal_size()
        .map(|(w, _)| w.0 as usize)
        .unwrap_or(80)
}

fn separator() {
    let w = term_width().min(72);
    println!("  {DIM}{}{RESET}", "─".repeat(w));
}

// ── Banner ─────────────────────────────────────────────────────────

pub fn banner(model: &str, schema_count: usize, skill_count: usize) {
    println!();
    println!("  {BOLD}{CYAN}Maven{RESET} {DIM}Runtime{RESET}");
    println!("  {DIM}{model} · {schema_count} schemas · {skill_count} skills{RESET}");
    separator();
    println!();
}

// ── Dynamic prompt ─────────────────────────────────────────────────

pub fn prompt(turn: usize, token_pct: f64) -> String {
    let dot = if token_pct > 0.85 {
        format!("{RED}●{RESET}")
    } else if token_pct > 0.65 {
        format!("{YELLOW}●{RESET}")
    } else {
        format!("{GREEN}●{RESET}")
    };
    format!(" {dot} {DIM}{turn}{RESET} {BOLD}>{RESET} ")
}

// ── Spinner ────────────────────────────────────────────────────────

pub struct Spinner {
    running: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Spinner {
    pub fn start(label: &str) -> Self {
        let running = Arc::new(AtomicBool::new(true));
        let r = running.clone();
        let label = label.to_string();
        let start = Instant::now();

        let handle = std::thread::spawn(move || {
            let mut i = 0;
            while r.load(Ordering::Relaxed) {
                let elapsed = start.elapsed().as_secs();
                let time_str = if elapsed > 0 {
                    format!(" {DIM}{elapsed}s{RESET}")
                } else {
                    String::new()
                };
                print!(
                    "\r  {CYAN}{}{RESET} {DIM}{label}{RESET}{time_str}  ",
                    SPINNER_FRAMES[i % SPINNER_FRAMES.len()]
                );
                let _ = std::io::stdout().flush();
                i += 1;
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            let w = term_width();
            print!("\r{}\r", " ".repeat(w.min(120)));
            let _ = std::io::stdout().flush();
        });

        Self {
            running,
            handle: Some(handle),
        }
    }

    pub fn stop(mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

// ── Sub-agent progress ─────────────────────────────────────────────

use std::sync::{Arc as StdArc, Mutex};

#[derive(Clone)]
pub struct SubAgentLine {
    pub task_summary: String,
    pub status: SubAgentStatus,
}

#[derive(Clone)]
pub enum SubAgentStatus {
    Running,
    Done { tool_uses: usize, tokens: u64, duration_ms: u128 },
    Error(String),
}

pub struct SubAgentProgress {
    running: Arc<AtomicBool>,
    agents: StdArc<Mutex<Vec<SubAgentLine>>>,
    #[allow(dead_code)]
    total: usize,
    handle: Option<std::thread::JoinHandle<()>>,
    #[allow(dead_code)]
    line_count: StdArc<std::sync::atomic::AtomicUsize>,
}

impl SubAgentProgress {
    pub fn start(tasks: &[String]) -> Self {
        let total = tasks.len();
        let agents: Vec<SubAgentLine> = tasks
            .iter()
            .map(|t| SubAgentLine {
                task_summary: safe_truncate(t, 50),
                status: SubAgentStatus::Running,
            })
            .collect();

        let running = Arc::new(AtomicBool::new(true));
        let agents = StdArc::new(Mutex::new(agents));
        let line_count = StdArc::new(std::sync::atomic::AtomicUsize::new(0));

        let r = running.clone();
        let a = agents.clone();
        let lc = line_count.clone();
        let start = Instant::now();

        println!();

        let handle = std::thread::spawn(move || {
            let mut frame = 0;
            while r.load(Ordering::Relaxed) {
                let agents = a.lock().unwrap().clone();
                let completed = agents
                    .iter()
                    .filter(|a| !matches!(a.status, SubAgentStatus::Running))
                    .count();

                let prev_lines = lc.load(Ordering::Relaxed);
                if prev_lines > 0 {
                    for _ in 0..prev_lines {
                        print!("\x1b[A\x1b[2K");
                    }
                }

                let elapsed = start.elapsed().as_secs();
                let time_str = if elapsed > 0 {
                    format!(" {DIM}{elapsed}s{RESET}")
                } else {
                    String::new()
                };
                let spinner = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];

                let status_text = if completed == total {
                    format!("  {GREEN}●{RESET} {DIM}Ran {total} agents{time_str}{RESET}")
                } else {
                    format!("  {CYAN}{spinner}{RESET} {DIM}Running {total} agents{time_str}{RESET}")
                };
                println!("{status_text}");

                let mut lines_printed = 1;

                for (i, agent) in agents.iter().enumerate() {
                    let is_last = i == total - 1;
                    let connector = if is_last { "╰" } else { "├" };
                    let pipe = if is_last { " " } else { "│" };

                    match &agent.status {
                        SubAgentStatus::Running => {
                            let s = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
                            println!("  {DIM}  {connector}─{RESET} {CYAN}{s}{RESET} {DIM}{}{RESET}",
                                agent.task_summary);
                            lines_printed += 1;
                        }
                        SubAgentStatus::Done { tool_uses, tokens, duration_ms } => {
                            let time = format_duration(*duration_ms);
                            let tok = format_number(*tokens);
                            println!("  {DIM}  {connector}─{RESET} {GREEN}●{RESET} {DIM}{} · {tool_uses}t · {tok}tok · {time}{RESET}",
                                agent.task_summary);
                            lines_printed += 1;
                        }
                        SubAgentStatus::Error(msg) => {
                            let err = safe_truncate(msg, 40);
                            println!("  {DIM}  {connector}─{RESET} {RED}●{RESET} {DIM}{} · {err}{RESET}",
                                agent.task_summary);
                            lines_printed += 1;
                        }
                    }

                    let _ = pipe; // used for multi-line sub-items if needed
                }

                lc.store(lines_printed, Ordering::Relaxed);
                let _ = std::io::stdout().flush();

                frame += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });

        Self {
            running,
            agents,
            total,
            handle: Some(handle),
            line_count,
        }
    }

    pub fn mark_done(&self, index: usize, tool_uses: usize, tokens: u64, duration_ms: u128) {
        if let Ok(mut agents) = self.agents.lock() {
            if index < agents.len() {
                agents[index].status = SubAgentStatus::Done {
                    tool_uses,
                    tokens,
                    duration_ms,
                };
            }
        }
    }

    pub fn mark_error(&self, index: usize, msg: &str) {
        if let Ok(mut agents) = self.agents.lock() {
            if index < agents.len() {
                agents[index].status = SubAgentStatus::Error(msg.to_string());
            }
        }
    }

    pub fn stop(mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for SubAgentProgress {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

// ── Streaming text ─────────────────────────────────────────────────

fn erase_cursor() {
    if CURSOR_SHOWN.load(Ordering::Relaxed) {
        print!("\x08 \x08");
        let _ = std::io::stdout().flush();
        CURSOR_SHOWN.store(false, Ordering::Relaxed);
    }
}

fn show_cursor() {
    print!("{DIM}▌{RESET}");
    let _ = std::io::stdout().flush();
    CURSOR_SHOWN.store(true, Ordering::Relaxed);
}

pub fn text_delta(text: &str) {
    erase_cursor();
    let rendered = render_markdown_inline(text);
    print!("{rendered}");
    let _ = std::io::stdout().flush();
    if let Some(last) = rendered.as_bytes().last() {
        LAST_WAS_NEWLINE.store(*last == b'\n', Ordering::Relaxed);
    }
    if !text.is_empty() && !text.ends_with('\n') {
        show_cursor();
    }
}

pub fn end_streaming() {
    erase_cursor();
}

pub fn ensure_newline() {
    erase_cursor();
    if !LAST_WAS_NEWLINE.load(Ordering::Relaxed) {
        println!();
        LAST_WAS_NEWLINE.store(true, Ordering::Relaxed);
    }
}

// ── Tool display ───────────────────────────────────────────────────

pub fn tool_result_box(
    name: &str,
    args_summary: &str,
    output: &str,
    duration_ms: u128,
    is_error: bool,
) {
    let time = format_duration(duration_ms);
    let (icon, color) = if is_error {
        ("✗", RED)
    } else {
        ("●", GREEN)
    };

    println!();
    if args_summary.is_empty() {
        println!("  {color}{icon}{RESET} {BOLD}{name}{RESET} {DIM}{time}{RESET}");
    } else {
        let summary = safe_truncate(args_summary, 80);
        println!("  {color}{icon}{RESET} {BOLD}{name}{RESET} {DIM}{summary}{RESET}");
    }

    // Show compact preview (max 3 lines)
    let preview = truncate_output(output, 3, 300);
    if !preview.is_empty() {
        for line in preview.lines() {
            println!("  {DIM}  {line}{RESET}");
        }
    }
}

pub fn tool_blocked_box(name: &str, args_summary: &str, violation: &str) {
    println!();
    if args_summary.is_empty() {
        println!("  {RED}✗{RESET} {BOLD}{name}{RESET} {RED}blocked{RESET}");
    } else {
        let summary = safe_truncate(args_summary, 60);
        println!("  {RED}✗{RESET} {BOLD}{name}{RESET} {DIM}{summary}{RESET} {RED}blocked{RESET}");
    }
    println!("  {DIM}  {violation}{RESET}");
}

pub fn tool_start(name: &str, index: usize, total: usize) {
    if total > 1 {
        println!("  {DIM}[{index}/{total}]{RESET} {CYAN}{name}{RESET}");
    }
}

// ── Bash confirmation ──────────────────────────────────────────────

pub fn bash_confirm_prompt(command: &str) -> String {
    println!();
    println!("  {YELLOW}⚡{RESET} {BOLD}bash{RESET}");
    let highlighted = highlight_bash(command);
    for line in highlighted.lines() {
        println!("  {DIM}│{RESET}  {line}");
    }
    format!("  {DIM}╰─{RESET} {DIM}Run?{RESET} {BOLD}[Y/n]{RESET} ")
}

fn highlight_bash(cmd: &str) -> String {
    let mut result = String::new();
    let parts: Vec<&str> = cmd.splitn(2, ' ').collect();
    if let Some(first) = parts.first() {
        result.push_str(&format!("{BOLD}{first}{RESET}"));
        if parts.len() > 1 {
            result.push(' ');
            result.push_str(parts[1]);
        }
    }
    result
}

// ── Conversational tools ───────────────────────────────────────────

pub fn thought_display(thought: &str) {
    // Compact: single line with brief preview
    let first_line = thought.lines().next().unwrap_or("");
    let preview = safe_truncate(first_line, 70);
    println!();
    println!("  {MAGENTA}●{RESET} {DIM}{ITALIC}thinking{RESET} {DIM}· {preview}{RESET}");
}

pub fn reflect_display(observation: &str, assessment: &str) {
    let (icon, color) = match assessment {
        "adjust" => ("↻", YELLOW),
        "escalate" => ("▲", RED),
        _ => ("✓", GREEN),
    };
    let first_line = observation.lines().next().unwrap_or("");
    let preview = safe_truncate(first_line, 60);
    println!("  {color}{icon}{RESET} {DIM}{ITALIC}reflect{RESET} {DIM}· {preview} → {assessment}{RESET}");
}

pub fn ask_user_prompt(question: &str, options: &[String]) {
    println!();
    separator();
    println!();
    println!("  {CYAN}?{RESET} {BOLD}{question}{RESET}");
    if !options.is_empty() {
        println!();
        for (i, opt) in options.iter().enumerate() {
            println!("    {CYAN}{BOLD}{}{RESET}  {opt}", i + 1);
        }
    }
    println!();
}

// ── Bandit-driven actions ──────────────────────────────────────────

pub fn auto_skill(skill_name: &str, confidence: f64) {
    println!(
        "  {CYAN}●{RESET} {DIM}auto-loaded{RESET} {BOLD}/{skill_name}{RESET} {DIM}({confidence:.0}% confidence from experience){RESET}"
    );
}

pub fn probe_result(passed: bool, detail: &str, duration_ms: u128) {
    let time = format_duration(duration_ms);
    if passed {
        println!(
            "  {DIM}  probe: {GREEN}OK{RESET} {DIM}({detail}, {time}){RESET}"
        );
    } else {
        println!(
            "  {DIM}  probe: {RED}FAIL{RESET} {DIM}({detail}, {time}) — skipping execution{RESET}"
        );
    }
}

// ── Checkpoint ─────────────────────────────────────────────────────

pub fn checkpoint(turns: u32, summary: &str) {
    println!();
    separator();
    println!("  {YELLOW}●{RESET} {DIM}Checkpoint after {turns} turns · {summary}{RESET}");
}

pub fn checkpoint_prompt() -> String {
    format!("  {DIM}Continue?{RESET} {BOLD}[Y/n]{RESET} ")
}

// ── Turn summary ───────────────────────────────────────────────────

pub fn turn_summary(
    tokens_sent: u64,
    tokens_received: u64,
    cache_read: u64,
    _cache_write: u64,
    tool_uses: u32,
    duration_secs: f64,
    _ttft_ms: u128,
    cost: f64,
) {
    let sent = format_number(tokens_sent);
    let recv = format_number(tokens_received);

    let mut parts = vec![
        format!("{sent}↑"),
        format!("{recv}↓"),
    ];

    if cache_read > 0 {
        parts.push(format!("{}⟳", format_number(cache_read)));
    }

    if tool_uses > 0 {
        let t = if tool_uses == 1 { "1 tool" } else { &format!("{tool_uses} tools") };
        parts.push(t.to_string());
    }

    parts.push(format!("{duration_secs:.1}s"));

    if cost > 0.0 {
        parts.push(format!("${cost:.4}"));
    }

    println!();
    println!("  {DIM}{}{RESET}", parts.join("  ·  "));
}

// ── Session usage ──────────────────────────────────────────────────

pub fn session_usage(
    tokens_sent: u64,
    tokens_received: u64,
    total: u64,
    cache_read: u64,
    tool_uses: u32,
    cost: f64,
) {
    let sent = format_number(tokens_sent);
    let recv = format_number(tokens_received);
    let tot = format_number(total);

    println!();
    println!("  {BOLD}Session{RESET}");
    println!("  {DIM}Tokens   {sent}↑  {recv}↓  {tot} total{RESET}");
    if cache_read > 0 {
        println!("  {DIM}Cache    {}⟳{RESET}", format_number(cache_read));
    }
    println!("  {DIM}Tools    {tool_uses}{RESET}");
    if cost > 0.0 {
        println!("  {DIM}Cost     ${cost:.4}{RESET}");
    }
    println!();
}

// ── Compact / Undo ─────────────────────────────────────────────────

pub fn compact_result(removed: usize, remaining: usize, tokens_freed_est: u64) {
    let freed = format_number(tokens_freed_est);
    println!("  {GREEN}●{RESET} {DIM}Compacted: {removed} removed, {remaining} left (~{freed} tokens freed){RESET}");
}

pub fn undo_result(removed: usize) {
    println!("  {DIM}Undid {removed} messages.{RESET}");
}

// ── Helpers ────────────────────────────────────────────────────────

pub fn error(text: &str) {
    eprintln!("  {RED}✗{RESET} {RED}{text}{RESET}");
}

pub fn dim(text: &str) {
    print!("{DIM}{text}{RESET}");
    let _ = std::io::stdout().flush();
}

pub fn newline() {
    println!();
}

pub fn help() {
    println!();
    println!("  {BOLD}Commands{RESET}");
    println!();
    println!("    {CYAN}/help{RESET}      {DIM}Show this help{RESET}");
    println!("    {CYAN}/clear{RESET}     {DIM}Clear conversation{RESET}");
    println!("    {CYAN}/compact{RESET}   {DIM}Trim older messages{RESET}");
    println!("    {CYAN}/undo{RESET}      {DIM}Remove last exchange{RESET}");
    println!("    {CYAN}/retry{RESET}     {DIM}Re-send last message{RESET}");
    println!("    {CYAN}/model{RESET}     {DIM}Show model{RESET}");
    println!("    {CYAN}/usage{RESET}     {DIM}Session stats{RESET}");
    println!("    {CYAN}/save{RESET}      {DIM}Save conversation{RESET}");
    println!("    {CYAN}/quit{RESET}      {DIM}Exit{RESET}");
    println!();
    separator();
    println!();
    println!("  {BOLD}Tips{RESET}");
    println!();
    println!("    {DIM}End line with \\ for multiline   Ctrl+C cancels response{RESET}");
    println!("    {DIM}Use /skill-name to invoke skills (e.g. /analyze){RESET}");
    println!();
}

pub fn tool_args_summary(name: &str, args: &str) -> String {
    let v: serde_json::Value = match serde_json::from_str(args) {
        Ok(v) => v,
        Err(_) => return String::new(),
    };

    match name {
        "bash" => {
            let cmd = v["command"].as_str().unwrap_or("");
            safe_truncate(cmd, 100)
        }
        "clickhouse_query" => {
            let sql = v["sql"].as_str().unwrap_or("");
            // Show just the first meaningful line
            let first = sql.lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or(sql);
            safe_truncate(first.trim(), 80)
        }
        "schema_discover" => {
            let table = v["table"].as_str().unwrap_or("*");
            table.to_string()
        }
        "think" => {
            let t = v["thought"].as_str().unwrap_or("");
            safe_truncate(t.lines().next().unwrap_or(t), 60)
        }
        "reflect" => {
            let assess = v["assessment"].as_str().unwrap_or("continue");
            assess.to_string()
        }
        "ask_user" => {
            let q = v["question"].as_str().unwrap_or("");
            safe_truncate(q, 60)
        }
        "spawn_agent" => {
            let task = v["task"].as_str().unwrap_or("");
            safe_truncate(task, 60)
        }
        "load_skill" => {
            let skill = v["skill"].as_str().unwrap_or("");
            skill.to_string()
        }
        "web_search" => v["query"].as_str().unwrap_or("").to_string(),
        "web_fetch" => v["url"].as_str().unwrap_or("").to_string(),
        "read_file" | "list_files" => v["path"].as_str().unwrap_or("").to_string(),
        "write_file" => {
            let path = v["path"].as_str().unwrap_or("");
            let len = v["content"].as_str().map(|s| s.len()).unwrap_or(0);
            format!("{path} ({len}B)")
        }
        _ => safe_truncate(args, 80),
    }
}

fn truncate_output(output: &str, max_lines: usize, max_chars: usize) -> String {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let output = safe_truncate(trimmed, max_chars);

    let lines: Vec<&str> = output.lines().collect();
    if lines.len() > max_lines {
        let mut result: String = lines[..max_lines].join("\n");
        result.push_str(&format!("\n... +{} lines", lines.len() - max_lines));
        result
    } else {
        output
    }
}

fn safe_truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

fn format_number(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn format_duration(ms: u128) -> String {
    if ms >= 60_000 {
        format!("{:.1}m", ms as f64 / 60_000.0)
    } else if ms >= 1_000 {
        format!("{:.1}s", ms as f64 / 1_000.0)
    } else {
        format!("{ms}ms")
    }
}

// ── Markdown to ANSI ───────────────────────────────────────────────

const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "IN", "AS", "ON", "JOIN",
    "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "GROUP", "BY", "ORDER",
    "HAVING", "LIMIT", "OFFSET", "UNION", "ALL", "DISTINCT", "INSERT", "UPDATE",
    "DELETE", "CREATE", "DROP", "ALTER", "TABLE", "INDEX", "VIEW", "WITH", "CASE",
    "WHEN", "THEN", "ELSE", "END", "IS", "NULL", "BETWEEN", "LIKE", "EXISTS",
    "COUNT", "SUM", "AVG", "MIN", "MAX", "COALESCE", "CAST", "IF", "ASC", "DESC",
    "OVER", "PARTITION", "ROWS", "RANGE", "UNBOUNDED", "PRECEDING", "FOLLOWING",
    "CURRENT", "ROW", "RECURSIVE", "MATERIALIZED", "EXCEPT", "INTERSECT",
    "FORMAT", "SETTINGS", "FINAL", "PREWHERE", "ARRAY", "TUPLE",
];

fn is_sql_keyword(word: &str) -> bool {
    let upper = word.to_uppercase();
    SQL_KEYWORDS.contains(&upper.as_str())
}

fn highlight_sql(code: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = code.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let c = chars[i];

        // String literal
        if c == '\'' {
            result.push_str(GREEN);
            result.push(c);
            i += 1;
            while i < len {
                result.push(chars[i]);
                if chars[i] == '\'' {
                    if i + 1 < len && chars[i + 1] == '\'' {
                        result.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            result.push_str(RESET);
            continue;
        }

        // Line comment
        if c == '-' && i + 1 < len && chars[i + 1] == '-' {
            result.push_str(DIM);
            while i < len && chars[i] != '\n' {
                result.push(chars[i]);
                i += 1;
            }
            result.push_str(RESET);
            continue;
        }

        // Number
        if c.is_ascii_digit() && (i == 0 || !chars[i - 1].is_alphanumeric()) {
            result.push_str(YELLOW);
            while i < len && (chars[i].is_ascii_digit() || chars[i] == '.') {
                result.push(chars[i]);
                i += 1;
            }
            result.push_str(RESET);
            continue;
        }

        // Word
        if c.is_alphanumeric() || c == '_' {
            let start = i;
            while i < len && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if is_sql_keyword(&word) {
                result.push_str(&format!("{CYAN}{BOLD}{word}{RESET}"));
            } else {
                result.push_str(&word);
            }
            continue;
        }

        if c == '(' || c == ')' || c == ',' || c == ';' {
            result.push_str(&format!("{DIM}{c}{RESET}"));
            i += 1;
            continue;
        }

        result.push(c);
        i += 1;
    }

    result
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c == '|' || c == '-' || c == ':' || c == ' ')
}

fn render_table_row(line: &str) -> String {
    let trimmed = line.trim();
    if is_table_separator(trimmed) {
        let cell_count = trimmed.matches('|').count().saturating_sub(1);
        let col_width = 12;
        let mut sep = format!("  {DIM}├");
        for i in 0..cell_count {
            sep.push_str(&"─".repeat(col_width + 2));
            if i < cell_count - 1 {
                sep.push('┼');
            }
        }
        sep.push_str(&format!("┤{RESET}"));
        return sep;
    }

    let mut result = format!("  {DIM}│{RESET}");
    let cells: Vec<&str> = trimmed
        .trim_matches('|')
        .split('|')
        .collect();
    for (i, cell) in cells.iter().enumerate() {
        let content = cell.trim();
        result.push_str(&format!(" {content} "));
        if i < cells.len() - 1 {
            result.push_str(&format!("{DIM}│{RESET}"));
        }
    }
    result.push_str(&format!("{DIM}│{RESET}"));
    result
}

fn is_table_row(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.ends_with('|') && t.len() > 2
}

fn is_horizontal_rule(line: &str) -> bool {
    let t = line.trim();
    if t.len() < 3 {
        return false;
    }
    let c = t.chars().next().unwrap();
    (c == '-' || c == '*' || c == '_') && t.chars().all(|ch| ch == c || ch == ' ')
}

fn render_markdown_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let c = chars[i];

        // Bold: **text**
        if c == '*' && i + 1 < len && chars[i + 1] == '*' {
            i += 2;
            out.push_str(BOLD);
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '*' {
                    i += 2;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            out.push_str(RESET);
            continue;
        }

        // Italic: *text*
        if c == '*' && i + 1 < len && chars[i + 1] != '*' && chars[i + 1] != ' ' {
            i += 1;
            out.push_str(ITALIC);
            while i < len && chars[i] != '*' {
                out.push(chars[i]);
                i += 1;
            }
            out.push_str(RESET);
            if i < len {
                i += 1;
            }
            continue;
        }

        // Code block: ```
        if c == '`' && i + 2 < len && chars[i + 1] == '`' && chars[i + 2] == '`' {
            i += 3;
            let lang_start = i;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            let lang: String = chars[lang_start..i].iter().collect();
            let lang = lang.trim().to_lowercase();
            if i < len {
                i += 1;
            }

            let mut code = String::new();
            while i < len {
                if i + 2 < len && chars[i] == '`' && chars[i + 1] == '`' && chars[i + 2] == '`' {
                    i += 3;
                    if i < len && chars[i] == '\n' {
                        i += 1;
                    }
                    break;
                }
                code.push(chars[i]);
                i += 1;
            }

            // Render code block with background tinting
            out.push('\n');
            let highlighted = if lang == "sql" || lang.is_empty() && looks_like_sql(&code) {
                highlight_sql(&code)
            } else {
                code.clone()
            };
            for line in highlighted.lines() {
                out.push_str(&format!("    {DIM}│{RESET} {line}\n"));
            }
            continue;
        }

        // Inline code: `text`
        if c == '`' {
            i += 1;
            out.push_str(BG_DIM);
            out.push_str(WHITE);
            out.push(' ');
            while i < len && chars[i] != '`' {
                out.push(chars[i]);
                i += 1;
            }
            out.push(' ');
            out.push_str(RESET);
            if i < len {
                i += 1;
            }
            continue;
        }

        let at_line_start = i == 0 || (i > 0 && chars[i - 1] == '\n');

        // Heading
        if c == '#' && at_line_start {
            let mut level = 0;
            while i < len && chars[i] == '#' {
                level += 1;
                i += 1;
            }
            if i < len && chars[i] == ' ' {
                i += 1;
            }
            if level <= 2 {
                out.push_str(BOLD);
                out.push_str(CYAN);
            } else {
                out.push_str(BOLD);
            }
            while i < len && chars[i] != '\n' {
                out.push(chars[i]);
                i += 1;
            }
            out.push_str(RESET);
            continue;
        }

        // Table row
        if c == '|' && at_line_start {
            let line_start = i;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            let line: String = chars[line_start..i].iter().collect();
            if is_table_row(&line) {
                out.push_str(&render_table_row(&line));
            } else {
                out.push_str(&line);
            }
            continue;
        }

        // Horizontal rule
        if at_line_start && (c == '-' || c == '*' || c == '_') {
            let line_start = i;
            let mut j = i;
            while j < len && chars[j] != '\n' {
                j += 1;
            }
            let line: String = chars[line_start..j].iter().collect();
            if is_horizontal_rule(&line) {
                let w = term_width().min(60);
                out.push_str(&format!("  {DIM}{}{RESET}", "─".repeat(w)));
                i = j;
                continue;
            }
        }

        // Link: [text](url)
        if c == '[' {
            let mut j = i + 1;
            let mut text_end = None;
            while j < len && chars[j] != ']' && chars[j] != '\n' {
                j += 1;
            }
            if j < len && chars[j] == ']' {
                text_end = Some(j);
            }
            if let Some(te) = text_end {
                if te + 1 < len && chars[te + 1] == '(' {
                    let mut k = te + 2;
                    while k < len && chars[k] != ')' && chars[k] != '\n' {
                        k += 1;
                    }
                    if k < len && chars[k] == ')' {
                        let link_text: String = chars[i + 1..te].iter().collect();
                        let url: String = chars[te + 2..k].iter().collect();
                        out.push_str(&format!("{BLUE}{link_text}{RESET}"));
                        out.push_str(&format!(" {DIM}({url}){RESET}"));
                        i = k + 1;
                        continue;
                    }
                }
            }
            out.push(c);
            i += 1;
            continue;
        }

        // Unordered list
        if c == '-' && i + 1 < len && chars[i + 1] == ' ' && at_line_start {
            out.push_str(&format!("  {DIM}•{RESET} "));
            i += 2;
            continue;
        }

        // Numbered list
        if c.is_ascii_digit() && at_line_start {
            let mut j = i;
            while j < len && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < len && chars[j] == '.' && chars[j + 1] == ' ' {
                let num: String = chars[i..j].iter().collect();
                out.push_str(&format!("  {DIM}{num}.{RESET} "));
                i = j + 2;
                continue;
            }
        }

        out.push(c);
        i += 1;
    }

    out
}

fn looks_like_sql(code: &str) -> bool {
    let upper = code.to_uppercase();
    let indicators = ["SELECT", "FROM", "WHERE", "GROUP BY", "ORDER BY", "INSERT", "CREATE TABLE"];
    indicators.iter().any(|kw| upper.contains(kw))
}
