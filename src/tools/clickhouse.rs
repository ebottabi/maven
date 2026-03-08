use crate::error::{AgentError, Result};
use crate::safety;

pub async fn query(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let sql = args["sql"].as_str().unwrap_or_default();
    let format = args["format"].as_str().unwrap_or("CSVWithNames");

    // Safety: only SELECT allowed
    if let Some(violation) = safety::check_sql(sql) {
        return Ok(violation);
    }

    // Auto-inject LIMIT
    let sql = safety::ensure_limit(sql, 10_000);

    let host = std::env::var("CLICKHOUSE_HOST")
        .map_err(|_| AgentError::Config("CLICKHOUSE_HOST not set".into()))?;
    let port = std::env::var("CLICKHOUSE_PORT").unwrap_or_else(|_| "8123".into());
    let database = std::env::var("CLICKHOUSE_DATABASE").unwrap_or_else(|_| "default".into());
    let user = std::env::var("CLICKHOUSE_USER").unwrap_or_else(|_| "default".into());
    let password = std::env::var("CLICKHOUSE_PASSWORD").unwrap_or_default();

    let url = format!("http://{host}:{port}/?database={database}&max_execution_time=30");
    let query = format!("{sql} FORMAT {format}");

    let client = reqwest::Client::new();
    let response = client
        .post(&url)
        .header("X-ClickHouse-User", &user)
        .header("X-ClickHouse-Key", &password)
        .body(query)
        .timeout(std::time::Duration::from_secs(35))
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "clickhouse_query".into(),
            message: format!("HTTP error: {e}"),
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Ok(format!("ClickHouse error {status}: {body}"));
    }

    let body = response.text().await.map_err(|e| AgentError::Tool {
        tool: "clickhouse_query".into(),
        message: format!("Read error: {e}"),
    })?;

    if body.is_empty() {
        Ok("(empty result)".into())
    } else {
        Ok(body)
    }
}

/// Run a test query with LIMIT 10. Returns Ok((row_count, duration_ms)) on success,
/// or the error message on failure.
pub async fn test_query(sql: &str) -> std::result::Result<(usize, u128), String> {
    use std::time::Instant;

    // Strip existing LIMIT and add LIMIT 10
    let test_sql = replace_limit(sql, 10);
    let start = Instant::now();

    let host = std::env::var("CLICKHOUSE_HOST").map_err(|_| "CLICKHOUSE_HOST not set".to_string())?;
    let port = std::env::var("CLICKHOUSE_PORT").unwrap_or_else(|_| "8123".into());
    let database = std::env::var("CLICKHOUSE_DATABASE").unwrap_or_else(|_| "default".into());
    let user = std::env::var("CLICKHOUSE_USER").unwrap_or_else(|_| "default".into());
    let password = std::env::var("CLICKHOUSE_PASSWORD").unwrap_or_default();

    let url = format!("http://{host}:{port}/?database={database}&max_execution_time=10");
    let query_str = format!("{test_sql} FORMAT CSVWithNames");

    let client = reqwest::Client::new();
    let response = client
        .post(&url)
        .header("X-ClickHouse-User", &user)
        .header("X-ClickHouse-Key", &password)
        .body(query_str)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("HTTP error: {e}"))?;

    let duration_ms = start.elapsed().as_millis();

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("ClickHouse error {status}: {body}"));
    }

    let body = response.text().await.map_err(|e| format!("Read error: {e}"))?;
    // Count rows (subtract 1 for header)
    let row_count = body.lines().count().saturating_sub(1);

    Ok((row_count, duration_ms))
}

/// Replace or add LIMIT clause in SQL
fn replace_limit(sql: &str, new_limit: usize) -> String {
    let upper = sql.to_uppercase();
    if let Some(pos) = upper.rfind("LIMIT") {
        // Find the end of the LIMIT clause (number after LIMIT)
        let after_limit = &sql[pos + 5..];
        let num_end = after_limit
            .trim_start()
            .find(|c: char| !c.is_ascii_digit())
            .map(|i| pos + 5 + after_limit.len() - after_limit.trim_start().len() + i)
            .unwrap_or(sql.len());
        format!("{}LIMIT {}{}", &sql[..pos], new_limit, &sql[num_end..])
    } else {
        // No LIMIT — append one
        format!("{} LIMIT {}", sql.trim_end_matches(';').trim(), new_limit)
    }
}

