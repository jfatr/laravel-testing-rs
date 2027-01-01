//! One page, with the calls of Pest Browser's `Webpage`: `run()` of `page.cjs`, call by call.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel_browser::direct::{
    Browser, Button, Click, Context, ContextOptions, Device, Error, Page, Presence, Ready,
};
use reqwest::Url;
use tokio::time::{Instant, sleep};

use super::super::url::matcher;
use super::value::Js;

/// Why a call has no value.
#[derive(Debug, Clone)]
pub(super) enum Failure {
    /// It may hold later.
    Failed(String),
    /// What no repetition mends.
    Refused(String),
    /// The direct engine can't tell.
    Lacks(String),
}

pub(super) type Answer<T = Option<String>> = Result<T, Failure>;

pub(super) fn failed<T>(message: impl Into<String>) -> Answer<T> {
    Err(Failure::Failed(message.into()))
}

pub(super) fn lacks<T>(what: impl Into<String>) -> Answer<T> {
    Err(Failure::Lacks(what.into()))
}

/// The directory and the variables of the PHP process.
#[derive(serde::Deserialize)]
pub(super) struct Place {
    cwd: PathBuf,
    env: HashMap<String, String>,
}

pub(super) struct Visit {
    pub(super) place: Place,
    context: Option<Context>,
    /// How long a step waits, in milliseconds.
    pub(super) now: f64,
    /// What `callable` made of each script.
    scripts: HashMap<String, String>,
}

/// The function that the documents tell their errors and logs to.
const REPORT: &str = "__laravelTestingReport";

/// The same script as in `page.cjs`, but that it tells a text.
const REPORTS: &str = r"(() => {
    const {stringify} = JSON
    const report = entry => { try { window.__laravelTestingReport(stringify(entry)) } catch {} }
    window.__pestBrowser = {jsErrors: [], consoleLogs: []}
    const log = console.log
    console.log = (...args) => {
        const message = args.map(String).join(' ')
        report({kind: 'log', message})
        window.__pestBrowser.consoleLogs.push({timestamp: Date.now(), message})
        log.apply(console, args)
    }
    window.addEventListener('error', ({message, filename, lineno, colno}) => {
        report({kind: 'error', message})
        window.__pestBrowser.jsErrors.push({message, filename, lineno, colno})
    })
    window.addEventListener('unhandledrejection', event =>
        report({kind: 'error', message: event.reason instanceof Error ? event.reason.message : String(event.reason)}))
})()";

/// Repeating these would act twice on the page. Pest lets Playwright wait for the element instead.
const ONCE: &[&str] = &[
    "typeSlowly",
    "click",
    "rightClick",
    "press",
    "pressAndWaitFor",
    "keys",
    "drag",
    "append",
    "submit",
    "navigate",
    "refresh",
    "back",
    "forward",
    "assertNoAccessibilityIssues",
    "keyDown",
    "keyUp",
    "frame",
    "locator",
    "wait",
    "addInitScript",
    "evaluate",
    "waitForFunction",
    "waitForURL",
    "waitForSelector",
    "title",
];

/// How long a step waits when the test sets no limit, which is Playwright's zero. PHP waits for less.
const FOREVER: f64 = 3_600_000.0;

/// The elements that a name stands for: the one that a step acts on, and all, to count them.
pub(super) struct Found {
    pub(super) one: String,
    pub(super) every: String,
}

impl Found {
    /// The first match for what acts on one element, and all of them to count.
    pub(super) fn any(every: String) -> Self {
        Self {
            one: format!("{every} >> nth=0"),
            every,
        }
    }
}

impl Visit {
    pub(super) fn new(place: Place) -> Self {
        Self {
            place,
            context: None,
            now: 5000.0,
            scripts: HashMap::new(),
        }
    }

    pub(super) fn url(&self) -> Option<String> {
        self.context.as_ref().map(|context| context.page().url())
    }

    pub(super) fn end(self) -> Option<Context> {
        self.context
    }

    pub(super) fn page(&self) -> Answer<&Page> {
        match &self.context {
            Some(context) => Ok(context.page()),
            None => Err(Failure::Refused("The page did not open".into())),
        }
    }

