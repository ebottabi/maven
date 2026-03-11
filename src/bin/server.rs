//! Maven Runtime — API Server
//!
//! Stateless HTTP/SSE server that accepts requests and streams events.
//! Does NOT run agent workers. Use `maven-worker` separately.
//!
//! Usage:
//!   maven-server [--port 3001] [--with-workers]
//!
//! Flags:
//!   --port N         Listen port (default: 3001)
//!   --with-workers   Also start in-process workers (single-binary mode)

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

    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(3001);

    let with_workers = args.iter().any(|a| a == "--with-workers");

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
    tracing::info!("Redis connected");

    let config = Arc::new(config);
    let system_prompt = Arc::new(system_prompt);

    // Optionally start in-process workers
    if with_workers {
        server::worker::start(
            db.clone(),
            config.clone(),
            system_prompt.clone(),
            queue.clone(),
            config.worker_concurrency,
        );
    } else {
        tracing::info!("Running API-only mode (no workers). Start maven-worker separately.");
    }

    // Open semantic memory DB (SQLite)
    let memory_conn = runtime::memory::open_db(&runtime_dir)
        .map_err(|e| tracing::warn!("Memory DB unavailable: {e}"))
        .ok();
    let memory_db = std::sync::Arc::new(std::sync::Mutex::new(memory_conn));

    let state = server::AppState {
        db,
        config: config.clone(),
        system_prompt,
        queue,
        memory_db,
    };

    let app = server::router(state);
    let addr = format!("0.0.0.0:{port}");

    tracing::info!(
        addr = %addr,
        model = %config.default_model,
        workers = if with_workers { config.worker_concurrency as i32 } else { 0 },
        "Maven API server starting"
    );
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("Failed to bind to {addr}: {e}"));
    tracing::info!("Server ready — http://{addr}");
    axum::serve(listener, app).await.expect("Server failed");
}

fn load_system_prompt(config: &Config) -> String {
    let base = runtime::config::runtime_dir();
    let path = base.join(&config.system_prompt_path);
    let mut prompt = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        eprintln!("(no system prompt at {})", path.display());
        String::new()
    });

    // Append business context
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

    // Learned patterns
    let learned = runtime::learning::learned::generate_prompt_section(&base);
    if !learned.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&learned);
    }

    // User profile
    if let Some(profile) = runtime::config::Profile::load(&base) {
        let section = profile.to_prompt_section();
        if !section.is_empty() {
            prompt.push_str("\n\n---\n\n");
            prompt.push_str(&section);
        }
    }

    // Active goals
    let goals = runtime::goals::generate_prompt_section(&base);
    if !goals.is_empty() {
        prompt.push_str("\n\n---\n\n");
        prompt.push_str(&goals);
    }

    prompt
}
