//! Headless browser tools via Chrome DevTools Protocol (chromiumoxide).
//!
//! Two tools:
//! - `browser_open` — navigate to a URL, return page content and interactive elements
//! - `browser_action` — perform actions on the current page (click, type, scroll, etc.)
//!
//! The browser session persists across tool calls within a conversation. Chrome
//! is lazily started on the first `browser_open` call and reuses the same tab
//! for subsequent actions.
//!
//! Requires Chrome or Chromium installed on the system.

use crate::error::{AgentError, Result};
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::emulation::SetDeviceMetricsOverrideParams;
use chromiumoxide::Page;
use futures::StreamExt;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Fixed viewport dimensions — ensures consistent screenshot sizing.
const VIEWPORT_WIDTH: i64 = 1680;
const VIEWPORT_HEIGHT: i64 = 1050;

/// Global browser state — lazily initialized on first use.
static BROWSER: tokio::sync::OnceCell<Browser> = tokio::sync::OnceCell::const_new();
static CURRENT_PAGE: Mutex<Option<Arc<Page>>> = Mutex::const_new(None);

/// Detect the Chrome/Chromium binary path on the system.
fn detect_chrome_path() -> Option<String> {
    let candidates = [
        // Chromium first (preferred — lightweight, no profile conflicts)
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/opt/homebrew/bin/chromium",
        "/usr/local/bin/chromium",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/snap/bin/chromium",
        // Chrome fallback
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
    ];

    for path in &candidates {
        if std::path::Path::new(path).exists() {
            return Some(path.to_string());
        }
    }

    // Try `which` as a last resort
    if let Ok(output) = std::process::Command::new("which").arg("chromium").output() {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path.is_empty() {
                return Some(path);
            }
        }
    }
    if let Ok(output) = std::process::Command::new("which").arg("google-chrome").output() {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path.is_empty() {
                return Some(path);
            }
        }
    }

    None
}

/// Get or create the browser instance. Starts Chrome on first call.
async fn ensure_browser() -> Result<&'static Browser> {
    BROWSER
        .get_or_try_init(|| async {
            // Use a fresh temp directory per session to avoid stale
            // SingletonLock files from previous crashed sessions.
            let session_id = uuid::Uuid::new_v4().to_string();
            let data_dir = std::env::temp_dir().join(format!("maven-chrome-{}", &session_id[..8]));
            // Clean any stale dirs from previous sessions
            let _ = clean_old_chrome_dirs();
            let _ = std::fs::create_dir_all(&data_dir);

            let mut builder = BrowserConfig::builder();
            builder = builder
                .no_sandbox()
                .window_size(VIEWPORT_WIDTH as u32, VIEWPORT_HEIGHT as u32)
                .arg("--headless=new")
                .arg("--disable-gpu")
                .arg("--disable-dev-shm-usage")
                .arg("--no-first-run")
                .arg("--no-default-browser-check")
                .arg("--disable-background-networking")
                .user_data_dir(&data_dir);

            // Set explicit Chrome path if auto-detection doesn't find it
            if let Some(chrome_path) = detect_chrome_path() {
                tracing::info!(path = %chrome_path, "Using detected Chrome binary");
                builder = builder.chrome_executable(chrome_path);
            }

            let config = builder.build()
                .map_err(|e| AgentError::Tool {
                    tool: "browser".into(),
                    message: format!("Browser config error: {e}"),
                })?;

            let (browser, mut handler) =
                Browser::launch(config).await.map_err(|e| AgentError::Tool {
                    tool: "browser".into(),
                    message: format!(
                        "Failed to launch Chrome: {e}. \
                         Is Chrome or Chromium installed? \
                         Try: brew install --cask chromium (macOS) or \
                         apt install chromium-browser (Linux)"
                    ),
                })?;

            // Spawn the CDP handler on a dedicated OS thread with its own
            // tokio runtime.  The BROWSER lives in a static OnceCell so it
            // outlives any single agent conversation.  If we used tokio::spawn
            // the handler would be tied to the per-conversation single-threaded
            // runtime and die when that runtime is dropped, leaving the cached
            // Browser with dead channels ("receiver is gone").
            std::thread::Builder::new()
                .name("cdp-handler".into())
                .spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("cdp-handler runtime");
                    rt.block_on(async move {
                        while let Some(h) = handler.next().await {
                            if h.is_err() {
                                break;
                            }
                        }
                    });
                })
                .expect("Failed to spawn cdp-handler thread");

            Ok(browser)
        })
        .await
}