    /// The answer to one line of PHP, as JSON.
    pub(super) async fn answer(&mut self, line: &str, browser: Option<&Browser>) -> Answer {
        let call: (String, Vec<Js>, f64, f64, f64) =
            serde_json::from_str(line).map_err(|error| Failure::Refused(error.to_string()))?;
        let (method, args, frame, limit, once) = call;
        self.wait_for(once);
        if method == "open" {
            let Some(browser) = browser else {
                return lacks("a browser");
            };
            return self.open(browser, &args).await;
        }
        self.page()?;
        if frame != 0.0 {
            return lacks("frames");
        }
        if ONCE.contains(&method.as_str()) {
            return self.command(&method, &args).await;
        }
        // Pest repeats any other call until it holds, each time with what is left of the deadline.
        let end = Instant::now() + Duration::from_secs_f64(limit.max(0.0) / 1000.0);
        while Instant::now() < end {
            self.wait_for((left(end) * 1000.0).max(1.0));
            match self.command(&method, &args).await {
                Err(Failure::Failed(_)) => sleep(Duration::from_millis(10)).await,
                settled => return settled,
            }
        }
        self.wait_for(once);
        self.command(&method, &args).await
    }

    /// How long the next steps wait.
    pub(super) fn wait_for(&mut self, limit: f64) {
        self.now = limit;
        if let Some(context) = &self.context {
            context.page().set_timeout(self.limit());
        }
    }

    pub(super) fn limit(&self) -> Duration {
        let limit = if self.now > 0.0 { self.now } else { FOREVER };
        Duration::from_secs_f64(limit / 1000.0)
    }

    async fn open(&mut self, browser: &Browser, args: &[Js]) -> Answer {
        let (url, given, settings) = (arg(args, 0), arg(args, 1), arg(args, 2));
        let mut options = ContextOptions::default();
        let mut device = Device {
            scale: 2.0,
            ..Device::default()
        };
        options.viewport = (1728, 1117);
        options.locale = Some("en-US".into());
        options.timezone = Some("UTC".into());
        options.color_scheme = Some("light".into());
        for (name, value) in fields(settings)? {
            match (name.as_str(), value.text()) {
                ("colorScheme", Some(scheme)) => options.color_scheme = Some(scheme.into()),
                ("userAgent", Some(agent)) if !agent.is_empty() => {
                    options.user_agent = Some(agent.into());
                }
                _ => {}
            }
        }
        for (name, value) in fields(given)? {
            let missing = || Failure::Lacks(format!("the context option {name}"));
            match name.as_str() {
                "locale" => options.locale = Some(value.text().ok_or_else(missing)?.into()),
                "timezoneId" => options.timezone = Some(value.text().ok_or_else(missing)?.into()),
                "userAgent" => options.user_agent = Some(value.text().ok_or_else(missing)?.into()),
                "colorScheme" => {
                    options.color_scheme = Some(value.text().ok_or_else(missing)?.into());
                }
                "deviceScaleFactor" => device.scale = positive(value).ok_or_else(missing)?,
                "isMobile" => device.is_mobile = flag(value).ok_or_else(missing)?,
                "hasTouch" => device.has_touch = flag(value).ok_or_else(missing)?,
                "viewport" => {
                    let side = |name: &str| pixels(field(value, name)?);
                    options.viewport = (
                        side("width").ok_or_else(missing)?,
                        side("height").ok_or_else(missing)?,
                    );
                }
                "geolocation" => {
                    let place = fields(value)?;
                    let side = |name: &str| match field(value, name) {
                        Some(Js::Number(value)) => Some(*value),
                        _ => None,
                    };
                    let latitude = side("latitude").filter(|side| side.abs() <= 90.0);
                    let longitude = side("longitude").filter(|side| side.abs() <= 180.0);
                    if place.len() != 2 {
                        return Err(missing());
                    }
                    options.geolocation = Some((
                        latitude.ok_or_else(missing)?,
                        longitude.ok_or_else(missing)?,
                    ));
                }
                "permissions" => {
                    // The only one with the same name in Playwright and in Chrome that the page of PHP asks for.
                    if value
                        .items()
                        .iter()
                        .any(|one| one.text() != Some("geolocation"))
                    {
                        return Err(missing());
                    }
                    // None at all grants nothing, as in Playwright.
                    options.permissions = value.items().iter().map(Js::string).collect();
                }
                _ => return Err(missing()),
            }
        }
        if !matches!(options.color_scheme.as_deref(), Some("light" | "dark")) {
            return lacks("another color scheme");
        }
        options.device = Some(device);
        options.follows_network = true;
        options.timeout = self.limit();
        let zone = options.timezone.clone().unwrap_or_default();
        let context = browser.context_with("", options).await.map_err(|error| {
            let message = error.to_string();
            Failure::Refused(if message.contains("Invalid timezone") {
                format!("browserContext.newPage: Invalid timezone ID: {zone}")
            } else {
                format!("browser.newContext: {message}")
            })
        })?;
        let page = context.page();
        page.set_timeout(self.limit());
        say("browser.newContext", page.listen(REPORT).await)?;
        say("browser.newContext", page.add_init_script(REPORTS).await)?;
        self.context = Some(context);
        self.go(url, &Js::Undefined).await?;
        Ok(None)
    }

