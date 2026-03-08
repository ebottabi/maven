//! OAuth 2.0 flow management for external service integrations.
//!
//! Supports two providers: Google (Gmail, Calendar, Drive, Contacts, Tasks)
//! and Microsoft (Outlook, Calendar, OneDrive, To Do).
//!
//! Uses the Authorization Code flow with PKCE — no client_secret needed for
//! desktop apps. The flow:
//!
//! 1. Agent (or user) triggers auth for a provider via `/auth google`.
//! 2. Runtime opens a browser to the provider's consent page.
//! 3. A local HTTP server on :8765 catches the redirect with the auth code.
//! 4. Runtime exchanges the code for access + refresh tokens.
//! 5. Tokens are encrypted and stored in `~/.maven-runtime/credentials/`.
//!
//! On subsequent use, tokens are loaded from the vault and refreshed if expired.

pub mod vault;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Supported OAuth providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provider {
    Google,
    Microsoft,
}

impl Provider {
    pub fn as_str(&self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Microsoft => "microsoft",
        }
    }
}

/// OAuth configuration for a provider, loaded from environment variables.
#[derive(Debug, Clone)]
pub struct OAuthConfig {
    pub provider: Provider,
    pub client_id: String,
    pub auth_url: String,
    pub token_url: String,
    pub scopes: Vec<String>,
    pub redirect_uri: String,
}

impl OAuthConfig {
    /// Load Google OAuth config from environment. Returns None if GOOGLE_CLIENT_ID
    /// is not set — meaning the user hasn't configured Google integration.
    pub fn google_from_env() -> Option<Self> {
        let client_id = std::env::var("GOOGLE_CLIENT_ID").ok()?;
        Some(Self {
            provider: Provider::Google,
            client_id,
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            scopes: vec![
                "https://www.googleapis.com/auth/gmail.modify".into(),
                "https://www.googleapis.com/auth/calendar".into(),
                "https://www.googleapis.com/auth/drive.readonly".into(),
                "https://www.googleapis.com/auth/contacts.readonly".into(),
                "https://www.googleapis.com/auth/tasks".into(),
            ],
            redirect_uri: "http://localhost:8765/callback".into(),
        })
    }

    /// Load Microsoft OAuth config from environment. Returns None if
    /// MICROSOFT_CLIENT_ID is not set.
    pub fn microsoft_from_env() -> Option<Self> {
        let client_id = std::env::var("MICROSOFT_CLIENT_ID").ok()?;
        Some(Self {
            provider: Provider::Microsoft,
            client_id,
            auth_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
            token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
            scopes: vec![
                "Mail.ReadWrite".into(),
                "Calendars.ReadWrite".into(),
                "Files.Read".into(),
                "Contacts.Read".into(),
                "Tasks.ReadWrite".into(),
            ],
            redirect_uri: "http://localhost:8765/callback".into(),
        })
    }
}

/// Stored token set for a provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: String,
    /// ISO 8601 expiry time for the access token.
    pub expires_at: String,
    pub scopes: Vec<String>,
    pub provider: String,
}

impl TokenSet {
    /// Whether the access token has expired (with 5-minute buffer).
    pub fn is_expired(&self) -> bool {
        let now = chrono::Utc::now();
        match chrono::DateTime::parse_from_rfc3339(&self.expires_at) {
            Ok(expiry) => now >= expiry - chrono::Duration::minutes(5),
            Err(_) => true,
        }
    }
}

/// Get a valid access token for a provider, refreshing if needed.
/// Returns None if no credentials exist for this provider.
pub async fn get_token(base: &Path, provider: Provider) -> Option<String> {
    let tokens = vault::load_tokens(base, provider)?;

    if tokens.is_expired() {
        let config = match provider {
            Provider::Google => OAuthConfig::google_from_env()?,
            Provider::Microsoft => OAuthConfig::microsoft_from_env()?,
        };

        match refresh_token(&config, &tokens.refresh_token).await {
            Ok(new_tokens) => {
                vault::save_tokens(base, provider, &new_tokens);
                Some(new_tokens.access_token)
            }
            Err(e) => {
                tracing::debug!(provider = provider.as_str(), error = %e, "Token refresh failed");
                None
            }
        }
    } else {
        Some(tokens.access_token)
    }
}

/// Exchange a refresh token for a new access token.
async fn refresh_token(config: &OAuthConfig, refresh_tok: &str) -> Result<TokenSet, String> {
    let client = reqwest::Client::new();

    let mut params = HashMap::new();
    params.insert("grant_type", "refresh_token");
    params.insert("refresh_token", refresh_tok);
    params.insert("client_id", &config.client_id);

    let response = client
        .post(&config.token_url)
        .form(&params)
        .send()
        .await
        .map_err(|e| format!("HTTP error during token refresh: {e}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Token refresh failed ({status}): {body}"));
    }

    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse token response: {e}"))?;

    let access_token = body["access_token"]
        .as_str()
        .ok_or("No access_token in refresh response")?
        .to_string();

    let expires_in = body["expires_in"].as_u64().unwrap_or(3600);
    let expires_at =
        (chrono::Utc::now() + chrono::Duration::seconds(expires_in as i64)).to_rfc3339();

    let new_refresh = body["refresh_token"]
        .as_str()
        .unwrap_or(refresh_tok)
        .to_string();

    Ok(TokenSet {
        access_token,
        refresh_token: new_refresh,
        expires_at,
        scopes: config.scopes.clone(),
        provider: config.provider.as_str().to_string(),
    })
}

