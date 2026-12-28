// Every operation that an adapter can use on both engines, and what each one gives. The answers go to a file
// of ROLES_DATA, and have to be the same.
use std::collections::HashMap;
use std::time::Duration;

use laravel_browser::Page as Screen;
use laravel_browser::playwright_rs::{
    self,
    protocol::{
        AriaRole, BrowserContext, ClearCookiesOptions, ClickOptions, Cookie, FetchOptions,
        GetByRoleOptions, GotoOptions, KeyboardModifier, LocalStorageItem, Locator, MouseButton,
        Origin, Page as Tab, PressSequentiallyOptions, StorageState, WaitForFunctionOptions,
        WaitForOptions, WaitForState, WaitUntil,
    },
};

type Answer<T = ()> = Result<T, playwright_rs::Error>;

struct Notes {
    lines: Vec<String>,
    base: String,
}

impl Notes {
    fn add(&mut self, name: &str, value: impl std::fmt::Debug) {
        let value = format!("{value:?}").replace(&self.base, "@");
        self.lines.push(format!("{name}: {value}"));
    }

    /// Only whether it failed: each engine has its own words.
    fn fails<T>(&mut self, name: &str, value: Answer<T>) {
        let how = match value {
            Ok(_) => "passes",
            Err(playwright_rs::Error::Timeout(_)) => "times out",
            Err(playwright_rs::Error::AssertionTimeout(_)) => "is not so",
            Err(_) => "fails",
        };
        self.lines.push(format!("{name}: {how}"));
    }
}

const FORM: &str = r#"<h1 id=title>A  title</h1><label>Name <input id=name placeholder="Your name"></label>
<input type=checkbox id=agree><button id=save onclick="count.textContent=+count.textContent+1">Save</button>
<p id=count>0</p><ul><li data-testid=one>One</li><li>Two</li></ul><p id=late hidden>Late</p><input id=off disabled>
<p id=keys></p><script>
save.oncontextmenu = event => { event.preventDefault(); keys.textContent += 'right ' };
save.addEventListener('click', event => keys.textContent += event.shiftKey ? 'shift ' : event.detail + ' ');
name.onkeydown = event => keys.textContent += event.key;
setTimeout(() => { late.hidden = false; window.ready = 1 }, 200);
</script>"#;

async fn on_the_page(tab: &Tab, notes: &mut Notes, url: &str) -> Answer {
    let answer = tab.goto(&format!("{url}/open"), None).await?;
    notes.add("goto answers", answer.is_some());
    let within = tab.goto(&format!("{url}/open#part"), None).await?;
    notes.add("goto a part answers", within.is_some());
    let write = "html => { document.open(); document.write(html); document.close(); return null }";
    tab.evaluate::<_, Option<bool>>(write, Some(&FORM)).await?;
    notes.add("url", tab.url());
    notes.add("title", tab.title().await?);
    notes.add("h1", tab.locator("#title").inner_text().await?);
    notes.add("content", tab.content().await?.contains("Your name"));
    let sum: i64 = tab.evaluate("([a, b]) => a + b", Some(&(2, 3))).await?;
    notes.add("evaluate", sum);
    notes.add(
        "evaluate that throws",
        tab.evaluate::<(), i64>("() => { throw new Error('no') }", None)
            .await
            .is_err(),
    );
    let ready = WaitForFunctionOptions::default().timeout(3000.0);
    tab.wait_for_function("() => window.ready", Some(ready))
        .await?;
    let never = WaitForFunctionOptions::default().timeout(150.0);
    notes.fails(
        "wait_for_function",
        tab.wait_for_function("() => window.never", Some(never))
            .await,
    );
    fields(tab, notes).await?;
    waits(tab, notes).await
}