    pub(super) async fn go(&self, address: &Js, options: &Js) -> Answer<()> {
        let address = address.string();
        let base = self.place.env.get("UNIT_BROWSER_URL");
        let url = match base.filter(|base| !base.is_empty()) {
            Some(base) => Url::parse(base).and_then(|base| base.join(&address)),
            None => Url::parse(&address),
        };
        let Ok(url) = url else {
            return failed("Invalid URL");
        };
        if !["http", "https"].contains(&url.scheme()) {
            return Err(Failure::Refused("Expected HTTP test frontend".into()));
        }
        let (mut ready, mut limit) = (Ready::Load, self.limit());
        for (name, value) in fields(options)? {
            match name.as_str() {
                "waitUntil" => ready = load_state(value, "waitUntil")?,
                "timeout" => limit = milliseconds(value)?,
                _ => return lacks(format!("a navigation with {name}")),
            }
        }
        let page = self.page()?;
        let reached = page.goto_until(url.as_str(), ready, limit).await;
        say("page.goto", reached)?;
        // The frames are those of the page that it reached.
        self.can_be_quiet(ready)
    }

    /// A frame of another process may still ask for something, and this engine doesn't see it.
    fn can_be_quiet(&self, ready: Ready) -> Answer<()> {
        if ready == Ready::NetworkIdle && self.page()?.has_far_frames() {
            return lacks("a quiet network with frames of other sites");
        }
        Ok(())
    }

    pub(super) async fn wait_until(&self, state: &Js) -> Answer<()> {
        let ready = load_state(state, "page.waitForLoadState: state")?;
        let page = self.page()?;
        let reached = page.wait_until(ready).await;
        self.can_be_quiet(ready)?;
        say("page.waitForLoadState", reached)
    }

    /// Playwright calls a string that is a function and evaluates any other. Only its syntax tells here:
    /// nothing of it runs outside the page.
    async fn callable(&mut self, source: &str) -> Answer<String> {
        if let Some(known) = self.scripts.get(source) {
            return Ok(known.clone());
        }
        let is_expression = say("evaluate", self.page()?.is_expression(source).await)?;
        let made = if is_expression {
            format!(
                "(() => {{ const value = ({source}\n); return typeof value === 'function' ? value() : value }})()"
            )
        } else {
            source.to_owned()
        };
        self.scripts.insert(source.to_owned(), made.clone());
        Ok(made)
    }

    /// The value of a script of the test.
    pub(super) async fn evaluate(&mut self, source: &str) -> Answer<Js> {
        let source = self.callable(source).await?;
        match self.page()?.evaluate_typed(&source).await {
            Ok(value) => Ok(Js::from_wire(&value)),
            Err(Error::Timeout(_)) => failed(format!("Timeout {}ms exceeded.", self.now)),
            Err(Error::Script(message)) => failed(format!("frame.evaluate: {message}")),
            Err(error) => failed(error.to_string()),
        }
    }

