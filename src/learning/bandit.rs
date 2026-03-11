//! Phase 4: Multi-armed bandit optimization for key agent decisions.
//! Phase C: Contextual Bandits (LinUCB) for context-aware decisions.
//!
//! Thompson Sampling (Phase 4): Beta priors for binary decisions keyed by request_type.
//! LinUCB (Phase C): Uses request features for finer-grained decisions.
//! LinUCB activates after 10+ observations per decision; falls back to Thompson before that.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// A single bandit arm with Beta distribution parameters
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Arm {
    pub alpha: f64, // successes + 1 (prior)
    pub beta: f64,  // failures + 1 (prior)
    pub pulls: usize,
}

impl Default for Arm {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            beta: 1.0,
            pulls: 0,
        }
    }
}

impl Arm {
    /// Sample from Beta(alpha, beta) — used for Thompson Sampling exploration
    #[allow(dead_code)]
    pub fn sample(&self) -> f64 {
        // Use a simple approximation: mean + noise proportional to uncertainty
        let mean = self.alpha / (self.alpha + self.beta);
        let variance = (self.alpha * self.beta)
            / ((self.alpha + self.beta).powi(2) * (self.alpha + self.beta + 1.0));
        let std_dev = variance.sqrt();

        // Simple pseudo-random perturbation using time-based seed
        let noise = pseudo_random_normal() * std_dev;
        (mean + noise).clamp(0.0, 1.0)
    }

    /// Update with a reward (0.0 to 1.0, typically 0 or 1)
    pub fn update(&mut self, reward: f64) {
        self.alpha += reward;
        self.beta += 1.0 - reward;
        self.pulls += 1;
    }

    /// Posterior mean (exploitation value)
    pub fn mean(&self) -> f64 {
        self.alpha / (self.alpha + self.beta)
    }
}

/// A bandit decision with two arms: "yes" and "no"
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinaryBandit {
    pub yes: Arm,
    pub no: Arm,
}

impl Default for BinaryBandit {
    fn default() -> Self {
        Self {
            yes: Arm::default(),
            no: Arm::default(),
        }
    }
}

impl BinaryBandit {
    /// Should we choose "yes"? Uses Thompson Sampling exploration.
    #[allow(dead_code)]
    pub fn should_yes(&self) -> bool {
        self.yes.sample() > self.no.sample()
    }

    /// Total number of observations
    pub fn total_pulls(&self) -> usize {
        self.yes.pulls + self.no.pulls
    }

    /// Whether we have enough data and sufficient confidence to act
    pub fn confident_yes(&self, min_samples: usize, min_confidence: f64) -> bool {
        self.total_pulls() >= min_samples && self.yes_probability() > min_confidence
    }

    /// Whether we have enough data and sufficient confidence that "no" is better
    pub fn confident_no(&self, min_samples: usize, min_confidence: f64) -> bool {
        self.total_pulls() >= min_samples && self.yes_probability() < (1.0 - min_confidence)
    }

    /// Update the chosen arm with the observed reward
    pub fn update(&mut self, chose_yes: bool, reward: f64) {
        if chose_yes {
            self.yes.update(reward);
        } else {
            self.no.update(reward);
        }
    }

    /// Posterior probability that "yes" is better
    pub fn yes_probability(&self) -> f64 {
        self.yes.mean()
    }
}

/// All bandits keyed by decision type and context (e.g., request_type)
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BanditStore {
    /// Should we spawn sub-agents? Keyed by request_type (Thompson Sampling)
    pub spawn_agents: HashMap<String, BinaryBandit>,
    /// Should we load a skill first? Keyed by request_type (Thompson Sampling)
    pub load_skill: HashMap<String, BinaryBandit>,
    /// Should we probe before executing? Keyed by request_type (Thompson Sampling)
    #[serde(default)]
    pub probe_first: HashMap<String, BinaryBandit>,
    /// Phase C: Contextual spawn decisions (LinUCB, keyed by request_type)
    #[serde(default)]
    pub contextual_spawn: HashMap<String, ContextualBandit>,
    /// Phase C: Contextual skill decisions (LinUCB, keyed by request_type)
    #[serde(default)]
    pub contextual_skill: HashMap<String, ContextualBandit>,
    /// Phase C: Contextual probe decisions (LinUCB, keyed by request_type)
    #[serde(default)]
    pub contextual_probe: HashMap<String, ContextualBandit>,
}

