// The role adapter of a project whose cases serve their own application, at the address of `app`. The page
// begins on a frontend, which is another server of the same host.
use std::time::{Duration, Instant};

use laravel_browser::playwright_rs::protocol::{Cookie, StorageState};

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn kept() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("ROLES_DATA").unwrap()).join("session of a case")
}

pub async fn sign_in(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    helper: &str,
    email: Option<&str>,
    _modules: &[&str],
) -> Result<(), String> {
    let role = helper.trim_start_matches("browsingAs").to_lowercase();
    let email = email.map_or_else(|| format!("{role}@example.test"), str::to_owned);
    let context = page.playwright().context().map_err(text)?;
    if role == "stranger" {
        let state = another().await?;
        let context = context.clone();
        laravel_browser::run(async move { context.set_storage_state(state).await })
            .await
            .map_err(text)?;
    } else {
        let tab = page.playwright().clone();
        let url = format!("{}/login", app.url());
        let given = email.clone();
        laravel_browser::run(async move {
            tab.context()?.clear_cookies(None).await?;
            tab.goto(&url, None).await?;
            tab.locator("#email").fill(&given, None).await?;
            tab.locator("button").click(None).await
        })
        .await
        .map_err(text)?;
    }
    let tab = page.playwright().clone();
    let url = format!("{}/panel", app.url());
    laravel_browser::run(async move { tab.goto(&url, None).await })
        .await
        .map_err(text)?;
    if !page.url().ends_with("/panel") {
        return Err(format!("{email} has no session here"));
    }
    let shown = page.text("#role").await;
    if shown != role {
        return Err(format!("expected {role}, not {shown}"));
    }
    // For another case, which must not get in with it. The file appears whole.
    let state = laravel_browser::run(async move { context.storage_state(None).await })
        .await
        .map_err(text)?;
    // Cases of one process write at once.
    let own = (std::process::id(), std::thread::current().id());
    let part = kept().with_extension(format!("{own:?}"));
    std::fs::write(&part, serde_json::to_string(&state).map_err(text)?).map_err(text)?;
    std::fs::rename(&part, kept()).map_err(text)
}

/// The session that the last case left.
async fn another() -> Result<StorageState, String> {
    let begun = Instant::now();
    loop {
        if let Ok(state) = std::fs::read_to_string(kept()) {
            let state: StorageState = serde_json::from_str(&state).map_err(text)?;
            let is_session = |cookie: &Cookie| cookie.name.ends_with("session");
            if !state.cookies.iter().any(is_session) {
                return Err("the other case left no session".into());
            }
            return Ok(state);
        }
        if begun.elapsed() > Duration::from_secs(20) {
            return Err("no other case signed in".into());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub async fn prepare_panel_admin(_app: &crate::TestApp, _email: &str) -> Result<(), String> {
    Err("no panel here".into())
}