async fn fields(tab: &Tab, notes: &mut Notes) -> Answer {
    let name = tab.get_by_label("name", false);
    name.fill("Ada", None).await?;
    notes.add("filled", name.input_value(None).await?);
    name.clear(None).await?;
    let slowly = PressSequentiallyOptions::builder().delay(2.0).build();
    name.press_sequentially("Eva", Some(slowly)).await?;
    name.press("Backspace", None).await?;
    let by_placeholder = tab.get_by_placeholder("Your name", true);
    notes.add("typed", by_placeholder.input_value(None).await?);
    let agree = tab.locator("#agree");
    agree.check(None).await?;
    notes.add("checked", agree.is_checked().await?);
    agree.uncheck(None).await?;
    notes.add("unchecked", agree.is_checked().await?);

    let mut named = GetByRoleOptions::default();
    named.name = Some("save".into());
    let save = tab.get_by_role(AriaRole::Button, Some(named));
    save.click(None).await?;
    save.dblclick(None).await?;
    let click = ClickOptions::builder();
    save.click(Some(click.modifiers(vec![KeyboardModifier::Shift]).build()))
        .await?;
    let right = ClickOptions::builder().button(MouseButton::Right).build();
    save.click(Some(right)).await?;
    save.hover(None).await?;
    save.focus().await?;
    notes.add("count", tab.locator("#count").text_content().await?);
    notes.add("keys", tab.locator("#keys").inner_text().await?);
    notes.add("save is enabled", save.is_enabled().await?);
    notes.add("off is disabled", tab.locator("#off").is_disabled().await?);

    let items = tab.locator("li");
    notes.add("items", items.count().await?);
    notes.add("texts", items.all_inner_texts().await?);
    for at in 0..items.count().await? {
        notes.add("item", items.nth(at as i32).inner_html().await?);
    }
    notes.add("last", items.last().inner_text().await?);
    let one: Locator = tab.get_by_test_id("one");
    notes.add("one", one.get_attribute("data-testid").await?);
    notes.add("exact", tab.get_by_text("one", true).count().await?);
    notes.add("part", tab.get_by_text("one", false).count().await?);
    notes.add(
        "inside",
        tab.locator("ul").get_by_text("Two", true).count().await?,
    );
    notes.add(
        "visible",
        tab.locator("p").visible().first().is_visible().await?,
    );
    notes.add("absent", tab.locator("#absent").is_hidden().await?);
    notes.fails("two of them", items.is_visible().await);
    notes.fails("two for a click", items.inner_text().await);
    Ok(())
}

async fn waits(tab: &Tab, notes: &mut Notes) -> Answer {
    let soon = Duration::from_millis(200);
    for (name, selector, state) in [
        ("late is shown", "#late", WaitForState::Visible),
        ("late is there", "#late", WaitForState::Attached),
        ("absent is hidden", "#absent", WaitForState::Hidden),
        ("absent is gone", "#absent", WaitForState::Detached),
        ("absent is shown", "#absent", WaitForState::Visible),
        ("late is gone", "#late", WaitForState::Detached),
        ("two are shown", "li", WaitForState::Visible),
    ] {
        let options = WaitForOptions::builder()
            .state(state)
            .timeout(200.0)
            .build();
        notes.fails(name, tab.locator(selector).wait_for(Some(options)).await);
    }
    let expect = |selector: &str| playwright_rs::expect(tab.locator(selector)).with_timeout(soon);
    notes.fails("expect it shown", expect("#late").to_be_visible().await);
    notes.fails(
        "expect absent shown",
        expect("#absent").to_be_visible().await,
    );
    notes.fails(
        "expect absent hidden",
        expect("#absent").to_be_hidden().await,
    );
    notes.fails("expect late hidden", expect("#late").to_be_hidden().await);
    notes.fails("expect two shown", expect("li").to_be_visible().await);
    notes.fails(
        "expect a text",
        expect("#title").to_contain_text("a title").await,
    );
    notes.fails(
        "expect its text",
        expect("#title").to_contain_text("A title").await,
    );
    Ok(())
}

async fn elsewhere(tab: &Tab, notes: &mut Notes, url: &str) -> Answer {
    let short = || GotoOptions::new().timeout(Duration::from_millis(200));
    tab.goto(&format!("{url}/login"), None).await?;
    for glob in [
        "**/login",
        "**/{home,login}",
        "**/logi",
        "/login",
        "**/*",
        "{a",
    ] {
        notes.fails(glob, tab.wait_for_url(glob, Some(short())).await);
    }
    // Its own limit, or else the one of the tab, which counts no other wait.
    let slow = format!("{url}/sleep");
    tab.set_default_navigation_timeout(100.0).await;
    notes.fails("a slow page", tab.goto(&slow, None).await);
    // Playwright lets that navigation go on, and it would break the next one.
    let arrives = Duration::from_millis(800);
    tokio::time::sleep(arrives).await;
    let longer = GotoOptions::new().timeout(Duration::from_secs(9));
    notes.fails(
        "a slow page with its own limit",
        tab.goto(&slow, Some(longer)).await,
    );
    notes.fails("a slow page again", tab.reload(None).await);
    tokio::time::sleep(arrives).await;
    tab.set_default_navigation_timeout(0.0).await;
    notes.fails("a slow page without a limit", tab.goto(&slow, None).await);
    let forever = GotoOptions::new().timeout(Duration::ZERO);
    tab.set_default_navigation_timeout(100.0).await;
    notes.fails("without its own", tab.goto(&slow, Some(forever)).await);
    tab.set_default_navigation_timeout(90_000.0).await;
    tab.goto(&format!("{url}/login"), None).await?;
    let whole = format!("{url}/login");
    notes.fails("the whole url", tab.wait_for_url(&whole, None).await);
    tab.goto(
        &format!("{url}/open"),
        Some(GotoOptions::new().wait_until(WaitUntil::Commit)),
    )
    .await?;
    tab.wait_for_load_state(Some(WaitUntil::Load)).await?;
    tab.go_back(None).await?;
    notes.add("back", tab.url());
    tab.go_forward(None).await?;
    tab.reload(None).await?;
    notes.add("forward", tab.url());
    notes.fails(
        "a server that is not there",
        tab.goto("http://127.0.0.1:9/", None).await,
    );
    // Chrome shows its page of errors in Playwright's next navigation, if that one comes at once.
    tokio::time::sleep(Duration::from_millis(300)).await;
    tab.goto(&format!("{url}/open"), None).await.map(drop)
}

