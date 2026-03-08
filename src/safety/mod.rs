pub mod action_log;
pub mod limits;

/// Check SQL for forbidden DDL/DML statements. Returns violation message if blocked.
pub fn check_sql(sql: &str) -> Option<String> {
    let upper = sql.to_uppercase();

    let forbidden = [
        "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "TRUNCATE", "CREATE", "GRANT", "REVOKE",
    ];

    for keyword in &forbidden {
        if upper.split_whitespace().any(|w| w == *keyword) {
            return Some(format!("Blocked: SQL contains forbidden statement '{keyword}'"));
        }
    }

    None
}

/// Inject LIMIT if the SQL doesn't already have one
pub fn ensure_limit(sql: &str, default_limit: u64) -> String {
    let upper = sql.to_uppercase();
    if upper.contains("LIMIT") {
        sql.to_string()
    } else {
        format!("{sql} LIMIT {default_limit}")
    }
}