    async fn reported(&mut self, kind: &str) -> Answer<Vec<String>> {
        self.evaluate("undefined").await?;
        let reports = self.page()?.heard(REPORT);
        Ok((reports.iter())
            .filter_map(|entry| serde_json::from_str::<serde_json::Value>(entry).ok())
            .filter(|entry| entry["kind"] == kind)
            .map(|entry| entry["message"].as_str().unwrap_or_default().to_owned())
            .collect())
    }

    /// The reports of these kinds, one after the other.
    pub(super) async fn said(&mut self, kinds: &[&str]) -> Answer<Vec<String>> {
        let mut found = Vec::new();
        for kind in kinds {
            found.extend(self.reported(kind).await?);
        }
        Ok(found)
    }

    /// An explicit selector must match one element. A name, an id or a text takes the first.
    pub(super) async fn find(&self, selector: &Js, value: &Js) -> Answer<Found> {
        let selector = text(selector)?;
        let having = if value.is_missing() {
            String::new()
        } else {
            format!("[value={}]", in_quotes(&value.string()))
        };
        if is_explicit(selector) {
            let every = format!("{selector}{having}");
            return Ok(Found {
                one: every.clone(),
                every,
            });
        }
        if selector.starts_with('@') {
            let id = in_quotes(&selector.replace('@', ""));
            return Ok(Found::any(format!(
                "[data-testid={id}]{having}, [data-test={id}]{having}"
            )));
        }
        let page = self.page()?;
        for name in ["id", "name"] {
            let every = format!("[{name}=\"{selector}\"]{having}");
            if say("locator.evaluateAll", page.count(&every).await)? > 0 {
                return Ok(Found::any(every));
            }
        }
        if !value.is_missing() {
            return failed(format!("Selector [{selector}] does not match any element."));
        }
        Ok(Found::any(by_text(selector, true)))
    }