/// Initiate the OAuth flow for a provider. Opens the browser and waits for
/// the callback on localhost:8765.
pub async fn initiate_flow(base: &Path, provider: Provider) -> Result<TokenSet, String> {
    let config = match provider {
        Provider::Google => {
            OAuthConfig::google_from_env().ok_or("GOOGLE_CLIENT_ID not set in .env")?
        }
        Provider::Microsoft => {
            OAuthConfig::microsoft_from_env().ok_or("MICROSOFT_CLIENT_ID not set in .env")?
        }
    };

    let (verifier, challenge) = generate_pkce();

    let auth_url = format!(
        "{}?client_id={}&redirect_uri={}&response_type=code&scope={}\
         &code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent",
        config.auth_url,
        urlencod(&config.client_id),
        urlencod(&config.redirect_uri),
        urlencod(&config.scopes.join(" ")),
        urlencod(&challenge),
    );

    let _ = open_browser(&auth_url);
    println!(
        "  Opening browser for {} authorization...",
        provider.as_str()
    );
    println!("  If the browser didn't open, visit:\n  {}\n", auth_url);

    let code = wait_for_callback().await?;
    let tokens = exchange_code(&config, &code, &verifier).await?;

    vault::save_tokens(base, provider, &tokens);
    Ok(tokens)
}

/// Exchange an authorization code for tokens.
async fn exchange_code(
    config: &OAuthConfig,
    code: &str,
    verifier: &str,
) -> Result<TokenSet, String> {
    let client = reqwest::Client::new();

    let mut params = HashMap::new();
    params.insert("grant_type", "authorization_code");
    params.insert("code", code);
    params.insert("redirect_uri", &config.redirect_uri);
    params.insert("client_id", &config.client_id);
    params.insert("code_verifier", verifier);

    let response = client
        .post(&config.token_url)
        .form(&params)
        .send()
        .await
        .map_err(|e| format!("HTTP error during code exchange: {e}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Code exchange failed ({status}): {body}"));
    }

    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse token response: {e}"))?;

    let access_token = body["access_token"]
        .as_str()
        .ok_or("No access_token in response")?
        .to_string();
    let refresh_tok = body["refresh_token"]
        .as_str()
        .ok_or("No refresh_token — did you include access_type=offline?")?
        .to_string();
    let expires_in = body["expires_in"].as_u64().unwrap_or(3600);
    let expires_at =
        (chrono::Utc::now() + chrono::Duration::seconds(expires_in as i64)).to_rfc3339();

    Ok(TokenSet {
        access_token,
        refresh_token: refresh_tok,
        expires_at,
        scopes: config.scopes.clone(),
        provider: config.provider.as_str().to_string(),
    })
}

/// Generate a PKCE code verifier and S256 challenge.
fn generate_pkce() -> (String, String) {
    use base64::Engine;
    use sha2::{Digest, Sha256};

    let mut verifier_bytes = [0u8; 32];
    getrandom::fill(&mut verifier_bytes).expect("random bytes for PKCE");
    let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(verifier_bytes);

    let hash = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash);

    (verifier, challenge)
}

/// Wait for the OAuth callback on localhost:8765. Returns the authorization code.
async fn wait_for_callback() -> Result<String, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:8765")
        .await
        .map_err(|e| format!("Failed to bind callback server on :8765: {e}"))?;

    println!("  Waiting for authorization callback on http://localhost:8765/callback ...");

    let (mut stream, _) = listener
        .accept()
        .await
        .map_err(|e| format!("Failed to accept callback connection: {e}"))?;

    let mut buf = vec![0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("Failed to read callback request: {e}"))?;
    let request = String::from_utf8_lossy(&buf[..n]);

    // Extract code from: GET /callback?code=XXX&...
    let code = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|path| {
            path.split('?')
                .nth(1)?
                .split('&')
                .find(|p| p.starts_with("code="))
                .map(|p| p.strip_prefix("code=").unwrap_or("").to_string())
        })
        .ok_or("No authorization code in callback URL")?;

    let response_html = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n\
        <html><body><h2>Authorization successful!</h2>\
        <p>You can close this tab and return to the terminal.</p></body></html>";
    let _ = stream.write_all(response_html.as_bytes()).await;

    Ok(code)
}

fn open_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    Ok(())
}

/// Get a valid token for whichever OAuth provider is available.
/// Tries Google first, then Microsoft. Returns the token and provider.
pub async fn get_available_token(base: &Path) -> Option<(String, Provider)> {
    if let Some(token) = get_token(base, Provider::Google).await {
        Some((token, Provider::Google))
    } else if let Some(token) = get_token(base, Provider::Microsoft).await {
        Some((token, Provider::Microsoft))
    } else {
        None
    }
}

/// Minimal URL encoding for query parameters.
fn urlencod(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => result.push(c),
            _ => {
                for byte in c.to_string().as_bytes() {
                    result.push_str(&format!("%{:02X}", byte));
                }
            }
        }
    }
    result
}
