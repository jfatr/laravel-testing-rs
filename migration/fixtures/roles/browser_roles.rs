// A role adapter as a project writes it, for Playwright. Each role signs in its own way: by the form, by a
// request that shares the cookies of the page, and by a request of the application. The session of a role is
// kept, and used again while it lasts.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use laravel_browser::playwright_rs::protocol::{self as pw, Cookie, FetchOptions, StorageState};

include!("panel.rs");

static SESSIONS: LazyLock<Mutex<HashMap<String, StorageState>>> = LazyLock::new(Mutex::default);

pub async fn sign_in(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    helper: &str,
    email: Option<&str>,
    modules: &[&str],
) -> Result<(), String> {
    let (role, default) = match helper {
        "browsingAsMember" => ("member", "ada@example.test"),
        "browsingAsEditor" => ("editor", "ivo@example.test"),
        "browsingAsAdmin" => ("admin", "root@example.test"),
        "browsingAsStranger" => return stranger(app, page).await,
        other => return Err(format!("no role for {other}")),
    };
    let email = email.unwrap_or(default);
    let key = format!("{email} {modules:?}");
    let kept = SESSIONS.lock().unwrap().get(&key).cloned();
    if let Some(state) = kept {
        restore(page, state).await?;
        if open_panel(app, page).await? {
            return check_role(page, email, role).await;
        }
    }
    // Nothing of the role before stays.
    restore(page, StorageState::default()).await?;
    match role {
        "member" => by_form(app, page, email, modules).await?,
        "editor" => by_request(app, page, email).await?,
        _ => by_application(app, page, email).await?,
    }
    if !open_panel(app, page).await? {
        return Err(format!("{email} did not get a session"));
    }
    check_role(page, email, role).await?;
    let context = page.playwright().context().map_err(text)?;
    let state = laravel_browser::run(async move { context.storage_state(None).await })
        .await
        .map_err(text)?;
    SESSIONS.lock().unwrap().insert(key, state);
    Ok(())
}

pub async fn observe_entity(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    observation: &str,
) -> Result<serde_json::Value, String> {
    let tab = page.playwright().clone();
    let url = format!("{}/session", app.url());
    let session: serde_json::Value = laravel_browser::run(async move {
        tab.evaluate("async url => (await fetch(url)).json()", Some(&url))
            .await
    })
    .await
    .map_err(text)?;
    match observation {
        "account" => Ok(session),
        "kind" => Ok(session["kind"].clone()),
        other => Err(format!("nothing to observe for {other}")),
    }
}

pub async fn prepare_panel_admin(_app: &crate::TestApp, _email: &str) -> Result<(), String> {
    Err("no panel here".into())
}

async fn restore(page: &laravel_browser::Page, state: StorageState) -> Result<(), String> {
    let tab = page.playwright().clone();
    laravel_browser::run(async move { tab.context()?.set_storage_state(state).await })
        .await
        .map_err(text)
}

async fn by_form(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: &str,
    modules: &[&str],
) -> Result<(), String> {
    let tab = page.playwright().clone();
    let url = format!("{}/login", app.url());
    let (email, modules) = (email.to_owned(), modules.join(","));
    laravel_browser::run(async move {
        let options = pw::GotoOptions::new()
            .timeout(Duration::from_secs(10))
            .wait_until(pw::WaitUntil::DomContentLoaded);
        tab.goto(&url, Some(options)).await?;
        tab.get_by_label("Email", false).fill(&email, None).await?;
        tab.locator("#password").fill("secret", None).await?;
        tab.get_by_test_id("modules").fill(&modules, None).await?;
        let mut button = pw::GetByRoleOptions::default();
        button.name = Some("Sign in".into());
        tab.get_by_role(pw::AriaRole::Button, Some(button))
            .click(None)
            .await?;
        // The form comes back when it refuses the user.
        tab.wait_for_url(
            "**/{panel,login?failed=1}",
            pw::GotoOptions::new().timeout(Duration::from_secs(5)),
        )
        .await?;
        tab.wait_for_load_state(None).await
    })
    .await
    .map_err(text)?;
    if page.url().ends_with("failed=1") {
        return Err(page.text("[role=alert]").await);
    }
    Ok(())
}

async fn by_request(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: &str,
) -> Result<(), String> {
    let context = page.playwright().context().map_err(text)?;
    let (base, email) = (app.url().to_owned(), email.to_owned());
    let (status, at) = laravel_browser::run(async move {
        let request = context.request().await?;
        let answer = request.get(&format!("{base}/token"), None).await?;
        let token: serde_json::Value = answer.json().await?;
        let body =
            serde_json::json!({"email": email, "password": "secret", "token": token["token"]});
        let options = FetchOptions::builder()
            .headers(HashMap::from([(
                "Content-Type".to_owned(),
                "application/json".to_owned(),
            )]))
            .post_data(body.to_string())
            .build();
        let answer = request
            .post(&format!("{base}/login"), Some(options))
            .await?;
        Ok::<_, laravel_browser::playwright_rs::Error>((answer.status(), answer.url().to_owned()))
    })
    .await
    .map_err(text)?;
    if status != 200 || !at.ends_with("/panel") {
        return Err(format!("the request ended at {at} with {status}"));
    }
    Ok(())
}

async fn by_application(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: &str,
) -> Result<(), String> {
    let token = "0123456789abcdef";
    let answer = app
        .request(reqwest::Method::POST, "/login")
        .header("cookie", format!("token={token}"))
        .header("content-type", "application/json")
        .body(serde_json::json!({"email": email, "password": "secret", "token": token}).to_string())
        .send()
        .await
        .map_err(text)?;
    let given = answer.headers().get_all("set-cookie").iter();
    let session = given
        .filter_map(|header| header.to_str().ok()?.strip_prefix("session="))
        .find_map(|rest| rest.split(';').next())
        .ok_or("the application gave no session")?;
    let cookies = [Cookie::new("session", session)
        .url(app.url())
        .http_only(true)
        .same_site("Lax")];
    let context = page.playwright().context().map_err(text)?;
    laravel_browser::run(async move { context.add_cookies(&cookies).await })
        .await
        .map_err(text)
}

/// A session that another server gave, or one of a case that ended.
async fn stranger(app: &crate::TestApp, page: &laravel_browser::Page) -> Result<(), String> {
    let mut state = StorageState::default();
    state.cookies = vec![Cookie::new("session", "0123456789").url(app.url())];
    let context = page.playwright().context().map_err(text)?;
    let cookies = state.cookies.clone();
    laravel_browser::run(async move {
        context.clear_cookies(None).await?;
        context.add_cookies(&cookies).await
    })
    .await
    .map_err(text)?;
    if open_panel(app, page).await? {
        return Ok(());
    }
    Err("the session is of another case".into())
}
