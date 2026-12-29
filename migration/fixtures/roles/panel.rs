// The page that every role lands on, in a file of its own.
fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// False when the application asks for a new session.
async fn open_panel(app: &crate::TestApp, page: &laravel_browser::Page) -> Result<bool, String> {
    let tab = page.playwright().clone();
    let url = format!("{}/panel", app.url());
    laravel_browser::run(async move { tab.goto(&url, None).await.map(drop) })
        .await
        .map_err(text)?;
    Ok(page.url().ends_with("/panel"))
}

async fn check_role(page: &laravel_browser::Page, email: &str, role: &str) -> Result<(), String> {
    use laravel_browser::playwright_rs::expect;

    let heading = page.playwright().locator("h1").first();
    let wanted = format!("Hello {email}");
    laravel_browser::run(async move { expect(heading).to_contain_text(&wanted).await })
        .await
        .map_err(text)?;
    let shown = page.text("#role").await;
    if shown == role {
        Ok(())
    } else {
        Err(format!("expected the role {role}, and the panel says {shown}"))
    }
}
