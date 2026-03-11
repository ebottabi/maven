pub mod db;
pub mod queue;
pub mod routes;
pub mod sse;
pub mod worker;

use axum::{
    extract::Request,
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post},
    Router,
};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tower_http::cors::{Any, CorsLayer};

use crate::config::Config;
use db::DbPool;
use queue::Queue;

// ── Shared state ────────────────────────────────────────────────

/// Application state shared across all Axum handlers.
#[derive(Clone)]
pub struct AppState {
    pub db: DbPool,
    pub config: Arc<Config>,
    pub system_prompt: Arc<String>,
    /// Redis-backed task queue and event bus.
    pub queue: Queue,
    /// SQLite-backed semantic memory.
    pub memory_db: Arc<Mutex<Option<rusqlite::Connection>>>,
}

// ── Request logging middleware ──────────────────────────────────

async fn log_request(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let start = Instant::now();

    tracing::info!(%method, %uri, "→ request");

    let response = next.run(req).await;

    let status = response.status().as_u16();
    let elapsed = start.elapsed();
    tracing::info!(
        %method,
        %uri,
        status,
        elapsed_ms = elapsed.as_millis(),
        "← response"
    );

    response
}

// ── Server startup ──────────────────────────────────────────────

/// Build the Axum router with all routes.
pub fn router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/conversations", get(routes::list_conversations))
        .route("/conversations", post(routes::create_conversation))
        .route("/conversations/{id}", get(routes::get_conversation))
        .route("/conversations/{id}", delete(routes::delete_conversation))
        .route(
            "/conversations/{id}/messages",
            post(routes::send_message),
        )
        .route(
            "/conversations/{id}/stream",
            get(routes::stream_conversation),
        )
        .route(
            "/conversations/{id}/tool-response",
            post(routes::tool_response),
        )
        .route("/conversations/{id}/run", get(routes::get_run))
        .route(
            "/conversations/{id}/files",
            get(routes::list_conversation_files),
        )
        .route(
            "/conversations/{id}/run-events",
            get(routes::list_run_events),
        )
        .route("/library", get(routes::list_library))
        .route("/memory", get(routes::list_memory))
        .route("/memory", post(routes::create_memory))
        .route("/memory/{id}", axum::routing::put(routes::update_memory))
        .route("/memory/{id}", delete(routes::delete_memory))
        .route("/models", get(routes::get_models))
        .route("/files/{*path}", get(routes::serve_file))
        .layer(middleware::from_fn(log_request))
        .layer(cors)
        .with_state(state)
}

/// Start the HTTP server with Redis-backed task queue and workers.
pub async fn serve(config: Config, system_prompt: String, port: u16) {
    tracing::info!(url = %config.mysql_url, "Initializing MySQL database");
    let db = db::init(&config.mysql_url).await;

    // Connect to Redis
    tracing::info!(url = %config.redis_url, "Connecting to Redis");
    let queue = Queue::new(&config.redis_url)
        .unwrap_or_else(|e| panic!("Failed to connect to Redis at {}: {e}", config.redis_url));

    // Verify Redis is reachable
    queue
        .ping()
        .await
        .unwrap_or_else(|e| panic!("Redis ping failed ({}): {e}", config.redis_url));
    tracing::info!("Redis connected");

    // Open SQLite memory database
    let runtime_dir = crate::config::runtime_dir();
    let memory_conn = crate::memory::open_db(&runtime_dir).ok();
    if memory_conn.is_some() {
        tracing::info!("Memory database opened");
    }

    let config = Arc::new(config);
    let system_prompt = Arc::new(system_prompt);

    let state = AppState {
        db: db.clone(),
        config: config.clone(),
        system_prompt: system_prompt.clone(),
        queue: queue.clone(),
        memory_db: Arc::new(Mutex::new(memory_conn)),
    };

    // Start background workers
    worker::start(
        db,
        config.clone(),
        system_prompt,
        queue,
        config.worker_concurrency,
    );

    let app = router(state);
    let addr = format!("0.0.0.0:{port}");

    tracing::info!(
        addr = %addr,
        model = %config.default_model,
        workers = config.worker_concurrency,
        "Maven Runtime server starting"
    );
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("Failed to bind to {addr}: {e}"));
    tracing::info!("Server ready — listening on http://{addr}");
    axum::serve(listener, app)
        .await
        .expect("Server failed");
}
