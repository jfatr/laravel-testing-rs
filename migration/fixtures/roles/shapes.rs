// Ways of writing an adapter that fit the direct engine. None of it runs: it has to be accepted, and to compile
// on both engines.
use laravel_browser::playwright_rs as pw;
use laravel_browser::playwright_rs::protocol::{Locator, Page as Tab};

mod helpers {
    use laravel_browser::playwright_rs::protocol::Page;

    pub trait Shown {
        async fn heading(&self) -> String;
    }

    impl Shown for Page {
        async fn heading(&self) -> String {
            self.locator("h1").inner_text().await.unwrap_or_default()
        }
    }
}

pub(crate) fn title() -> &'static str {
    "h1"
}

struct Panel<'a> {
    tab: &'a Tab,
    menu: Locator,
}

impl Panel<'_> {
    async fn open(&self, name: &str) -> pw::Result<()> {
        self.menu.click(None).await?;
        self.tab.get_by_text(name, true).first().click(None).await
    }
}

/* A comment that says page.playwright().close(), /* and another */ and "a quote. */
fn menu(tab: &Tab) -> Locator {
    tab.locator("nav").first()
}

async fn way_0(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let r = page
        .playwright()
        .goto("x", None)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn way_1(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let tab = page.playwright();
    let names: Vec<String> = tab
        .locator("li")
        .all_inner_texts()
        .await
        .unwrap()
        .into_iter()
        .filter(|n| n.starts_with("a"))
        .collect();
    names.first().unwrap().trim();
    Ok(())
}

async fn way_2(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let answer = app
        .request(reqwest::Method::GET, "/x")
        .send()
        .await
        .unwrap();
    answer.status();
    let h = answer
        .headers()
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    Ok(())
}

async fn way_3(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let cookies = page
        .playwright()
        .context()
        .unwrap()
        .cookies(None)
        .await
        .unwrap();
    let one = cookies
        .iter()
        .find(|c| c.name == "a")
        .map(|c| c.value.clone());
    for c in &cookies {
        c.domain.len();
    }
    Ok(())
}

async fn way_4(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let handle = page.playwright().clone();
    let url = String::new();
    laravel_browser::run(async move { handle.goto(&url, None).await.map(drop) })
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn way_5(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let r = tokio::time::timeout(std::time::Duration::from_secs(1), page.click("#a"))
        .await
        .map_err(|_| "late".to_string())?;
    Ok(())
}

async fn way_6(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let tab = page.playwright();
    while tab.locator("#a").is_visible().await.unwrap() {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    Ok(())
}

async fn way_7(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let status = if page.url().ends_with("a") { "x" } else { "y" };
    status.len();
    Ok(())
}

async fn way_8(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let text = format!("{}", page.text("#a").await);
    text.lines().filter(|l| !l.is_empty()).count();
    Ok(())
}

async fn way_9(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let mut tries = 0;
    loop {
        tries += 1;
        if page.playwright().title().await.unwrap() == "x" {
            break;
        }
        if tries > 3 {
            return Err(format!("{}", page.url()));
        }
    }
    Ok(())
}

async fn way_10(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let done = std::env::var("X").unwrap_or_default();
    let path = std::path::Path::new(&done);
    path.exists();
    Ok(())
}

async fn way_11(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let f = std::fs::read_to_string("x").ok().and_then(|t| {
        serde_json::from_str::<laravel_browser::playwright_rs::protocol::StorageState>(&t).ok()
    });
    if let Some(state) = f {
        page.playwright()
            .context()
            .unwrap()
            .set_storage_state(state)
            .await
            .unwrap();
    }
    Ok(())
}

async fn way_12(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let v: serde_json::Value = page.playwright().evaluate("1", None::<&()>).await.unwrap();
    v["a"].as_str().map(str::to_owned);
    v.get("b");
    Ok(())
}

async fn way_13(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    email: Option<&str>,
) -> Result<(), String> {
    let Some(email) = email else {
        return Err("none".into());
    };
    email.len();
    Ok(())
}

async fn retried(page: &laravel_browser::Page) -> Result<(), String> {
    use helpers::Shown;
    let tab = page.playwright();
    let panel = Panel {
        tab,
        menu: menu(tab),
    };
    for name in ["Reports", "Invoices"] {
        match panel.open(name).await {
            Ok(()) => {}
            Err(pw::Error::Timeout(why)) => return Err(why),
            Err(other) => return Err(other.to_string()),
        }
    }
    if let Err(error) = panel.tab.goto("http://127.0.0.1/", None).await {
        return Err(error.to_string());
    }
    tab.heading()
        .await
        .is_empty()
        .then_some(())
        .ok_or_else(|| "a heading".to_owned())
}

pub async fn sign_in(
    app: &crate::TestApp,
    page: &laravel_browser::Page,
    _helper: &str,
    email: Option<&str>,
    _modules: &[&str],
) -> Result<(), String> {
    way_0(app, page, email).await?;
    retried(page).await
}
