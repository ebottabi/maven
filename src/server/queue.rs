//! Redis-backed task queue and event bus.
//!
//! Provides three capabilities:
//! 1. **Task queue** — FIFO queue for agent tasks (Redis LIST)
//! 2. **Event bus** — pub/sub for SSE events from worker → API server (Redis PUBSUB)
//! 3. **Response bus** — per-confirm response channel for interactive events (Redis LIST + BLPOP)
//!
//! All keys are prefixed with `maven:` to avoid collisions.

use redis::AsyncCommands;
use serde::{Deserialize, Serialize};

use super::sse::SsePayload;

/// A task submitted to the work queue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub task_id: String,
    pub conversation_id: String,
    pub run_id: String,
    pub content: String,
    pub model: String,
    pub created_at: String,
}

/// Redis-backed task queue and event bus.
#[derive(Clone)]
pub struct Queue {
    client: redis::Client,
}

impl Queue {
    /// Create a new Queue connected to the given Redis URL.
    pub fn new(redis_url: &str) -> Result<Self, redis::RedisError> {
        let client = redis::Client::open(redis_url)?;
        Ok(Self { client })
    }

    /// Test the Redis connection. Returns an error if unreachable.
    pub async fn ping(&self) -> Result<(), redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        redis::cmd("PING").query_async::<String>(&mut conn).await?;
        Ok(())
    }

    // ── Task queue ─────────────────────────────────────────────────

    /// Enqueue a task for processing.
    pub async fn enqueue(&self, task: &Task) -> Result<(), redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let payload = serde_json::to_string(task).unwrap();
        conn.lpush::<_, _, ()>("maven:tasks", &payload).await?;
        Ok(())
    }

    /// Dequeue next task (blocks up to `timeout_secs`).
    /// Returns None on timeout.
    pub async fn dequeue(&self, timeout_secs: f64) -> Result<Option<Task>, redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let result: Option<(String, String)> = conn.brpop("maven:tasks", timeout_secs).await?;
        match result {
            Some((_key, payload)) => {
                let task: Task = serde_json::from_str(&payload)
                    .map_err(|e| redis::RedisError::from((
                        redis::ErrorKind::ParseError,
                        "Invalid task JSON",
                        e.to_string(),
                    )))?;
                Ok(Some(task))
            }
            None => Ok(None),
        }
    }

    // ── Conversation lock ──────────────────────────────────────────

    /// Try to acquire an exclusive lock for a conversation.
    /// Returns true if the lock was acquired, false if already held.
    /// Lock expires after 600s as a safety net for crashed workers.
    pub async fn try_lock(&self, conv_id: &str) -> Result<bool, redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let key = format!("maven:lock:{conv_id}");
        let result: Option<bool> = redis::cmd("SET")
            .arg(&key)
            .arg("1")
            .arg("NX")
            .arg("EX")
            .arg(600)
            .query_async(&mut conn)
            .await?;
        Ok(result.unwrap_or(false))
    }

    /// Release the conversation lock.
    pub async fn unlock(&self, conv_id: &str) -> Result<(), redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        conn.del::<_, ()>(format!("maven:lock:{conv_id}")).await?;
        Ok(())
    }

    // ── Pending queue (per-conversation overflow) ──────────────────

    /// Push a task to a conversation's pending queue.
    pub async fn enqueue_pending(&self, conv_id: &str, task: &Task) -> Result<(), redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let payload = serde_json::to_string(task).unwrap();
        conn.lpush::<_, _, ()>(format!("maven:pending:{conv_id}"), &payload).await?;
        Ok(())
    }

    /// Pop the next pending task for a conversation.
    pub async fn dequeue_pending(&self, conv_id: &str) -> Result<Option<Task>, redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let result: Option<String> = conn.rpop(format!("maven:pending:{conv_id}"), None).await?;
        match result {
            Some(payload) => {
                let task: Task = serde_json::from_str(&payload)
                    .map_err(|e| redis::RedisError::from((
                        redis::ErrorKind::ParseError,
                        "Invalid pending task JSON",
                        e.to_string(),
                    )))?;
                Ok(Some(task))
            }
            None => Ok(None),
        }
    }

    // ── Event bus (worker → API server → SSE client) ───────────────

    /// Publish an SSE event for a conversation.
    pub async fn publish_event(&self, conv_id: &str, payload: &SsePayload) -> Result<(), redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let json = serde_json::to_string(payload).unwrap();
        conn.publish::<_, _, ()>(format!("maven:events:{conv_id}"), &json).await?;
        Ok(())
    }

    /// Subscribe to SSE events for a conversation.
    /// Returns a Redis PubSub connection subscribed to the conversation's event channel.
    pub async fn subscribe_events(&self, conv_id: &str) -> Result<redis::aio::PubSub, redis::RedisError> {
        let mut pubsub = self.client.get_async_pubsub().await?;
        pubsub.subscribe(format!("maven:events:{conv_id}")).await?;
        Ok(pubsub)
    }

    // ── Response bus (API server → worker, for interactive events) ──

    /// Send a response to a worker waiting for interactive confirmation.
    /// Uses a Redis LIST so the worker can BLPOP on it.
    pub async fn send_response(
        &self,
        conv_id: &str,
        confirm_id: &str,
        response: &str,
    ) -> Result<(), redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let key = format!("maven:resp:{conv_id}:{confirm_id}");
        conn.lpush::<_, _, ()>(&key, response).await?;
        // Expire the key after 5 minutes (cleanup for abandoned responses)
        conn.expire::<_, ()>(&key, 300).await?;
        Ok(())
    }

    /// Wait for a response to an interactive event.
    /// Blocks up to `timeout_secs`. Returns None on timeout.
    pub async fn await_response(
        &self,
        conv_id: &str,
        confirm_id: &str,
        timeout_secs: f64,
    ) -> Result<Option<String>, redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let key = format!("maven:resp:{conv_id}:{confirm_id}");
        let result: Option<(String, String)> = conn.brpop(&key, timeout_secs).await?;
        Ok(result.map(|(_key, value)| value))
    }

    // ── Task status ────────────────────────────────────────────────

    /// Check if a conversation currently has a running task.
    pub async fn is_running(&self, conv_id: &str) -> Result<bool, redis::RedisError> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        conn.exists(format!("maven:lock:{conv_id}")).await
    }
}
