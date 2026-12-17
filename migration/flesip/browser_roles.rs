// This adapter is for disposable loopback fixtures, paired with bootstrap.php.
pub async fn sign_in(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    helper: &str,
    email: Option<&str>,
    _modules: &[&str],
) -> Result<(), String> {
    let origin = std::env::var("PEST_FRONTEND_URL").map_err(|e| e.to_string())?;
    let workspace = match helper {
        "signInThroughFrontend" | "signInThroughFrontendUi" | "browsingAsCompanyEmployee" => {
            "/dashboard"
        }
        "browsingAsAdmin" | "browsingAsPlatformStaff" => "/desk",
        "browsingAsAdvisor" | "browsingAsAdvisorExport" => "/dashboard",
        "browsingAsCompanyUser"
        | "browsingAsLawFirmUser"
        | "browsingAsTaxi"
        | "browsingAsAdvisoryFirmExport" => "/customers",
        "browsingAsReadOnlyVisitor"
        | "browsingAsSingleBranchEmployee"
        | "browsingAsOwnerWithoutPlanModules" => "/dashboard",
        _ => return Err("unsupported Flesip role fixture".into()),
    };
    check_lab(app, &origin)?;
    // Allow for navigation on a busy local test host.
    // Keep the original assertion deadlines.
    page.playwright()
        .set_default_navigation_timeout(90_000.0)
        .await;
    if helper != "signInThroughFrontendUi" {
        app.goto_frontend(page, "/auth/login").await;
    }
    if !page.url().starts_with(&format!("{origin}/auth/login")) {
        return Err("unexpected fixture login origin".into());
    }
    let address = match email {
        Some(value) => value.to_owned(),
        None => std::fs::read_to_string(
            app.fixture_directory()
                .map_err(|e| e.to_string())?
                .join("fixture-email"),
        )
        .map_err(|e| e.to_string())?,
    };
    let password = std::env::var("FLESIP_FIXTURE_PASSWORD").map_err(|e| e.to_string())?;
    page.fill("input[type=email]", &address).await;
    page.fill("input[type=password]", &password).await;
    page.click("internal:role=button[name=\"Iniciar sesión\"i]")
        .await;
    if helper == "signInThroughFrontendUi" {
        // The case owns any checks on the redirect after form submission.
        return Ok(());
    }
    // NextAuth resolves its POST before the optional client-side welcome
    // animation. Wait for the response, then verify the signed-in workspace.
    let tab = page.playwright().clone();
    laravel_browser::run(async move {
        tab.wait_for_function(
            r#"() => !location.pathname.startsWith('/auth/') || performance.getEntriesByType('resource').some(r => new URL(r.name).pathname === '/api/auth/callback/credentials' && r.responseStatus === 200)"#,
            None,
        ).await.map(drop)
    }).await.map_err(|e| format!("test login did not finish: {e}"))?;
    // The test checks the landing page for each platform role.
    if helper == "browsingAsPlatformStaff" {
        return Ok(());
    }
    app.goto_frontend(page, workspace).await;
    if !page.url().starts_with(&format!("{origin}{workspace}")) {
        return Err("test user did not reach the expected workspace".into());
    }
    app.assert_visibility(page, "[data-testid=user-menu-button]", true)
        .await;
    Ok(())
}

fn check_lab(app: &crate::TestApp, origin: &str) -> Result<(), String> {
    let port = origin
        .strip_prefix("http://localhost:")
        .and_then(|s| s.parse::<u16>().ok());
    if port.is_none() || std::env::var("APP_URL").as_deref() != Ok(app.url()) {
        return Err("expected isolated loopback frontend and PHP server".into());
    }
    Ok(())
}

// Read the current synthetic user's business context in the tab that
// performed the navigation. Only the requested observation crosses to Rust.
#[allow(dead_code)]
pub async fn observe_entity(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    observation: &str,
) -> Result<serde_json::Value, String> {
    let origin = std::env::var("PEST_FRONTEND_URL").map_err(|e| e.to_string())?;
    check_lab(app, &origin)?;
    if !page.url().starts_with(&format!("{origin}/")) {
        return Err("unexpected entity observation origin".into());
    }
    let script = r#"async ([origin, observation]) => {
        if (location.origin !== origin) throw new Error("unexpected fixture origin");
        if (observation === "kind") {
            const context = await (await fetch("/api/auth/session")).json();
            return context.activeContext?.entity?.kind ?? null;
        }
        const seed = await (await fetch("/flesip/api/v2/me/session")).json();
        const entity = seed.activeContext?.entity;
        if (observation === "entity") return entity ?? [];
        if (observation !== "owner") throw new Error("unknown entity observation");
        const match = (seed.memberships?.entities ?? []).find(
            membership => (membership.entityUuid ?? null) === (entity?.uuid ?? null)
        );
        return match?.isOwner === true;
    }"#;
    let tab = page.playwright().clone();
    let input = [origin, observation.to_owned()];
    laravel_browser::run(async move { tab.evaluate(script, Some(&input)).await })
        .await
        .map_err(|_| "could not read the active entity from the isolated frontend".into())
}

// Only for the previous-page lifecycle probe. Start with a synthetic
// admin in the disposable Laravel app, using its ordinary Blade form.
#[allow(dead_code)]
pub async fn prepare_panel_admin(app: &crate::TestApp, email: &str) -> Result<(), String> {
    let origin = std::env::var("PEST_FRONTEND_URL").map_err(|e| e.to_string())?;
    check_lab(app, &origin)?;
    if std::env::var("APP_ENV").as_deref() != Ok("testing")
        || std::env::var("FLESIP_TEST_ROW").is_err()
        || !app.url().starts_with("http://127.0.0.1:")
        || !email.ends_with("@test.com")
    {
        return Err("expected a disposable panel fixture".into());
    }
    let login = app.visit("/login").await;
    if login.url() != format!("{}/login", app.url()) {
        return Err("unexpected panel login page".into());
    }
    let password = std::env::var("FLESIP_FIXTURE_PASSWORD").map_err(|e| e.to_string())?;
    login.fill("#email", email).await;
    login.fill("#password", &password).await;
    login
        .click("form[action='/login'] button[type=submit]")
        .await;
    let tab = login.playwright().clone();
    laravel_browser::run(async move {
        tab.wait_for_function("() => location.pathname !== '/login'", None)
            .await
            .map(drop)
    })
    .await
    .map_err(|_| "panel fixture did not leave the login form")?;
    if !login.url().starts_with(&format!("{}/", app.url())) {
        return Err("unexpected panel redirect".into());
    }
    Ok(())
}