pub async fn schema_discover(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;
    let table = args["table"].as_str().unwrap_or("*");

    let cache_dir = crate::config::runtime_dir().join("memory/schemas");
    let _ = std::fs::create_dir_all(&cache_dir);

    if table == "*" || table.is_empty() {
        let cache_file = cache_dir.join("_tables.txt");

        if let Ok(metadata) = std::fs::metadata(&cache_file) {
            if let Ok(modified) = metadata.modified() {
                if modified.elapsed().unwrap_or_default().as_secs() < 3600 {
                    if let Ok(cached) = std::fs::read_to_string(&cache_file) {
                        return Ok(format!("(cached)\n{cached}"));
                    }
                }
            }
        }

        let sql = "SELECT name, engine, total_rows, formatReadableSize(total_bytes) as size FROM system.tables WHERE database = currentDatabase() ORDER BY name FORMAT CSVWithNames";
        let result = run_sql(sql).await?;
        let _ = std::fs::write(&cache_file, &result);
        Ok(result)
    } else {
        let cache_file = cache_dir.join(format!("{table}.json"));

        if let Ok(metadata) = std::fs::metadata(&cache_file) {
            if let Ok(modified) = metadata.modified() {
                if modified.elapsed().unwrap_or_default().as_secs() < 3600 {
                    if let Ok(cached) = std::fs::read_to_string(&cache_file) {
                        return Ok(format!("(cached)\n{cached}"));
                    }
                }
            }
        }

        let sql = format!(
            "SELECT name, type, comment FROM system.columns WHERE database = currentDatabase() AND table = '{table}' ORDER BY position FORMAT CSVWithNames"
        );
        let result = run_sql(&sql).await?;

        let count_sql = format!("SELECT count() as row_count FROM {table} FORMAT CSVWithNames");
        let count_result = run_sql(&count_sql).await.unwrap_or_default();

        let sample_sql = format!("SELECT * FROM {table} LIMIT 3 FORMAT CSVWithNames");
        let sample_result = run_sql(&sample_sql).await.unwrap_or_default();

        let full_result = format!(
            "=== Columns ===\n{result}\n=== Row Count ===\n{count_result}\n=== Sample (3 rows) ===\n{sample_result}"
        );

        let _ = std::fs::write(&cache_file, &full_result);
        Ok(full_result)
    }
}

async fn run_sql(sql: &str) -> Result<String> {
    let host = std::env::var("CLICKHOUSE_HOST")
        .map_err(|_| AgentError::Config("CLICKHOUSE_HOST not set".into()))?;
    let port = std::env::var("CLICKHOUSE_PORT").unwrap_or_else(|_| "8123".into());
    let database = std::env::var("CLICKHOUSE_DATABASE").unwrap_or_else(|_| "default".into());
    let user = std::env::var("CLICKHOUSE_USER").unwrap_or_else(|_| "default".into());
    let password = std::env::var("CLICKHOUSE_PASSWORD").unwrap_or_default();

    let url = format!("http://{host}:{port}/?database={database}&max_execution_time=30");

    let client = reqwest::Client::new();
    let response = client
        .post(&url)
        .header("X-ClickHouse-User", &user)
        .header("X-ClickHouse-Key", &password)
        .body(sql.to_string())
        .timeout(std::time::Duration::from_secs(35))
        .send()
        .await
        .map_err(|e| AgentError::Tool {
            tool: "clickhouse".into(),
            message: format!("HTTP error: {e}"),
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(AgentError::Tool {
            tool: "clickhouse".into(),
            message: format!("ClickHouse error {status}: {body}"),
        });
    }

    response.text().await.map_err(|e| AgentError::Tool {
        tool: "clickhouse".into(),
        message: format!("Read error: {e}"),
    })
}
