// The role adapter of the invented shop: it signs in through the form, at the server of the case.
fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub async fn sign_in(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    helper: &str,
    email: Option<&str>,
    _modules: &[&str],
) -> Result<(), String> {
    let email = email
        .ok_or_else(|| format!("{helper} has no user"))?
        .to_owned();
    let tab = page.playwright().clone();
    let url = format!("{}/login", app.url());
    let given = email.clone();
    laravel_browser::run(async move {
        tab.goto(&url, None).await?;
        tab.locator("[name=email]").fill(&given, None).await?;
        tab.locator("button").click(None).await
    })
    .await
    .map_err(text)?;
    let shown = page.text("h1").await;
    if shown == format!("Hello {email}") {
        Ok(())
    } else {
        Err(format!("expected {email}, and the page says {shown}"))
    }
}

pub async fn prepare_panel_admin(_app: &crate::TestApp, _email: &str) -> Result<(), String> {
    Err("no panel here".into())
}