    async fn command(&mut self, method: &str, args: &[Js]) -> Answer {
        let (a, b, c) = (arg(args, 0), arg(args, 1), arg(args, 2));
        if method.starts_with("assert") || method == "waitForText" {
            return self.check(method, a, b, c).await.map(|()| None);
        }
        let none = Js::Undefined;
        match method {
            "navigate" => self.go(a, b).await?,
            // Playwright may take the end of the navigation that goes on for the one of this call.
            "refresh" | "back" | "forward" if self.page()?.is_leaving() => {
                return lacks("a reload or a step in the history while the page goes elsewhere");
            }
            "refresh" => {
                let page = self.page()?;
                page.set_navigation_timeout(self.limit());
                say("page.reload", page.reload().await)?;
            }
            "back" | "forward" => {
                let page = self.page()?;
                page.set_navigation_timeout(self.limit());
                if method == "back" {
                    say("page.goBack", page.back().await)?;
                } else {
                    say("page.goForward", page.forward().await)?;
                }
            }
            "addInitScript" => {
                say(
                    "context.addInitScript",
                    self.page()?.add_init_script(&a.string()).await,
                )?;
            }
            "resize" => {
                let (Some(width), Some(height)) = (pixels(a), pixels(b)) else {
                    return lacks("a window of such a size");
                };
                say(
                    "page.setViewportSize",
                    self.page()?.set_viewport(width, height).await,
                )?;
            }
            "wait" => {
                if a.is_missing() {
                    return Err(Failure::Refused(
                        "wait() without seconds needs a person".into(),
                    ));
                }
                pause(a.number()).await;
            }
            "waitForEvent" => self.wait_until(a).await?,
            "waitForLoadState" => self.wait_until(a.or(&Js::Text("load".into()))).await?,
            "waitForFunction" => {
                let source = self.callable(&a.string()).await?;
                let page = self.page()?;
                say(
                    "page.waitForFunction",
                    page.wait_for_function(&source).await,
                )?;
            }
            "waitForURL" => self.wait_for_url(a).await?,
            "waitForSelector" => {
                let (state, strict) = self.presence(b)?;
                let page = self.page()?;
                say(
                    "page.waitForSelector",
                    page.wait_for(text(a)?, state, strict).await,
                )?;
            }
            "url" => return Ok(self.url().map(|url| super::value::quoted(&url))),
            "title" => return written(say("page.title", self.page()?.title().await)?),
            "content" => return written(say("page.content", self.page()?.content().await)?),
            "script" | "evaluate" => {
                let value = self.evaluate(&a.string()).await?;
                return value.json().or_else(failed);
            }
            "keyDown" => say("keyboard.down", self.page()?.hold_key(text(a)?).await)?,
            "keyUp" => say("keyboard.up", self.page()?.release_key(text(a)?).await)?,
            "frame" => return lacks("frames"),
            "locator" => {
                return self.locate(a, text(b)?, c.list()).await;
            }

            "click" | "press" => {
                let found = self.find(a, &none).await?;
                let click = self.click_of(b)?;
                say(
                    "locator.click",
                    self.page()?.click_with(&found.one, &click).await,
                )?;
            }
            "pressAndWaitFor" => {
                let found = self.find(a, &none).await?;
                say("locator.click", self.page()?.click(&found.one).await)?;
                pause(b.or(&Js::Number(1.0)).number()).await;
            }
            "rightClick" => {
                let found = self.find(a, &none).await?;
                let click = Click {
                    button: Button::Right,
                    ..Click::default()
                };
                say(
                    "locator.click",
                    self.page()?.click_with(&found.one, &click).await,
                )?;
            }
            "submit" => {
                say(
                    "locator.click",
                    self.page()?.click("[type=\"submit\"]").await,
                )?;
            }
            "hover" => {
                let found = self.find(a, &none).await?;
                say("locator.hover", self.page()?.hover(&found.one).await)?;
            }
            "type" | "fill" => {
                let found = self.find(a, &none).await?;
                say(
                    "locator.fill",
                    self.page()?.fill(&found.one, &b.string()).await,
                )?;
            }
            "typeSlowly" => {
                let text = b.string();
                let delay = c.or(&Js::Number(100.0)).number().max(0.0);
                let found = self.find(a, &none).await?;
                let page = self.page()?;
                let all = delay * text.chars().count() as f64;
                page.set_timeout(self.limit() + Duration::from_secs_f64(all / 1000.0));
                let pause = Duration::from_secs_f64(delay / 1000.0);
                say(
                    "locator.pressSequentially",
                    page.type_slowly(&found.one, &text, pause).await,
                )?;
            }
            "append" => {
                let found = self.find(a, &none).await?;
                let page = self.page()?;
                let value = say("locator.inputValue", page.value(&found.one).await)?;
                let value = format!("{value}{}", b.string());
                say("locator.fill", page.fill(&found.one, &value).await)?;
            }
            "clear" => {
                let found = self.find(a, &none).await?;
                say("locator.clear", self.page()?.fill(&found.one, "").await)?;
            }
            "keys" => {
                for key in b.items() {
                    let found = self.find(a, &none).await?;
                    say(
                        "locator.press",
                        self.page()?.press_key(&found.one, text(key)?).await,
                    )?;
                }
            }
            "select" => {
                let found = self.find(a, &none).await?;
                let choices: Vec<String> = b.items().iter().map(Js::string).collect();
                let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
                say(
                    "locator.selectOption",
                    self.page()?.select(&found.one, &choices).await,
                )?;
            }
            "radio" => {
                let found = self.find(a, b).await?;
                say("locator.click", self.page()?.click(&found.one).await)?;
            }
            "check" | "uncheck" => {
                let found = self.find(a, b).await?;
                let page = self.page()?;
                if method == "check" {
                    say("locator.check", page.check(&found.one).await)?;
                } else {
                    say("locator.uncheck", page.uncheck(&found.one).await)?;
                }
            }
            "attach" => {
                let found = self.find(a, &none).await?;
                let files = self.files(b)?;
                say(
                    "locator.setInputFiles",
                    self.page()?.set_input_files(&found.one, &files).await,
                )?;
            }
            "drag" => {
                let (from, to) = (self.find(a, &none).await?, self.find(b, &none).await?);
                say(
                    "locator.dragTo",
                    self.page()?.drag(&from.one, &to.one).await,
                )?;
            }
            "text" => {
                let found = self.find(a, &none).await?;
                return written(say(
                    "locator.textContent",
                    self.page()?.text_content(&found.one).await,
                )?);
            }
            "value" => return written(self.input(a).await?),
            "attribute" => {
                let value = self.attribute(a, text(b)?).await?;
                return value.map_or_else(|| Ok(Some("null".into())), written);
            }
            "screenshot" => {
                let file = self.picture_file(b)?;
                let full = a.or(&Js::Bool(true)).is_true();
                let shot = say("page.screenshot", self.page()?.still_screenshot(full).await)?;
                save(file, &shot)?;
            }
            "screenshotElement" => {
                let file = self.picture_file(b)?;
                let shot = self.page()?.screenshot_element(text(a)?).await;
                save(file, &say("locator.screenshot", shot)?)?;
            }
            _ => {
                return Err(Failure::Refused(format!(
                    "Unknown browser operation: {method}"
                )));
            }
        }
        Ok(None)
    }

