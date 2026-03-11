//! Maven Runtime — Worker Process
//!
//! Standalone worker that connects to Redis, dequeues agent tasks, and runs them.
//! Can be deployed on any machine with access to the same Redis and database.
//!
//! Usage:
//!   maven-worker [--concurrency 4]
//!
//! Flags:
//!   --concurrency N   Number of concurrent agent tasks (default: from WORKER_CONCURRENCY env or 4)

use runtime::config::Config;
use runtime::server;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    // Load .env
    let runtime_dir = runtime::config::runtime_dir();
    let _ = dotenvy::from_path(runtime_dir.join(".env"));

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("runtime=debug".parse().unwrap()),
        )
        .with_target(false)
        .init();

    let config = Config::from_env().unwrap_or_else(|e| {
        eprintln!("Failed to load config: {e}");
        std::process::exit(1);
    });

    let args: Vec<String> = std::env::args().collect();

    let concurrency: usize = args
        .iter()
        .position(|a| a == "--concurrency")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(config.worker_concurrency);

    // Build system prompt (workers need it to initialize agent runs)
    let system_prompt = load_system_prompt(&config);

    // Initialize DB
    tracing::info!(url = %config.mysql_url, "Initializing MySQL database");
    let db = server::db::init(&config.mysql_url).await;

    // Connect to Redis
    tracing::info!(url = %config.redis_url, "Connecting to Redis");
    let queue = server::queue::Queue::new(&config.redis_url)
        .unwrap_or_else(|e| panic!("Redis connection failed: {e}"));
    queue
        .ping()
        .await
        .unwrap_or_else(|e| panic!("Redis ping failed: {e}"));

    let config = Arc::new(config);
    let system_prompt = Arc::new(system_prompt);

    tracing::info!(
        concurrency,
        model = %config.default_model,
        "Maven Worker starting"
    );

    // Start worker threads
    server::worker::start(
        db,
        config,
        system_prompt,
        queue,
        concurrency,
    );

    // Keep the main thread alive — workers run on background threads.
    // Wait for Ctrl+C to shut down.
    tracing::info!("Worker ready — waiting for tasks. Press Ctrl+C to stop.");
    tokio::signal::ctrl_c()
        .await
        .expect("Failed to listen for Ctrl+C");
    tracing::info!("Shutting down...");
}

fn load_system_prompt(config: &Config) -> String {
    let base = runtime::config::runtime_dir();
    let path = base.join(&config.system_prompt_path);
    let mut prompt = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        eprintln!("(no system prompt at {})", path.display());
        String::new()
    });

    let context_dir = base.join("prompts/context");
    if context_dir.exists() {
        if let Ok(content) = std::fs::read_to_string(context_dir.join("business_context.md")) {
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&content);
        }
        if let Ok(content) = std::fs::read_to_string(context_dir.join("schema_injection.md")) {
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&content);
        }
    }

    let learned = runtime::learning::learned::generate_prompt_section(&base);
    if !learned.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&learned);
    }

    if let Some(profile) = runtime::config::Profile::load(&base) {
        let section = profile.to_prompt_section();
        if !section.is_empty() {
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&section);
        }
    }

    let goals = runtime::goals::generate_prompt_section(&base);
    if !goals.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&goals);
    }

    prompt
}