impl BanditStore {
    /// Load from disk
    pub fn load(base: &Path) -> Self {
        let path = base.join("memory/learned/bandits.json");
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(store) = serde_json::from_str(&content) {
                return store;
            }
        }
        Self::default()
    }

    /// Save to disk
    pub fn save(&self, base: &Path) {
        let dir = base.join("memory/learned");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("bandits.json"), json);
        }
    }

    /// Should we spawn sub-agents for this request type?
    /// Returns None if not enough data, Some(bool) if confident.
    pub fn should_spawn(&self, request_type: &str) -> Option<bool> {
        let bandit = self.spawn_agents.get(request_type)?;
        if bandit.total_pulls() < 5 {
            return None; // not enough data
        }
        if bandit.confident_yes(5, 0.6) {
            Some(true)
        } else if bandit.confident_no(5, 0.6) {
            Some(false)
        } else {
            None // uncertain
        }
    }

    /// Spawn confidence for display (0.0–1.0), or None if no data
    pub fn spawn_confidence(&self, request_type: &str) -> Option<f64> {
        let bandit = self.spawn_agents.get(request_type)?;
        if bandit.total_pulls() < 5 {
            return None;
        }
        Some(bandit.yes_probability())
    }

    /// Should we pre-load a skill for this request type?
    /// Returns None if not enough data, Some(bool) if confident.
    pub fn should_load_skill(&self, request_type: &str) -> Option<bool> {
        let bandit = self.load_skill.get(request_type)?;
        if bandit.total_pulls() < 5 {
            return None;
        }
        if bandit.confident_yes(5, 0.6) {
            Some(true)
        } else if bandit.confident_no(5, 0.6) {
            Some(false)
        } else {
            None
        }
    }

    /// Should we probe before executing for this request type?
    /// Returns None if not enough data, Some(bool) if confident.
    pub fn should_probe_first(&self, request_type: &str) -> Option<bool> {
        let bandit = self.probe_first.get(request_type)?;
        if bandit.total_pulls() < 5 {
            return None;
        }
        if bandit.confident_yes(5, 0.6) {
            Some(true)
        } else if bandit.confident_no(5, 0.6) {
            Some(false)
        } else {
            None
        }
    }

    /// Update spawn bandit with outcome
    pub fn update_spawn(&mut self, request_type: &str, spawned: bool, reward: f64) {
        let bandit = self.spawn_agents
            .entry(request_type.to_string())
            .or_default();
        bandit.update(spawned, reward);
    }

    /// Update skill loading bandit with outcome
    pub fn update_skill(&mut self, request_type: &str, loaded: bool, reward: f64) {
        let bandit = self.load_skill
            .entry(request_type.to_string())
            .or_default();
        bandit.update(loaded, reward);
    }

    /// Update probe-first bandit with outcome
    pub fn update_probe_first(&mut self, request_type: &str, probed: bool, reward: f64) {
        let bandit = self.probe_first
            .entry(request_type.to_string())
            .or_default();
        bandit.update(probed, reward);
    }

    /// Get a summary of bandit recommendations for display
    #[allow(dead_code)]
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();

        for (rtype, bandit) in &self.spawn_agents {
            if bandit.yes.pulls + bandit.no.pulls >= 5 {
                let rec = if bandit.yes_probability() > 0.6 {
                    "recommended"
                } else if bandit.yes_probability() < 0.4 {
                    "not recommended"
                } else {
                    "neutral"
                };
                lines.push(format!(
                    "spawn_agents[{}]: {} ({:.0}% confidence, {} samples)",
                    rtype, rec,
                    bandit.yes_probability() * 100.0,
                    bandit.yes.pulls + bandit.no.pulls
                ));
            }
        }

        for (rtype, bandit) in &self.load_skill {
            if bandit.yes.pulls + bandit.no.pulls >= 5 {
                let rec = if bandit.yes_probability() > 0.6 {
                    "recommended"
                } else {
                    "not recommended"
                };
                lines.push(format!(
                    "load_skill[{}]: {} ({:.0}%)",
                    rtype, rec,
                    bandit.yes_probability() * 100.0
                ));
            }
        }

        for (rtype, bandit) in &self.probe_first {
            if bandit.yes.pulls + bandit.no.pulls >= 5 {
                let rec = if bandit.yes_probability() > 0.6 {
                    "recommended"
                } else if bandit.yes_probability() < 0.4 {
                    "not recommended"
                } else {
                    "neutral"
                };
                lines.push(format!(
                    "probe_first[{}]: {} ({:.0}% confidence, {} samples)",
                    rtype, rec,
                    bandit.yes_probability() * 100.0,
                    bandit.yes.pulls + bandit.no.pulls
                ));
            }
        }

        lines.join("\n")
    }
}