    pub(super) async fn input(&self, selector: &Js) -> Answer<String> {
        let found = self.find(selector, &Js::Undefined).await?;
        say("locator.inputValue", self.page()?.value(&found.one).await)
    }

    pub(super) async fn attribute(&self, selector: &Js, name: &str) -> Answer<Option<String>> {
        let found = self.find(selector, &Js::Undefined).await?;
        say(
            "locator.getAttribute",
            self.page()?.attribute(&found.one, name).await,
        )
    }

    async fn wait_for_url(&self, wanted: &Js) -> Answer<()> {
        let wanted = text(wanted)?;
        let lacking = || Failure::Lacks(format!("the pattern of a URL {wanted}"));
        // Playwright writes the rest of an address around the stars as the browser does.
        let sample = wanted.replace('*', "x");
        let is_whole = wanted.starts_with('*')
            || Url::parse(&sample).is_ok_and(|url| {
                url.has_host() && (!wanted.contains('*') || url.as_str() == sample)
            });
        let pattern = matcher(wanted).filter(|_| is_whole).ok_or_else(lacking)?;
        let page = self.page()?;
        say(
            "page.waitForURL",
            page.wait_for_url(|url| pattern.is_match(url)).await,
        )
    }

    /// The options of a click that this engine has.
    pub(super) fn click_of(&self, options: &Js) -> Answer<Click> {
        let mut click = Click::default();
        for (name, value) in fields(options)? {
            let missing = || Failure::Lacks(format!("a click with {name}"));
            match name.as_str() {
                "button" => {
                    click.button = match value.text() {
                        Some("left") => Button::Left,
                        Some("right") => Button::Right,
                        Some("middle") => Button::Middle,
                        _ => return Err(missing()),
                    }
                }
                "clickCount" => {
                    click.count = match value {
                        Js::Number(1.0) => 1,
                        Js::Number(2.0) => 2,
                        Js::Number(3.0) => 3,
                        _ => return Err(missing()),
                    }
                }
                "force" => click.force = flag(value).ok_or_else(missing)?,
                "timeout" => self.page()?.set_timeout(milliseconds(value)?),
                "modifiers" => {
                    // They take the place of the ones that are held.
                    if self.page()?.holds_modifiers() {
                        return Err(missing());
                    }
                    for key in value.items() {
                        click.modifiers.push(match key.text() {
                            Some("Alt") => "Alt",
                            Some("Control") => "Control",
                            Some("Meta") => "Meta",
                            Some("Shift") => "Shift",
                            _ => return Err(missing()),
                        });
                    }
                }
                _ => return Err(missing()),
            }
        }
        Ok(click)
    }

