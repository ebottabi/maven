// Maven Runtime — web-only entry point.
// Server mode is the default. Use --daemon for the scheduler loop.
use runtime::*;

use config::Config;

#[tokio::main]
async fn main() {
    // Load .env from runtime data directory (~/.maven-runtime/ or source tree)
    let runtime_dir = config::runtime_dir();
    let _ = dotenvy::from_path(runtime_dir.join(".env"));

    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("runtime=debug".parse().unwrap()),
        )
        .with_target(false);
    subscriber.init();

    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to load config: {e}");
            std::process::exit(1);
        }
    };

    let args: Vec<String> = std::env::args().collect();

    // --daemon: run scheduler loop
    if args.iter().any(|a| a == "--daemon") {
        scheduler::run_daemon(&config).await;
        return;
    }

    // Run memory maintenance (decay old facts, prune dead entries)
    if let Ok(conn) = memory::open_db(&runtime_dir) {
        memory::maintain(&conn);
    }

    // Default: start HTTP/SSE server
    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(3001);

    let system_prompt = load_system_prompt(&config);
    server::serve(config, system_prompt, port).await;
}

fn load_system_prompt(config: &Config) -> String {
    let base = config::runtime_dir();
    let path = base.join(&config.system_prompt_path);
    let mut prompt = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(_) => {
            eprintln!("(no system prompt at {})", path.display());
            String::new()
        }
    };

    // ── KV-cache prefix stability ──────────────────────────────
    // Order: static content first → semi-static → dynamic last.
    // This maximizes the cacheable prefix across requests.

    // 1. User profile (static — rarely changes)
    if let Some(profile) = config::Profile::load(&base) {
        let profile_section = profile.to_prompt_section();
        if !profile_section.is_empty() {
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&profile_section);
        }
    }

    // 2. Schemas (semi-static — cached with 1h TTL)
    let context_dir = base.join("prompts/context");
    if context_dir.exists() {
        let schema_path = context_dir.join("schema_injection.md");
        if let Ok(content) = std::fs::read_to_string(&schema_path) {
            let schemas = load_cached_schemas(&base);
            if !schemas.is_empty() {
                let rendered = content.replace("{{schemas}}", &schemas);
                prompt.push_str("\n\n---\n\n");
                prompt.push_str(&rendered);
            }
        }
    }

    // 3. Learned patterns (semi-static — changes every ~20 trajectories)
    let learned_section = learning::learned::generate_prompt_section(&base);
    if !learned_section.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&learned_section);
    }

    // 4. Business context with dates (changes daily)
    if context_dir.exists() {
        let biz_path = context_dir.join("business_context.md");
        if let Ok(content) = std::fs::read_to_string(&biz_path) {
            let rendered = render_business_context(&content);
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&rendered);
        }
    }

    // 5. Query history (changes per session)
    if context_dir.exists() {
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

    // 6. Active goals (changes per session)
    let goals_section = goals::generate_prompt_section(&base);
    if !goals_section.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&goals_section);
    }

    prompt
}

fn render_business_context(template: &str) -> String {
    use chrono::{Datelike, NaiveDate, Utc};

    let now = Utc::now();
    let today = now.date_naive();
    let yesterday = today - chrono::Duration::days(1);

    let days_since_monday = today.weekday().num_days_from_monday() as i64;
    let week_start = today - chrono::Duration::days(days_since_monday);
    let last_week_start = week_start - chrono::Duration::days(7);
    let last_week_end = week_start - chrono::Duration::days(1);

    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let last_month_end = month_start - chrono::Duration::days(1);
    let last_month_start =
        NaiveDate::from_ymd_opt(last_month_end.year(), last_month_end.month(), 1)
            .unwrap_or(last_month_end);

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