/// Navigate to a URL and return the page content with interactive elements.
pub async fn open(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let url = args["url"].as_str().unwrap_or_default();
    if url.is_empty() {
        return Ok("Error: 'url' is required".into());
    }

    let wait_secs = args["wait"].as_u64().unwrap_or(2);

    let browser = ensure_browser().await?;

    // Create a new page or reuse the existing one
    let page = browser
        .new_page(url)
        .await
        .map_err(|e| AgentError::Tool {
            tool: "browser_open".into(),
            message: format!("Failed to open page: {e}"),
        })?;

    // Force viewport size via CDP — prevents headless Chrome from using
    // inconsistent viewport dimensions across pages/navigations.
    page.execute(SetDeviceMetricsOverrideParams::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
        1.0,  // device scale factor
        false, // not mobile
    ))
    .await
    .ok();

    // Wait for the page to load
    tokio::time::sleep(std::time::Duration::from_secs(wait_secs)).await;

    let page = Arc::new(page);

    // Get page title
    let title = page
        .evaluate("document.title")
        .await
        .map(|v| v.into_value::<String>().unwrap_or_default())
        .unwrap_or_default();

    // Get page URL (may have redirected)
    let current_url = page
        .evaluate("window.location.href")
        .await
        .map(|v| v.into_value::<String>().unwrap_or_default())
        .unwrap_or_default();

    // Extract visible text content
    let text = page
        .evaluate("document.body.innerText")
        .await
        .map(|v| v.into_value::<String>().unwrap_or_default())
        .unwrap_or_default();

    // Extract interactive elements (links, buttons, inputs) with indices
    let elements_js = r#"
        (() => {
            const elements = [];
            const selectors = 'a[href], button, input, select, textarea, [role="button"], [onclick]';
            document.querySelectorAll(selectors).forEach((el, i) => {
                if (i >= 50) return;
                const rect = el.getBoundingClientRect();
                if (rect.width === 0 && rect.height === 0) return;
                const tag = el.tagName.toLowerCase();
                const text = (el.innerText || el.value || el.placeholder || el.getAttribute('aria-label') || '').trim().substring(0, 60);
                const type = el.type || '';
                const href = el.href || '';
                let desc = `[${elements.length}] ${tag}`;
                if (type) desc += `(${type})`;
                desc += `: "${text}"`;
                if (href && tag === 'a') desc += ` → ${href.substring(0, 80)}`;
                elements.push(desc);
            });
            return elements.join('\n');
        })()
    "#;

    let elements = page
        .evaluate(elements_js)
        .await
        .map(|v| v.into_value::<String>().unwrap_or_default())
        .unwrap_or_default();

    // Auto-screenshot after navigation
    let screenshot_path = take_screenshot(&page, &title).await;

    // Store the current page for subsequent actions
    {
        let mut current = CURRENT_PAGE.lock().await;
        *current = Some(page);
    }

    // Truncate text to 10KB
    let truncated_text = truncate(&text, 10_000);

    let mut output = format!("Page: {}\nURL: {}\n", title, current_url);
    if let Some(ref path) = screenshot_path {
        output.push_str(&format!("Screenshot: {}\n", path));
    }
    output.push('\n');
    output.push_str("--- Content ---\n");
    output.push_str(truncated_text);
    output.push_str("\n\n--- Interactive Elements ---\n");
    if elements.is_empty() {
        output.push_str("(no interactive elements found)\n");
    } else {
        output.push_str(&elements);
    }

    Ok(output)
}