async fn session(tab: &Tab, context: &BrowserContext, notes: &mut Notes, url: &str) -> Answer {
    context.clear_cookies(None).await?;
    let own = [
        Cookie::new("a", "1").url(format!("{url}/account/login")),
        Cookie::new("b", "2")
            .domain("127.0.0.1")
            .same_site("Strict")
            .http_only(true),
        Cookie::new("c", "3").domain("example.test").secure(true),
    ];
    context.add_cookies(&own).await?;
    let names = |cookies: Vec<Cookie>| {
        let mut all: Vec<_> = cookies.iter().map(|c| format!("{c:?}")).collect();
        all.sort();
        all
    };
    notes.add("cookies", names(context.cookies(None).await?));
    let here = format!("{url}/open");
    notes.add(
        "cookies of a url",
        names(context.cookies(Some(&[&here])).await?),
    );
    notes.fails(
        "a cookie without a place",
        context.add_cookies(&[Cookie::new("d", "4")]).await,
    );
    notes.fails(
        "a cookie that ended before",
        context
            .add_cookies(&[Cookie::new("d", "4").url(url).expires(-5.0)])
            .await,
    );
    context
        .clear_cookies(Some(ClearCookiesOptions::default().name("b")))
        .await?;
    notes.add("without b", names(context.cookies(None).await?));

    let storage = tab.local_storage();
    storage.clear().await?;
    storage.set_item("theme", "it's \"dark\"").await?;
    storage.set_item("size", "2").await?;
    storage.remove_item("size").await?;
    notes.add("theme", storage.get_item("theme").await?);
    notes.add("size", storage.get_item("size").await?);
    tab.session_storage().set_item("tab", "1").await?;
    notes.add("session storage", tab.session_storage().items().await?);
    let state = context.storage_state(None).await?;
    notes.add("origins", &state.origins);

    let given = vec![LocalStorageItem::new("role", "admin")];
    let next = StorageState::default()
        .cookies(vec![Cookie::new("session", "x").domain("127.0.0.1")])
        .origins(vec![Origin::new(url, given)]);
    context.set_storage_state(next).await?;
    notes.add("restored", names(context.cookies(None).await?));
    notes.add("restored storage", tab.local_storage().items().await?);
    context
        .add_init_script("localStorage.setItem('early', document.readyState)")
        .await?;
    tab.add_init_script("window.first = localStorage.early")
        .await?;
    tab.reload(None).await?;
    let early: Option<String> = tab.evaluate("window.first", None::<&()>).await?;
    notes.add("early", early);
    context.set_storage_state(state).await
}

