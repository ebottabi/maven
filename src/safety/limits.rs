//! Spending limits and per-tool rate limiting.
//!
//! SpendingTracker: enforces a daily USD cap on LLM API spend. The cap is read
//! from `limits.json` in the runtime data directory. Each LLM call reports its
//! cost via `record_spend()`; when the daily total exceeds the cap, further
//! requests are blocked until the calendar day rolls over.
//!
//! RateLimiter: enforces per-tool hourly call counts. Tools that produce
//! external side effects (email_send, notification_send, etc.) can have
//! maximum calls-per-hour defined in `limits.json`. The counters live in
//! memory and reset each hour.

use chrono::{Datelike, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// On-disk format for `~/.maven-runtime/limits.json`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LimitsConfig {
    /// Maximum LLM spend per calendar day in USD. 0 = unlimited.
    #[serde(default)]
    pub daily_spend_usd: f64,

    /// Per-tool maximum calls per hour. Only tools listed here are limited.
    /// Example: { "email_send": 10, "notification_send": 20 }
    #[serde(default)]
    pub rate_limits: HashMap<String, u32>,

    /// Operating scope — informational, injected into system prompt.
    /// Examples: "work", "personal", "unrestricted"
    #[serde(default = "default_scope")]
    pub scope: String,
}

fn default_scope() -> String {
    "unrestricted".into()
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            daily_spend_usd: 0.0,
            rate_limits: HashMap::new(),
            scope: default_scope(),
        }
    }
}

impl LimitsConfig {
    /// Load from `<base>/limits.json`. Returns defaults if file is missing or invalid.
    pub fn load(base: &Path) -> Self {
        let path = base.join("limits.json");
        match std::fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Spending tracker
// ---------------------------------------------------------------------------

/// Tracks cumulative LLM spend for the current calendar day (UTC).
/// Thread-safe via interior Mutex so it can be updated from the agent loop
/// without requiring &mut self on the Config or global state.
pub struct SpendingTracker {
    inner: Mutex<SpendingInner>,
}

struct SpendingInner {
    /// The UTC day number (ordinal) this tracker is counting for.
    day_ordinal: u32,
    /// Cumulative spend in USD for the current day.
    total_usd: f64,
    /// Daily cap from limits.json. 0.0 = no cap.
    cap_usd: f64,
}

impl SpendingTracker {
    /// Create a tracker with the given daily cap.
    pub fn new(daily_cap_usd: f64) -> Self {
        let today = Utc::now().ordinal();
        Self {
            inner: Mutex::new(SpendingInner {
                day_ordinal: today,
                total_usd: 0.0,
                cap_usd: daily_cap_usd,
            }),
        }
    }

    /// Record a cost. Returns Err with a message if the daily cap is exceeded.
    pub fn record_spend(&self, cost_usd: f64) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();

        // Roll over on new UTC day
        let today = Utc::now().ordinal();
        if today != inner.day_ordinal {
            inner.day_ordinal = today;
            inner.total_usd = 0.0;
        }

        inner.total_usd += cost_usd;

        if inner.cap_usd > 0.0 && inner.total_usd > inner.cap_usd {
            Err(format!(
                "Daily spending limit exceeded: ${:.4} spent of ${:.2} cap",
                inner.total_usd, inner.cap_usd
            ))
        } else {
            Ok(())
        }
    }

    /// Check if we're still under the cap without recording any spend.
    pub fn check(&self) -> Result<(), String> {
        let inner = self.inner.lock().unwrap();
        if inner.cap_usd > 0.0 && inner.total_usd >= inner.cap_usd {
            Err(format!(
                "Daily spending limit reached: ${:.4} of ${:.2}",
                inner.total_usd, inner.cap_usd
            ))
        } else {
            Ok(())
        }
    }

    /// Current spend today.
    #[allow(dead_code)]
    pub fn today_spend(&self) -> f64 {
        self.inner.lock().unwrap().total_usd
    }
}

// ---------------------------------------------------------------------------
// Rate limiter
// ---------------------------------------------------------------------------

/// Per-tool hourly rate limiter. Counters live in memory and reset each hour.
pub struct RateLimiter {
    inner: Mutex<RateLimiterInner>,
}

struct RateLimiterInner {
    /// Current UTC hour (0-23).
    current_hour: u32,
    /// Call counts per tool for the current hour.
    counts: HashMap<String, u32>,
    /// Configured limits per tool (from limits.json).
    limits: HashMap<String, u32>,
}

impl RateLimiter {
    /// Create a rate limiter with the given per-tool hourly limits.
    pub fn new(limits: HashMap<String, u32>) -> Self {
        Self {
            inner: Mutex::new(RateLimiterInner {
                current_hour: Utc::now().hour(),
                counts: HashMap::new(),
                limits,
            }),
        }
    }

    /// Check whether a tool call is allowed. If allowed, increments the counter.
    /// Returns Err with a message if the rate limit is exceeded.
    pub fn check_and_increment(&self, tool_name: &str) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();

        // Roll over on new hour
        let now_hour = Utc::now().hour();
        if now_hour != inner.current_hour {
            inner.current_hour = now_hour;
            inner.counts.clear();
        }

        // If no limit configured for this tool, always allow
        let limit = match inner.limits.get(tool_name) {
            Some(&limit) => limit,
            None => return Ok(()),
        };

        let count = inner.counts.entry(tool_name.to_string()).or_insert(0);
        if *count >= limit {
            Err(format!(
                "Rate limit exceeded for {}: {}/{} calls this hour",
                tool_name, count, limit
            ))
        } else {
            *count += 1;
            Ok(())
        }
    }
}