    /// What `waitFor()` waits for, and whether two matches are an error.
    pub(super) fn presence(&self, options: &Js) -> Answer<(Presence, bool)> {
        let (mut state, mut strict) = (Presence::Visible, false);
        for (name, value) in fields(options)? {
            let missing = || Failure::Lacks(format!("a wait with {name}"));
            match (name.as_str(), value.text()) {
                ("state", Some("attached")) => state = Presence::Attached,
                ("state", Some("detached")) => state = Presence::Detached,
                ("state", Some("visible")) => state = Presence::Visible,
                ("state", Some("hidden")) => state = Presence::Hidden,
                ("timeout", _) => self.page()?.set_timeout(milliseconds(value)?),
                ("strict", _) => strict = flag(value).ok_or_else(missing)?,
                _ => return Err(missing()),
            }
        }
        Ok((state, strict))
    }

    /// A relative path is one of the PHP process.
    pub(super) fn files(&self, given: &Js) -> Answer<Vec<PathBuf>> {
        (given.items().iter())
            .map(|file| match file.text() {
                Some(path) => {
                    let path = self.place.cwd.join(path);
                    if path.exists() {
                        return Ok(path);
                    }
                    failed(format!(
                        "ENOENT: no such file or directory, stat '{}'",
                        path.display()
                    ))
                }
                None => lacks("a file that isn't a path"),
            })
            .collect()
    }

    /// `PEST_SCREENSHOTS_DIR` keeps the captures. Without it they are taken and left out.
    fn picture_file(&self, name: &Js) -> Answer<Option<PathBuf>> {
        let directory = self.place.env.get("PEST_SCREENSHOTS_DIR");
        let Some(directory) = directory.filter(|directory| !directory.is_empty()) else {
            return Ok(None);
        };
        let file = name.or(&Js::Text("screenshot".into())).string();
        let is_png = file.len() >= 4
            && file.is_char_boundary(file.len() - 4)
            && file[file.len() - 4..].eq_ignore_ascii_case(".png");
        let file = if is_png {
            &file[..file.len() - 4]
        } else {
            &file
        };
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "_-".contains(letter);
        if !file.starts_with(is_plain)
            || !file.chars().all(|one| is_plain(one) || ". ".contains(one))
        {
            return Err(Failure::Refused("Expected a plain screenshot name".into()));
        }
        Ok(Some(
            self.place.cwd.join(directory).join(format!("{file}.png")),
        ))
    }

    /// The first of these files that is there, on the paths of the PHP process.
    pub(super) fn axe(&self) -> Option<PathBuf> {
        const PLUGIN: &str = "vendor/pestphp/pest-plugin-browser/resources/js/axe.min.js";
        let variable = |name: &str| self.place.env.get(name).filter(|value| !value.is_empty());
        let given = variable("PEST_BROWSER_AXE_PATH").map(PathBuf::from);
        let root = self.place.env.get("UNIT_LARAVEL_ROOT");
        let root = Path::new(root.map_or(".", String::as_str)).join(PLUGIN);
        [given, Some(PLUGIN.into()), Some(root)]
            .into_iter()
            .flatten()
            .map(|file| self.place.cwd.join(file))
            .find(|file| file.exists())
    }
}

fn save(file: Option<PathBuf>, shot: &[u8]) -> Answer<()> {
    let Some(file) = file else {
        return Ok(());
    };
    let written = (file.parent())
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, shot));
    written.or_else(|error| failed(format!("{}: {error}", file.display())))
}

/// The seconds that are left.
fn left(end: Instant) -> f64 {
    end.saturating_duration_since(Instant::now()).as_secs_f64()
}

async fn pause(seconds: f64) {
    // JavaScript takes what is no number for no time.
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    sleep(Duration::from_secs_f64(seconds)).await;
}

/// A step of Playwright's name, with the failure in its words where a test could look for them.
pub(super) fn say<T>(name: &str, result: Result<T, Error>) -> Answer<T> {
    result.map_err(|error| match error {
        // Not valid, or something that this engine doesn't read: only Playwright can say which.
        Error::Selector(message) => Failure::Lacks(message),
        // Playwright goes on after both, with an empty field.
        Error::Element(message)
            if message.contains("Malformed value")
                || message.contains("Not an input[type=file]") =>
        {
            Failure::Lacks(format!("what Playwright does here ({message})"))
        }
        Error::Timeout(message) => Failure::Failed(format!("{name}: Timeout exceeded.\n{message}")),
        Error::Navigation(message) => Failure::Failed(format!("{name}: {message}")),
        error => Failure::Failed(format!("{name}: Error: {error}")),
    })
}