/// Perform an action on the current page.
pub async fn action(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let action = args["action"].as_str().unwrap_or_default();
    if action.is_empty() {
        return Ok("Error: 'action' is required (click, type, scroll, extract, wait, back, forward)".into());
    }

    let page_guard = CURRENT_PAGE.lock().await;
    let page = match page_guard.as_ref() {
        Some(p) => p.clone(),
        None => return Ok("No page open. Use browser_open first.".into()),
    };
    drop(page_guard); // Release lock before await points

    let result = match action {
        "click" => action_click(&page, &args).await,
        "type" => action_type(&page, &args).await,
        "scroll" => action_scroll(&page, &args).await,
        "extract" => action_extract(&page, &args).await,
        "screenshot" => action_screenshot(&page, &args).await,
        "wait" => action_wait(&args).await,
        "back" => {
            page.evaluate("window.history.back()").await.ok();
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            Ok("Navigated back.".into())
        }
        "forward" => {
            page.evaluate("window.history.forward()").await.ok();
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            Ok("Navigated forward.".into())
        }
        other => Ok(format!(
            "Unknown action '{}'. Use: click, type, scroll, extract, wait, back, forward",
            other
        )),
    };

    // Auto-screenshot after every action (except screenshot/extract which don't change state)
    if action != "screenshot" && action != "extract" {
        let label = format!("{}_{}", action, args.get("selector")
            .or_else(|| args.get("index"))
            .and_then(|v| v.as_str().map(String::from).or_else(|| Some(v.to_string())))
            .unwrap_or_else(|| "page".into()));
        if let Some(path) = take_screenshot(&page, &label).await {
            // Append screenshot path to the result
            if let Ok(ref text) = result {
                return Ok(format!("{}\nScreenshot: {}", text, path));
            }
        }
    }

    result
}

async fn action_click(page: &Page, args: &serde_json::Value) -> Result<String> {
    let selector = args["selector"].as_str().unwrap_or("");
    let index = args["index"].as_u64();

    if selector.is_empty() && index.is_none() {
        return Ok("Error: 'selector' (CSS) or 'index' (element number) is required for click".into());
    }

    if let Some(idx) = index {
        // Highlight + click by element index
        let js = format!(
            r#"
            (() => {{
                const selectors = 'a[href], button, input, select, textarea, [role="button"], [onclick]';
                const els = Array.from(document.querySelectorAll(selectors)).filter(el => {{
                    const r = el.getBoundingClientRect();
                    return r.width > 0 && r.height > 0;
                }});
                if ({idx} >= els.length) {{
                    return 'Error: index {idx} out of range (found ' + els.length + ' elements)';
                }}
                const el = els[{idx}];
                // Visual indicator: red border + click cursor overlay
                el.style.outline = '3px solid #ff0000';
                el.style.outlineOffset = '2px';
                el.style.boxShadow = '0 0 12px rgba(255,0,0,0.5)';
                const label = document.createElement('div');
                label.textContent = '🖱 CLICK [' + {idx} + ']';
                label.style.cssText = 'position:fixed;top:8px;right:8px;background:#ff0000;color:#fff;padding:6px 14px;border-radius:6px;font:bold 14px sans-serif;z-index:999999;pointer-events:none;';
                document.body.appendChild(label);
                el.scrollIntoView({{block:'center'}});
                return 'highlight_ok:' + (el.innerText || el.tagName).substring(0, 50);
            }})()
            "#,
            idx = idx
        );

        let highlight_result = page.evaluate(js).await
            .map(|v| v.into_value::<String>().unwrap_or_default())
            .unwrap_or_default();

        if highlight_result.starts_with("Error:") {
            return Ok(highlight_result);
        }

        // Screenshot with the highlight visible (before click)
        take_screenshot(page, &format!("click_{}_before", idx)).await;

        // Now click
        let click_js = format!(
            r#"
            (() => {{
                const selectors = 'a[href], button, input, select, textarea, [role="button"], [onclick]';
                const els = Array.from(document.querySelectorAll(selectors)).filter(el => {{
                    const r = el.getBoundingClientRect();
                    return r.width > 0 && r.height > 0;
                }});
                els[{idx}].style.outline = '';
                els[{idx}].style.outlineOffset = '';
                els[{idx}].style.boxShadow = '';
                document.querySelectorAll('[data-maven-label]').forEach(e => e.remove());
                const labels = document.querySelectorAll('div');
                labels.forEach(l => {{ if (l.textContent && l.textContent.includes('CLICK [')) l.remove(); }});
                els[{idx}].click();
                return 'Clicked element ' + {idx} + ': ' + (els[{idx}].innerText || els[{idx}].tagName).substring(0, 50);
            }})()
            "#,
            idx = idx
        );

        let result = page
            .evaluate(click_js)
            .await
            .map(|v| v.into_value::<String>().unwrap_or_default())
            .unwrap_or_else(|e| format!("Click failed: {e}"));

        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        Ok(result)
    } else {
        // Highlight + click by CSS selector
        let highlight_js = format!(
            r#"
            (() => {{
                const el = document.querySelector('{}');
                if (!el) return 'not_found';
                el.style.outline = '3px solid #ff0000';
                el.style.outlineOffset = '2px';
                el.style.boxShadow = '0 0 12px rgba(255,0,0,0.5)';
                const label = document.createElement('div');
                label.textContent = '🖱 CLICK';
                label.style.cssText = 'position:fixed;top:8px;right:8px;background:#ff0000;color:#fff;padding:6px 14px;border-radius:6px;font:bold 14px sans-serif;z-index:999999;pointer-events:none;';
                document.body.appendChild(label);
                el.scrollIntoView({{block:'center'}});
                return 'ok';
            }})()
            "#,
            selector.replace('\'', "\\'")
        );

        let hl = page.evaluate(highlight_js).await
            .map(|v| v.into_value::<String>().unwrap_or_default())
            .unwrap_or_default();

        if hl == "not_found" {
            return Ok(format!("Element not found '{}'", selector));
        }

        take_screenshot(page, &format!("click_{}_before", selector)).await;

        // Clean highlight and click
        match page.find_element(selector).await {
            Ok(element) => {
                remove_highlights(page).await;
                element.click().await.map_err(|e| AgentError::Tool {
                    tool: "browser_action".into(),
                    message: format!("Click failed: {e}"),
                })?;
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                Ok(format!("Clicked element matching '{}'", selector))
            }
            Err(e) => Ok(format!("Element not found '{}': {}", selector, e)),
        }
    }
}