async fn requests(tab: &Tab, context: &BrowserContext, notes: &mut Notes, url: &str) -> Answer {
    context.clear_cookies(None).await?;
    let headers = |name: &str, value: &str| HashMap::from([(name.to_owned(), value.to_owned())]);
    context
        .set_extra_http_headers(headers("x-role", "context"))
        .await?;
    let echo = format!("{url}/echo");
    let show = "async url => (await fetch(url)).text()";
    notes.add(
        "page header",
        tab.evaluate::<_, String>(show, Some(&echo)).await?,
    );
    tab.set_extra_http_headers(headers("X-Role", "page"))
        .await?;
    notes.add(
        "its own header",
        tab.evaluate::<_, String>(show, Some(&echo)).await?,
    );

    let request = context.request().await?;
    notes.add("echo", request.get(&echo, None).await?.text().await?);
    let post = || FetchOptions::builder().post_data("a=1".into());
    for (name, options) in [
        ("post", post().build()),
        (
            "post with headers",
            post().headers(headers("Content-Type", "text/x")).build(),
        ),
        (
            "post bytes",
            FetchOptions::builder().post_data_bytes(vec![0, 1]).build(),
        ),
        (
            "post and own role",
            post().headers(headers("X-ROLE", "own")).build(),
        ),
        ("post nothing", FetchOptions::default()),
    ] {
        notes.add(
            name,
            request.post(&echo, Some(options)).await?.text().await?,
        );
    }
    notes.add(
        "put",
        request
            .put(&echo, Some(post().build()))
            .await?
            .text()
            .await?,
    );
    notes.add(
        "patch",
        request
            .patch(&echo, Some(post().build()))
            .await?
            .text()
            .await?,
    );
    notes.add("delete", request.delete(&echo, None).await?.text().await?);
    notes.add("head", request.head(&echo, None).await?.body().await?);
    let own = FetchOptions::builder().method("options".into()).build();
    notes.add(
        "fetch",
        request.fetch(&echo, Some(own)).await?.text().await?,
    );
    for code in [301, 302, 303, 307, 308] {
        let to = format!("{url}/hop?code={code}");
        let answer = request.post(&to, Some(post().build())).await?;
        notes.add(
            "redirect",
            (code, answer.status(), answer.url(), answer.text().await?),
        );
        answer.dispose().await?;
    }
    let stay = FetchOptions::builder().max_redirects(0).build();
    let answer = request
        .get(&format!("{url}/hop?code=302"), Some(stay))
        .await?;
    notes.add("stays", (answer.status(), answer.ok(), answer.url()));
    let once = FetchOptions::builder().max_redirects(1).build();
    notes.fails(
        "two hops",
        request.get(&format!("{url}/hop?times=2"), Some(once)).await,
    );
    let brief = FetchOptions::builder().timeout(100.0).build();
    notes.fails(
        "late",
        request.get(&format!("{url}/sleep"), Some(brief)).await,
    );
    notes.fails("no server", request.get("http://127.0.0.1:9/", None).await);
    notes.fails("a path alone", request.get("/echo", None).await);
    let missing = request.get(&format!("{url}/token?no"), None).await?;
    notes.fails("no list", missing.json::<Vec<i64>>().await);
    // The cookies that the answers left are in the page, and the page's are in the requests.
    request.get(&format!("{url}/give"), None).await?;
    let names = |cookies: Vec<Cookie>| {
        let mut all: Vec<_> = cookies
            .into_iter()
            .map(|c| {
                let ends = if c.expires > 0.0 { "later" } else { "never" };
                (
                    c.name,
                    c.value,
                    c.domain,
                    c.path,
                    ends,
                    c.http_only,
                    c.secure,
                    c.same_site,
                )
            })
            .filter(|c| c.0 != "token")
            .collect();
        all.sort();
        all
    };
    notes.add("given", names(context.cookies(None).await?));
    let set =
        "() => { document.cookie = 'mine=1; path=/'; return document.cookie.includes('given') }";
    notes.add(
        "the page has it",
        tab.evaluate::<(), bool>(set, None).await?,
    );
    notes.add("both", request.get(&echo, None).await?.text().await?);
    notes.add(
        "the page sends",
        tab.evaluate::<_, String>(show, Some(&echo)).await?,
    );
    context.set_extra_http_headers(HashMap::new()).await?;
    tab.set_extra_http_headers(HashMap::new()).await
}

pub async fn sign_in(
    app: &crate::TestApp,
    page: &Screen,
    _helper: &str,
    _email: Option<&str>,
    _modules: &[&str],
) -> Result<(), String> {
    let base = app.url().to_owned();
    let mut notes = Notes {
        lines: vec![],
        base: base.clone(),
    };
    page.visit("/login")
        .await
        .fill("#email", "ada@example.test")
        .await;
    page.fill("#password", "secret").await.press("Sign").await;
    page.assert_path("/panel").await.assert_see("Hello").await;
    page.assert_dont_see("Password").await.click("h1").await;
    notes.add("page text", page.text("#role").await);
    notes.add("page url", page.url());
    app.assert_visibility(page, "#role", true).await;
    app.poll_visibility(page, "#role", 500, 10).await;
    app.wait_until_gone(page, "#absent", 500, 10).await;
    notes.add("first visible", app.first_visible(page, "#role").await);

    let tab = page.playwright().clone();
    let notes = laravel_browser::run(async move {
        let context = tab.context()?;
        on_the_page(&tab, &mut notes, &base).await?;
        elsewhere(&tab, &mut notes, &base).await?;
        session(&tab, &context, &mut notes, &base).await?;
        requests(&tab, &context, &mut notes, &base).await?;
        Ok::<_, playwright_rs::Error>(notes)
    })
    .await
    .map_err(|error| error.to_string())?;
    let place = std::env::var("ROLES_NOTES").expect("ROLES_NOTES names a file");
    std::fs::write(place, notes.lines.join("\n") + "\n").map_err(|error| error.to_string())
}

pub async fn observe_entity(
    _app: &crate::TestApp,
    _page: &Screen,
    _observation: &str,
) -> Result<serde_json::Value, String> {
    Err("nothing to observe".into())
}

pub async fn prepare_panel_admin(_app: &crate::TestApp, _email: &str) -> Result<(), String> {
    Err("no panel here".into())
}
