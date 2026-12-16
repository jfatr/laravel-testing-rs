// Run on the existing Playwright driver's executor. Keep PHP transport values
// local to the generated case, including the distinction between null and "".
use laravel_browser::playwright_rs::protocol as pw;

fn browser_value(value: serde_json::Value) -> Result<Value> {
    use serde_json::Value as Json;
    Ok(match value {
        Json::Null => Null,
        Json::Bool(b) => Bool(b),
        Json::String(s) => text(&s),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Int(i),
            None => Float(n.as_f64().ok_or("invalid browser number")?),
        },
        Json::Array(items) => Array(
            items
                .into_iter()
                .enumerate()
                .map(|(i, v)| Ok((Int(i as i64), browser_value(v)?)))
                .collect::<Result<_>>()?,
        ),
        Json::Object(items) => Array(
            items
                .into_iter()
                .map(|(k, v)| Ok((text(&k), browser_value(v)?)))
                .collect::<Result<_>>()?,
        ),
    })
}

fn browser_string(value: Value) -> Result<String> {
    let Text(bytes) = value else {
        return Err("expected browser string".into());
    };
    Ok(String::from_utf8(bytes)?)
}

// Match the first closing quote and parenthesis following a nonempty
// UTF-8 capture, as in the Page Object's lazy (.+?) group.
fn browser_option_label(selector: Value, offset: usize) -> Result<Value> {
    let source = browser_string(selector)?;
    let suffix = source.get(offset..).ok_or("invalid option prefix")?;
    for (index, ch) in suffix.char_indices() {
        if ch == '\n' {
            break;
        }
        if index > 0 && matches!(ch, '"' | '\'') && suffix[index + 1..].starts_with(')') {
            return Ok(text(&suffix[..index]));
        }
    }
    Err("expected text option selector".into())
}

async fn browser_script(page: &laravel_browser::Page, source: String) -> Result<Value> {
    let tab = page.playwright().clone();
    let result =
        laravel_browser::run(
            async move { tab.evaluate::<(), serde_json::Value>(&source, None).await },
        )
        .await?;
    browser_value(result)
}

async fn browser_capture(
    page: &laravel_browser::Page,
    selector: Option<&'static str>,
    full: bool,
    name: &str,
) -> Result<()> {
    let tab = page.playwright().clone();
    let bytes = laravel_browser::run(async move {
        if let Some(target) = selector {
            return tab.locator(target).screenshot(None).await;
        }
        tab.screenshot(pw::ScreenshotOptions::builder().full_page(full).build())
            .await
    })
    .await?;
    let dir = std::env::var_os("PEST_SCREENSHOTS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "tests/Browser/Screenshots".into());
    std::fs::create_dir_all(&dir)?;
    for index in 0..10000 {
        let path = dir.join(if index == 0 {
            format!("{name}.png")
        } else {
            format!("{name}-{index}.png")
        });
        match std::fs::File::create_new(path) {
            Ok(mut file) => return Ok(file.write_all(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err("too many captures with this name".into())
}

async fn browser_timezone(
    page: &laravel_browser::Page,
    timezone: String,
) -> Result<pw::CDPSession> {
    let tab = page.playwright().clone();
    Ok(laravel_browser::run(async move {
        let session = tab.context()?.new_cdp_session(&tab).await?;
        session
            .send(
                "Emulation.setTimezoneOverride",
                Some(serde_json::json!({"timezoneId": timezone})),
            )
            .await?;
        Ok::<_, laravel_browser::playwright_rs::Error>(session)
    })
    .await?)
}

// Pest resolves an unqualified field by id, then name, then exact text.
async fn browser_field(
    tab: &pw::Page,
    name: &str,
) -> laravel_browser::playwright_rs::Result<pw::Locator> {
    let literal = serde_json::Value::String(name.into());
    for attr in ["id", "name"] {
        let field = tab.locator(format!("[{attr}={literal}]"));
        if field.count().await? > 0 {
            return Ok(field.first());
        }
    }
    Ok(tab.get_by_text(name, true).first())
}

// Mirror explicitBrowserSelector() for arguments resolved at test time.
fn browser_explicit(selector: &str) -> bool {
    selector.starts_with('[')
        || (!selector.ends_with("[]")
            && (selector.contains(|c: char| "[#]>+~:*|^,=()".contains(c))
                || selector.starts_with('.')
                || selector.as_bytes().windows(2).any(|s| {
                    s[0] == b'.' && (s[1].is_ascii_alphabetic() || matches!(s[1], b'_' | b'-'))
                })))
}

fn browser_click_selector(selector: String) -> Result<String> {
    if browser_explicit(&selector) {
        Ok(selector)
    } else if !selector.is_empty()
        && selector
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b' ')
    {
        Ok(format!("text={selector}"))
    } else {
        Err("ambiguous click selector".into())
    }
}

// Only repeat this read-only probe when a navigation replaces its document.
fn browser_text_probe<E: std::fmt::Display>(
    result: std::result::Result<bool, E>,
) -> std::result::Result<bool, E> {
    match result {
        Err(error) if error.to_string().contains("Execution context was destroyed") => Ok(false),
        other => other,
    }
}

async fn browser_wait_text(
    page: &laravel_browser::Page,
    needle: String,
    timeout_ms: u64,
) -> Result<()> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let tab = page.playwright().clone();
        let text = needle.clone();
        let found = laravel_browser::run(async move {
            tab.evaluate::<String, bool>(
                "text => !!document.body && document.body.innerText.includes(text)",
                Some(&text),
            )
            .await
        })
        .await;
        if browser_text_probe(found)? {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
        if Instant::now() >= deadline {
            return Err(
                format!("missing {needle:?} after {timeout_ms} ms at {}", page.url()).into(),
            );
        }
    }
}

fn browser_trim(value: Value) -> Result<Value> {
    let source = browser_string(value)?;
    Ok(text(
        source.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0b']),
    ))
}

fn browser_trim_cells(value: Value, nonempty: bool) -> Result<Value> {
    let Array(cells) = value else {
        return Err("expected cell list".into());
    };
    let mut result = Vec::with_capacity(cells.len());
    for (key, value) in cells {
        let trimmed = browser_trim(value)?;
        if nonempty && trimmed == text("") {
            continue;
        }
        let index = if nonempty {
            Int(result.len() as i64)
        } else {
            key
        };
        result.push((index, trimmed));
    }
    Ok(Array(result))
}

fn browser_split_list(value: Value, separator: &str) -> Result<Value> {
    let source = browser_string(value)?;
    if source.is_empty() {
        return Ok(Array(Vec::new()));
    }
    Ok(Array(
        source
            .split(separator)
            .enumerate()
            .map(|(index, item)| (Int(index as i64), text(item)))
            .collect(),
    ))
}

enum ScriptCondition {
    Zero,
    Truthy,
    Falsy,
}

async fn browser_poll_script(
    page: &laravel_browser::Page,
    source: String,
    timeout_ms: u64,
    delay_ms: u64,
    immediate: bool,
    condition: ScriptCondition,
) -> Result<bool> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut first = immediate;
    while first || Instant::now() < deadline {
        let result = browser_script(page, source.clone()).await?;
        let done = match condition {
            ScriptCondition::Zero => result.number()? as i64 == 0,
            ScriptCondition::Truthy => result.truthy(),
            ScriptCondition::Falsy => !result.truthy(),
        };
        if done {
            return Ok(true);
        }
        first = false;
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    }
    Ok(false)
}