pub(super) fn arg(args: &[Js], at: usize) -> &Js {
    args.get(at).unwrap_or(&Js::Undefined)
}

pub(super) fn text(value: &Js) -> Answer<&str> {
    match value.text() {
        Some(text) => Ok(text),
        None => failed(format!("Expected a text and not {}", value.string())),
    }
}

pub(super) fn written(text: impl AsRef<str>) -> Answer {
    Ok(Some(super::value::quoted(text.as_ref())))
}

/// The options that a test gives by name. PHP writes none of them as an empty list.
pub(super) fn fields(options: &Js) -> Answer<&[(String, Js)]> {
    match options {
        Js::Map(fields) => Ok(fields),
        Js::Undefined | Js::Null => Ok(&[]),
        Js::List(items) if items.is_empty() => Ok(&[]),
        _ => lacks("options without a name"),
    }
}

fn field<'a>(options: &'a Js, name: &str) -> Option<&'a Js> {
    match options {
        Js::Map(fields) => (fields.iter())
            .find(|(known, _)| known == name)
            .map(|(_, value)| value),
        _ => None,
    }
}

pub(super) const fn flag(value: &Js) -> Option<bool> {
    match value {
        Js::Bool(value) => Some(*value),
        _ => None,
    }
}

fn positive(value: &Js) -> Option<f64> {
    match value {
        Js::Number(value) if *value > 0.0 => Some(*value),
        _ => None,
    }
}

fn pixels(value: &Js) -> Option<u32> {
    positive(value)
        .filter(|value| value.fract() == 0.0 && *value < 100_000.0)
        .map(|value| value as u32)
}

pub(super) fn milliseconds(value: &Js) -> Answer<Duration> {
    match value {
        Js::Number(value) if *value > 0.0 && value.is_finite() => {
            Ok(Duration::from_secs_f64(value / 1000.0))
        }
        Js::Number(0.0) => Ok(Duration::from_secs_f64(FOREVER / 1000.0)),
        _ => lacks("a limit that is no time"),
    }
}

fn load_state(state: &Js, name: &str) -> Answer<Ready> {
    Ok(match state {
        Js::Undefined => Ready::Load,
        state => match state.text() {
            Some("load") => Ready::Load,
            Some("domcontentloaded") => Ready::DomContentLoaded,
            Some("networkidle") => Ready::NetworkIdle,
            Some("commit") => Ready::Commit,
            _ => {
                return failed(format!(
                    "{name}: expected one of (load|domcontentloaded|networkidle|commit)"
                ));
            }
        },
    })
}

/// A text between quotes in a selector.
pub(super) fn in_quotes(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// What Playwright's `getByText()` writes.
pub(super) fn by_text(text: &str, exact: bool) -> String {
    let kind = if exact { 's' } else { 'i' };
    format!("internal:text={}{kind}", super::value::quoted(text))
}

fn is_explicit(selector: &str) -> bool {
    if selector.starts_with(['#', '.', '[']) || selector.starts_with("internal:") {
        return true;
    }
    if selector.ends_with("[]") {
        return false;
    }
    let is_name = |letter: char| letter.is_ascii_alphabetic() || letter == '_' || letter == '-';
    let has_class = (selector.split('.').skip(1)).any(|rest| rest.starts_with(is_name));
    selector.contains([
        '[', ']', '#', '>', '+', '~', ':', '*', '|', '^', ',', '=', '(', ')',
    ]) || has_class
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selector_or_a_name() {
        for selector in [
            "#a",
            ".a",
            "[a]",
            "internal:text=\"a\"s",
            "p > b",
            "a:hover",
            "li.item",
            "x=1",
            "Save (2)",
        ] {
            assert!(is_explicit(selector), "{selector}");
        }
        for name in [
            "Save",
            "email",
            "items[]",
            "@id",
            "v1.2",
            "Done.",
            "Hi there. 5",
        ] {
            assert!(!is_explicit(name), "{name}");
        }
    }
}