/// Simple pseudo-random normal using Box-Muller with time-based seed
#[allow(dead_code)]
fn pseudo_random_normal() -> f64 {
    use std::time::SystemTime;
    let seed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(42);

    // LCG random
    let u1 = ((seed.wrapping_mul(1103515245).wrapping_add(12345)) as f64) / u32::MAX as f64;
    let u2 = ((seed.wrapping_mul(214013).wrapping_add(2531011)) as f64) / u32::MAX as f64;

    // Box-Muller transform
    let u1 = u1.max(1e-10); // avoid log(0)
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

// ============================================================
// Phase C: Contextual Bandits (LinUCB)
// ============================================================

/// Number of features used by the contextual bandit
const NUM_FEATURES: usize = 8;

/// Minimum observations before LinUCB activates (per decision type)
const LINUCB_MIN_OBS: usize = 10;

/// Features extracted from a user request for contextual decisions
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestFeatures {
    pub features: [f64; NUM_FEATURES],
}

impl RequestFeatures {
    /// Extract features from a user request string
    pub fn extract(request: &str) -> Self {
        let lower = request.to_lowercase();
        let words: Vec<&str> = request.split_whitespace().collect();
        let word_count = words.len();

        let code_terms = ["function", "class", "module", "file", "import", "variable",
                          "method", "struct", "trait", "impl", "fn ", "def ", "const"];
        let error_terms = ["error", "crash", "fail", "exception", "panic", "bug",
                           "broken", "wrong", "stack trace", "traceback"];
        let data_terms = ["query", "table", "revenue", "metrics", "transaction",
                          "database", "sql", "report", "kpi", "dashboard"];
        let research_terms = ["search", "find", "compare", "market", "benchmark",
                              "competitor", "trend", "industry", "research"];

        let count_matches = |terms: &[&str]| -> f64 {
            let count = terms.iter().filter(|t| lower.contains(*t)).count();
            (count as f64 / terms.len() as f64).min(1.0)
        };

        let has_file_path = if lower.contains('/') || lower.contains(".rs")
            || lower.contains(".py") || lower.contains(".ts")
            || lower.contains(".js") || lower.contains(".go") {
            1.0
        } else {
            0.0
        };

        let is_question = if request.trim().ends_with('?') { 1.0 } else { 0.0 };

        // Complexity estimate: longer requests with more technical terms = more complex
        let complexity = ((word_count as f64 / 30.0).min(1.0)
            + count_matches(&code_terms)
            + count_matches(&data_terms))
            / 3.0;

        RequestFeatures {
            features: [
                (word_count as f64 / 50.0).min(1.0),  // 0: normalized word count
                count_matches(&code_terms),             // 1: code term density
                count_matches(&error_terms),            // 2: error term density
                count_matches(&data_terms),             // 3: data term density
                count_matches(&research_terms),         // 4: research term density
                has_file_path,                          // 5: mentions file path
                is_question,                            // 6: is a question
                complexity,                             // 7: estimated complexity
            ],
        }
    }
}

/// A contextual bandit arm using LinUCB algorithm.
/// Maintains A (d×d matrix) and b (d×1 vector) for ridge regression.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinUCBArm {
    /// A matrix (d×d) stored as flat vec, row-major
    a: Vec<f64>,
    /// b vector (d×1)
    b: Vec<f64>,
    /// Number of observations
    observations: usize,
}