async fn action_type(page: &Page, args: &serde_json::Value) -> Result<String> {
    let selector = args["selector"].as_str().unwrap_or("");
    let text = args["text"].as_str().unwrap_or_default();

    if selector.is_empty() || text.is_empty() {
        return Ok("Error: 'selector' and 'text' are required for type action".into());
    }

    // Highlight the input field before typing
    let highlight_js = format!(
        r#"
        (() => {{
            const el = document.querySelector('{}');
            if (!el) return 'not_found';
            el.style.outline = '3px solid #0066ff';
            el.style.outlineOffset = '2px';
            el.style.boxShadow = '0 0 12px rgba(0,102,255,0.5)';
            const label = document.createElement('div');
            label.textContent = '⌨ TYPE: {}';
            label.style.cssText = 'position:fixed;top:8px;right:8px;background:#0066ff;color:#fff;padding:6px 14px;border-radius:6px;font:bold 14px sans-serif;z-index:999999;pointer-events:none;max-width:400px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;';
            document.body.appendChild(label);
            el.scrollIntoView({{block:'center'}});
            return 'ok';
        }})()
        "#,
        selector.replace('\'', "\\'"),
        truncate(text, 30).replace('\'', "\\'"),
    );

    let hl = page.evaluate(highlight_js).await
        .map(|v| v.into_value::<String>().unwrap_or_default())
        .unwrap_or_default();

    if hl == "not_found" {
        return Ok(format!("Element not found '{}'", selector));
    }

    // Screenshot showing what we're about to type into
    take_screenshot(page, &format!("type_{}_before", selector)).await;

    match page.find_element(selector).await {
        Ok(element) => {
            remove_highlights(page).await;
            // Clear existing content first
            element.click().await.ok();
            page.evaluate(format!(
                "document.querySelector('{}').value = ''",
                selector.replace('\'', "\\'")
            ))
            .await
            .ok();

            element.type_str(text).await.map_err(|e| AgentError::Tool {
                tool: "browser_action".into(),
                message: format!("Type failed: {e}"),
            })?;
            Ok(format!("Typed '{}' into '{}'", truncate(text, 50), selector))
        }
        Err(e) => Ok(format!("Element not found '{}': {}", selector, e)),
    }
}

