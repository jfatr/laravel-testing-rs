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

// PHP casts null to an empty array, wraps scalars and compares array_diff
// elements by their string representations, ignoring keys.
fn browser_script_subset(value: Value, allowed: &[i64]) -> Result<bool> {
    let matches = |item: Value| -> Result<bool> {
        let bytes = item.concat_bytes()?;
        Ok(allowed.iter().any(|n| n.to_string().as_bytes() == bytes))
    };
    match value {
        Null => Ok(false),
        Array(items) => {
            if items.is_empty() {
                return Ok(false);
            }
            for (_, item) in items {
                if !matches(item)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        item => matches(item),
    }
}

fn browser_string(value: Value) -> Result<String> {
    let Text(bytes) = value else {
        return Err("expected browser string".into());
    };
    Ok(String::from_utf8(bytes)?)
}

// PHP's /\D+/ without Unicode mode keeps ASCII digits only. Empty labels
// cast to zero, and positive integer casts saturate at PHP_INT_MAX.
fn browser_digit_count(value: Value) -> Result<i64> {
    Ok(value
        .concat_bytes()?
        .into_iter()
        .filter(u8::is_ascii_digit)
        .fold(0_i64, |n, digit| {
            n.saturating_mul(10).saturating_add(i64::from(digit - b'0'))
        }))
}

fn browser_invalid_frontend_path(path: &str) -> bool {
    path.starts_with("//")
        || path.contains('\\')
        || path.contains("://")
        || path.chars().any(char::is_control)
        || path
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|first| first.contains(':'))
}

fn browser_frontend_path(value: Value) -> Result<String> {
    let path = browser_string(value)?;
    if browser_invalid_frontend_path(&path) {
        return Err("invalid relative frontend path".into());
    }
    Ok(if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    })
}

fn browser_route_segment(value: Value) -> Result<String> {
    let segment = match value {
        Int(number) => number.to_string(),
        Text(bytes) => String::from_utf8(bytes)?,
        _ => return Err("expected a text or integer route segment".into()),
    };
    if segment.is_empty()
        || !segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("invalid browser route segment".into());
    }
    Ok(segment)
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