impl LinUCBArm {
    fn new() -> Self {
        let d = NUM_FEATURES;
        // Initialize A as identity matrix
        let mut a = vec![0.0; d * d];
        for i in 0..d {
            a[i * d + i] = 1.0;
        }
        Self {
            a,
            b: vec![0.0; d],
            observations: 0,
        }
    }

    /// Compute UCB score for this arm given features
    /// UCB = θᵀx + α * sqrt(xᵀ A⁻¹ x)
    fn ucb(&self, features: &[f64; NUM_FEATURES], alpha: f64) -> f64 {
        let d = NUM_FEATURES;

        // Compute A⁻¹ (simple Gauss-Jordan for small d=8)
        let a_inv = match invert_matrix(&self.a, d) {
            Some(inv) => inv,
            None => return 0.5, // fallback if singular
        };

        // θ = A⁻¹ b
        let theta = mat_vec_mul(&a_inv, &self.b, d);

        // θᵀx
        let expected: f64 = theta.iter().zip(features.iter()).map(|(t, x)| t * x).sum();

        // xᵀ A⁻¹ x
        let a_inv_x = mat_vec_mul(&a_inv, features, d);
        let uncertainty: f64 = features.iter().zip(a_inv_x.iter()).map(|(x, ax)| x * ax).sum();

        expected + alpha * uncertainty.max(0.0).sqrt()
    }

    /// Update arm with observation: A += xxᵀ, b += reward * x
    fn update(&mut self, features: &[f64; NUM_FEATURES], reward: f64) {
        let d = NUM_FEATURES;
        // A += x xᵀ
        for i in 0..d {
            for j in 0..d {
                self.a[i * d + j] += features[i] * features[j];
            }
        }
        // b += reward * x
        for i in 0..d {
            self.b[i] += reward * features[i];
        }
        self.observations += 1;
    }
}

/// Contextual bandit for a binary decision (yes/no) using LinUCB
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextualBandit {
    pub yes_arm: LinUCBArm,
    pub no_arm: LinUCBArm,
    /// Exploration parameter (higher = more exploration)
    pub alpha: f64,
}

impl Default for ContextualBandit {
    fn default() -> Self {
        Self {
            yes_arm: LinUCBArm::new(),
            no_arm: LinUCBArm::new(),
            alpha: 1.0,
        }
    }
}

impl ContextualBandit {
    /// Total observations across both arms
    pub fn total_observations(&self) -> usize {
        self.yes_arm.observations + self.no_arm.observations
    }

    /// Choose yes or no based on contextual features
    pub fn choose(&self, features: &RequestFeatures) -> bool {
        let yes_ucb = self.yes_arm.ucb(&features.features, self.alpha);
        let no_ucb = self.no_arm.ucb(&features.features, self.alpha);
        yes_ucb > no_ucb
    }

    /// Update the chosen arm with the observed reward
    pub fn update(&mut self, features: &RequestFeatures, chose_yes: bool, reward: f64) {
        if chose_yes {
            self.yes_arm.update(&features.features, reward);
        } else {
            self.no_arm.update(&features.features, reward);
        }
    }
}

// === Linear algebra helpers for small matrices ===

/// Multiply matrix (d×d, row-major) by vector (d×1)
fn mat_vec_mul(mat: &[f64], vec: &[f64], d: usize) -> Vec<f64> {
    let mut result = vec![0.0; d];
    for i in 0..d {
        for j in 0..d {
            result[i] += mat[i * d + j] * vec[j];
        }
    }
    result
}