async fn action_scroll(page: &Page, args: &serde_json::Value) -> Result<String> {
    let direction = args["direction"].as_str().unwrap_or("down");
    let amount = args["amount"].as_u64().unwrap_or(500);

    let scroll_y = match direction {
        "up" => -(amount as i64),
        "down" => amount as i64,
        _ => amount as i64,
    };

    // Visual scroll indicator
    let arrow = if scroll_y < 0 { "↑" } else { "↓" };
    let indicator_js = format!(
        r#"
        (() => {{
            const label = document.createElement('div');
            label.textContent = '{arrow} SCROLL {direction} {amount}px';
            label.style.cssText = 'position:fixed;top:50%;left:50%;transform:translate(-50%,-50%);background:rgba(0,0,0,0.7);color:#fff;padding:12px 24px;border-radius:8px;font:bold 18px sans-serif;z-index:999999;pointer-events:none;';
            document.body.appendChild(label);
        }})()
        "#,
        arrow = arrow,
        direction = direction,
        amount = amount,
    );
    page.evaluate(indicator_js).await.ok();

    page.evaluate(format!("window.scrollBy(0, {})", scroll_y))
        .await
        .ok();

    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    // Remove indicator after scroll completes (screenshot is taken by the caller)
    remove_highlights(page).await;
    Ok(format!("Scrolled {} by {}px", direction, amount))
}

async fn action_extract(page: &Page, args: &serde_json::Value) -> Result<String> {
    let selector = args["selector"].as_str().unwrap_or("body");

    let js = format!(
        r#"
        (() => {{
            const el = document.querySelector('{}');
            if (!el) return 'Element not found';
            return el.innerText.substring(0, 10000);
        }})()
        "#,
        selector.replace('\'', "\\'")
    );

    let text = page
        .evaluate(js)
        .await
        .map(|v| v.into_value::<String>().unwrap_or_default())
        .unwrap_or_else(|e| format!("Extract failed: {e}"));

    Ok(text)
}

async fn action_screenshot(page: &Page, args: &serde_json::Value) -> Result<String> {
    let label = args["label"].as_str().unwrap_or("manual");
    match take_screenshot(page, label).await {
        Some(path) => Ok(format!("Screenshot saved: {}", path)),
        None => Ok("Failed to capture screenshot.".into()),
    }
}

async fn action_wait(args: &serde_json::Value) -> Result<String> {
    let seconds = args["seconds"].as_u64().unwrap_or(2).min(10);
    tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    Ok(format!("Waited {} seconds.", seconds))
}

/// Remove all visual highlight overlays injected by action indicators.
async fn remove_highlights(page: &Page) {
    let js = r#"
        document.querySelectorAll('*').forEach(el => {
            if (el.style.outline && el.style.outline.includes('solid')) {
                el.style.outline = '';
                el.style.outlineOffset = '';
                el.style.boxShadow = '';
            }
        });
        document.querySelectorAll('div').forEach(l => {
            const t = l.textContent || '';
            if (t.includes('CLICK') || t.includes('TYPE') || t.includes('SCROLL')) l.remove();
        });
    "#;
    page.evaluate(js).await.ok();
}

/// Capture a screenshot and save it to `<runtime_dir>/output/screenshots/`.
/// Returns the relative path (`output/screenshots/...`) on success for use with `/files/` endpoint.
async fn take_screenshot(page: &Page, label: &str) -> Option<String> {
    let runtime_dir = crate::config::runtime_dir();
    let dir = runtime_dir.join("output/screenshots");
    let _ = std::fs::create_dir_all(&dir);

    let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
    let safe_label: String = label
        .chars()
        .take(30)
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let filename = format!("{}_{}.png", timestamp, safe_label);
    let path = dir.join(&filename);

    match page.save_screenshot(
        chromiumoxide::page::ScreenshotParams::builder()
            .format(chromiumoxide::cdp::browser_protocol::page::CaptureScreenshotFormat::Png)
            .full_page(true)
            .capture_beyond_viewport(true)
            .build(),
        &path,
    ).await {
        Ok(_) => {
            tracing::info!(path = %path.display(), "Screenshot captured");
            // Return relative path for use with /files/ endpoint
            Some(format!("output/screenshots/{}", filename))
        }
        Err(e) => {
            tracing::debug!(error = %e, "Screenshot capture failed");
            None
        }
    }
}

/// Clean up old maven-chrome-* temp directories from previous sessions.
fn clean_old_chrome_dirs() -> std::io::Result<()> {
    let tmp = std::env::temp_dir();
    for entry in std::fs::read_dir(&tmp)?.flatten() {
        let name = entry.file_name();
        if let Some(name_str) = name.to_str() {
            if name_str.starts_with("maven-chrome-") {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(())
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }
}