// A script of the test itself. Pest runs it again while it throws, for as long as it repeats a check.
async fn browser_script_until(page: &laravel_browser::Page, source: String) -> Result<Value> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let result = browser_script(page, source.clone()).await;
        if result.is_ok() || std::time::Instant::now() >= deadline {
            return result;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

// Pest's waitForExpectation uses the remaining budget for the retry loop,
// then calls the assertion once more with the original timeout.
#[allow(unused_macros)]
macro_rules! until_held {
    ($check:block) => {{
        use tokio::time::{Duration, Instant, sleep_until, timeout_at};
        use laravel_browser::playwright_rs::Error as BrowserError;
        let limit = Duration::from_secs(5);
        let deadline = Instant::now() + limit;
        let mut last = None;
        loop {
            let now = Instant::now();
            let final_attempt = now >= deadline;
            let end = if final_attempt { now + limit } else { deadline };
            let attempt = timeout_at(end, async {
                $check
                Result::<()>::Ok(())
            }).await;
            match attempt {
                Ok(Ok(())) => break,
                Ok(Err(error)) => {
                    let timed_out = matches!(error.downcast_ref::<BrowserError>(),
                        Some(BrowserError::Timeout(_) | BrowserError::AssertionTimeout(_)));
                    if !timed_out || last.is_none() {
                        last = Some(error);
                    }
                }
                Err(_) => {}
            }
            if final_attempt {
                return Err(last.unwrap_or_else(|| "browser assertion timed out after 5000 ms".into()));
            }
            sleep_until(deadline.min(Instant::now() + Duration::from_millis(10))).await;
        }
    }};
}

// The checks that a page repeats: an error, and not a panic, for each look that does not hold.
#[allow(unused_macros)]
macro_rules! hold {
    ($held:expr $(,)?) => {
        hold!($held, stringify!($held))
    };
    ($held:expr, $message:expr) => {
        if !$held {
            return Err($message.into());
        }
    };
}
#[allow(unused_macros)]
macro_rules! hold_eq {
    ($actual:expr, $expected:expr) => {{
        match (&$actual, &$expected) {
            (actual, expected) if actual == expected => {}
            (actual, expected) => {
                return Err(format!("expected {expected:?}, found {actual:?}").into());
            }
        }
    }};
}
#[allow(unused_macros)]
macro_rules! hold_ne {
    ($actual:expr, $other:expr) => {{
        match (&$actual, &$other) {
            (actual, other) if actual != other => {}
            (_, other) => {
                return Err(format!("expected another value than {other:?}").into());
            }
        }
    }};
}

async fn browser_check_document(
    page: &laravel_browser::Page,
    logs: bool,
    errors: bool,
) -> Result<()> {
    let tab = page.playwright().clone();
    let observed = laravel_browser::run(async move {
        tab.evaluate::<(), Option<(bool, bool)>>(
            "(() => { const flags = window.__laravelTestingSignals; return flags ? [flags.log, flags.error] : null; })()",
            None,
        ).await
    }).await?;
    let (logged, failed) = observed.unwrap_or_else(|| {
        (
            page.playwright()
                .console_messages()
                .iter()
                .any(|entry| entry.type_() == "log"),
            !page.playwright().page_errors().is_empty(),
        )
    });
    if logs && logged {
        return Err("unexpected console.log in current document".into());
    }
    if errors && failed {
        return Err("unexpected JavaScript error in current document".into());
    }
    Ok(())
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
        // Pest sets these options on page captures only. Element captures
        // above retain the locator defaults, including the device scale.
        tab.screenshot(
            pw::ScreenshotOptions::builder()
                .full_page(full)
                .scale(pw::Scale::Css)
                .caret(pw::Caret::Hide)
                .animations(pw::Animations::Disabled)
                .build(),
        )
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

async fn browser_timezone(desktop: &pw::CDPSession, timezone: String) -> Result<()> {
    let session = desktop.clone();
    laravel_browser::run(async move {
        session
            .send(
                "Emulation.setTimezoneOverride",
                Some(serde_json::json!({"timezoneId": timezone})),
            )
            .await
    })
    .await?;
    Ok(())
}

// Pest passes valueOrLabel for each choice. The Rust client treats plain
// strings as values only. Resolve the first DOM match for each choice and
// let Playwright perform the selection, including its actionability checks.
async fn browser_select(
    field: pw::Locator,
    choices: &[&str],
) -> laravel_browser::playwright_rs::Result<Vec<String>> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let matched: Option<Vec<(bool, String)>> = field
            .evaluate(
                r#"(el, choices) => {
                    const select = el.control || el;
                    const normalize = s => s.replace(/[\u200b\u00ad]/g, '').trim().replace(/\s+/g, ' ');
                    const matches = [];
                    for (const option of select.options) {
                        const label = normalize(option.label);
                        const previous = choices.length;
                        const byValue = choices.includes(option.value);
                        choices = choices.filter(c => c !== option.value && normalize(c) !== label);
                        if (choices.length === previous) continue;
                        matches.push([byValue, byValue ? option.value : option.label]);
                        if (!select.multiple) return matches;
                    }
                    return choices.length ? null : matches;
                }"#,
                Some(choices),
            )
            .await?;
        if let Some(matches) = matched {
            let selected: Vec<_> = matches
                .into_iter()
                .map(|(by_value, choice)| {
                    if by_value {
                        pw::SelectOption::Value(choice)
                    } else {
                        pw::SelectOption::Label(choice)
                    }
                })
                .collect();
            return field.select_option_multiple(&selected, None).await;
        }
        if std::time::Instant::now() >= deadline {
            return Err(laravel_browser::playwright_rs::Error::Timeout(
                "Missing select option by value or label".into(),
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

// Pest resolves an unqualified field by id, then name, then exact text.
async fn browser_fields(
    tab: &pw::Page,
    name: &str,
) -> laravel_browser::playwright_rs::Result<pw::Locator> {
    if browser_explicit(name) {
        return Ok(tab.locator(name));
    }
    if let Some(id) = name.strip_prefix('@') {
        let id = serde_json::Value::String(id.into());
        return Ok(tab.locator(format!("[data-testid={id}], [data-test={id}]")));
    }
    TestApp::field_locator(tab, name).await
}

async fn browser_field(
    tab: &pw::Page,
    name: &str,
) -> laravel_browser::playwright_rs::Result<pw::Locator> {
    let fields = browser_fields(tab, name).await?;
    Ok(if browser_explicit(name) {
        fields
    } else {
        fields.first()
    })
}

// Click the element of this id, name, test id or text.
async fn browser_click(page: &laravel_browser::Page, name: &str) -> Result<()> {
    let tab = page.playwright().clone();
    let name = name.to_owned();
    laravel_browser::run(
        async move { browser_field(&tab, &name).await?.click(None).await },
    )
    .await?;
    Ok(())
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

// Only repeat this read-only probe when a navigation replaces its document.
fn browser_text_probe<E: std::fmt::Display>(
    result: std::result::Result<bool, E>,
) -> std::result::Result<bool, E> {
    match result {
        Err(error)
            if error
                .to_string()
                .contains("Execution context was destroyed") =>
        {
            Ok(false)
        }
        other => other,
    }
}

async fn browser_first_number(
    page: &laravel_browser::Page,
    selector: &str,
    timeout_ms: u64,
    delay_ms: u64,
) -> Result<i64> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline {
        let tab = page.playwright().clone();
        let query = selector.to_owned();
        let label =
            laravel_browser::run(async move { tab.locator(&query).first().inner_text().await })
                .await?;
        if let Some(digits) = label
            .split(|c: char| !c.is_ascii_digit())
            .find(|s| !s.is_empty())
        {
            return browser_digit_count(text(digits));
        }
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    }
    Err(format!("No numeric summary for {selector} after {timeout_ms} ms").into())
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

fn browser_trim_cells(value: Value, nonempty: bool, last_line: bool) -> Result<Value> {
    let Array(cells) = value else {
        return Err("expected cell list".into());
    };
    let mut result = Vec::with_capacity(cells.len());
    for (key, value) in cells {
        let trimmed = if last_line {
            // PHP trim removes newlines, so the final segment is already nonempty
            // unless every line is blank.
            let cell = browser_string(browser_trim(value)?)?;
            browser_trim(text(cell.rsplit('\n').next().unwrap_or_default()))?
        } else {
            browser_trim(value)?
        };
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