/// Invert a d×d matrix using Gauss-Jordan elimination.
/// Returns None if the matrix is singular.
fn invert_matrix(mat: &[f64], d: usize) -> Option<Vec<f64>> {
    // Augmented matrix [A | I]
    let mut aug = vec![0.0; d * 2 * d];
    for i in 0..d {
        for j in 0..d {
            aug[i * 2 * d + j] = mat[i * d + j];
        }
        aug[i * 2 * d + d + i] = 1.0;
    }

    // Forward elimination with partial pivoting
    for col in 0..d {
        // Find pivot
        let mut max_row = col;
        let mut max_val = aug[col * 2 * d + col].abs();
        for row in (col + 1)..d {
            let val = aug[row * 2 * d + col].abs();
            if val > max_val {
                max_val = val;
                max_row = row;
            }
        }

        if max_val < 1e-12 {
            return None; // singular
        }

        // Swap rows
        if max_row != col {
            for j in 0..(2 * d) {
                let tmp = aug[col * 2 * d + j];
                aug[col * 2 * d + j] = aug[max_row * 2 * d + j];
                aug[max_row * 2 * d + j] = tmp;
            }
        }

        // Scale pivot row
        let pivot = aug[col * 2 * d + col];
        for j in 0..(2 * d) {
            aug[col * 2 * d + j] /= pivot;
        }

        // Eliminate column
        for row in 0..d {
            if row == col {
                continue;
            }
            let factor = aug[row * 2 * d + col];
            for j in 0..(2 * d) {
                aug[row * 2 * d + j] -= factor * aug[col * 2 * d + j];
            }
        }
    }

    // Extract inverse from right half
    let mut inv = vec![0.0; d * d];
    for i in 0..d {
        for j in 0..d {
            inv[i * d + j] = aug[i * 2 * d + d + j];
        }
    }

    Some(inv)
}

// === Integration: BanditStore contextual methods ===

impl BanditStore {
    /// Contextual decision: should we spawn sub-agents?
    /// Uses LinUCB if enough data, falls back to Thompson Sampling.
    pub fn should_spawn_contextual(
        &self,
        request_type: &str,
        features: &RequestFeatures,
    ) -> Option<bool> {
        // Try contextual bandit first
        if let Some(ctx) = self.contextual_spawn.get(request_type) {
            if ctx.total_observations() >= LINUCB_MIN_OBS {
                return Some(ctx.choose(features));
            }
        }
        // Fall back to Thompson Sampling
        self.should_spawn(request_type)
    }

    /// Contextual decision: should we load a skill?
    pub fn should_load_skill_contextual(
        &self,
        request_type: &str,
        features: &RequestFeatures,
    ) -> Option<bool> {
        if let Some(ctx) = self.contextual_skill.get(request_type) {
            if ctx.total_observations() >= LINUCB_MIN_OBS {
                return Some(ctx.choose(features));
            }
        }
        self.should_load_skill(request_type)
    }

    /// Update contextual spawn bandit
    pub fn update_spawn_contextual(
        &mut self,
        request_type: &str,
        features: &RequestFeatures,
        spawned: bool,
        reward: f64,
    ) {
        let ctx = self.contextual_spawn
            .entry(request_type.to_string())
            .or_default();
        ctx.update(features, spawned, reward);
    }

    /// Update contextual skill bandit
    pub fn update_skill_contextual(
        &mut self,
        request_type: &str,
        features: &RequestFeatures,
        loaded: bool,
        reward: f64,
    ) {
        let ctx = self.contextual_skill
            .entry(request_type.to_string())
            .or_default();
        ctx.update(features, loaded, reward);
    }

    /// Contextual decision: should we probe before executing?
    pub fn should_probe_first_contextual(
        &self,
        request_type: &str,
        features: &RequestFeatures,
    ) -> Option<bool> {
        if let Some(ctx) = self.contextual_probe.get(request_type) {
            if ctx.total_observations() >= LINUCB_MIN_OBS {
                return Some(ctx.choose(features));
            }
        }
        self.should_probe_first(request_type)
    }

    /// Update contextual probe bandit
    pub fn update_probe_first_contextual(
        &mut self,
        request_type: &str,
        features: &RequestFeatures,
        probed: bool,
        reward: f64,
    ) {
        let ctx = self.contextual_probe
            .entry(request_type.to_string())
            .or_default();
        ctx.update(features, probed, reward);
    }
}
