// The facades and the methods of Laravel's test case that the steps use besides those of steps.rs: who is signed in
// after a request, the session, what a response has, the exceptions that the application reported, the embeddings of
// laravel/ai and the queries that the test waits for. Compiled inside backend.rs, as models.rs.

use std::sync::Mutex;

use super::answers::*;
use super::steps::failed;

const SESSION: &str = "Illuminate\\Session\\Store";
const BROKER: &str = "Illuminate\\Auth\\Passwords\\PasswordBroker";
const TOKENS: &str = "Illuminate\\Auth\\Passwords\\DatabaseTokenRepository";
const DISPATCHER: &str = "Illuminate\\Events\\Dispatcher";
pub const CONNECTION: &str = "Illuminate\\Database\\Connection";
const QUEUE_FAKE: &str = "Illuminate\\Support\\Testing\\Fakes\\QueueFake";
const COOKIE: &str = "Symfony\\Component\\HttpFoundation\\Cookie";
const GATEWAY: &str = "Laravel\\Ai\\Gateway\\FakeEmbeddingGateway";
const FAILED_CONNECTION: &str = "a connection that fails";
pub const HTTP_FACTORY: &str = "Illuminate\\Http\\Client\\Factory";
const MAILER: &str = "Illuminate\\Mail\\Mailer";
const PROMPT: &str = "Laravel\\Ai\\Prompts\\EmbeddingsPrompt";

/// What a case holds of the session that the application gave it, and of these fakes.
#[derive(Default)]
pub struct Held {
    /// The user of the session, whom PHP finds again once the guards forget theirs.
    pub user: Option<Value>,
    /// Why nobody can tell who is signed in: a session that only the application reads.
    pub untold: Option<String>,
    /// The values of the session, as the last request left them.
    session: Vec<(Value, Value)>,
    /// `$this->withSession()`, until the application opens a session.
    given: Vec<(Value, Value)>,
    /// The cookies of the session that signs in: PHP's test keeps the session itself from one request to the next.
    jar: Vec<(String, String)>,
    /// `$this->withCookie()` and `$this->withUnencryptedCookie()`, as they are sent.
    cookies: Vec<(String, String)>,
    credentials: bool,
    embeddings: Option<Embeddings>,
    /// The client answers the requests for embeddings.
    embeds: bool,
    /// Event::fake() keeps the broadcasts, which the client answers.
    broadcasts: bool,
    /// The requests that no fake answers go to the network, as before the client had a fake.
    strays: bool,
    /// The addresses whose requests a client of Guzzle answers, as `Http::fake()` would write them.
    guzzle: Vec<String>,
    exceptions: bool,
}

fn held<T>(read: impl FnOnce(&mut Held) -> T) -> T {
    STATE.with_borrow_mut(|state| read(&mut state.held))
}

/// The value under a key, or under the keys that its dots separate.
fn at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    value.plain_entry(&text(path)).or_else(|| path.split('.').try_fold(value, |value, part| value.plain_entry(&part.parse().map_or_else(|_| text(part), Int))))
}

// --- What signs, and what PHP serializes --------------------------------------------------

// --- The session --------------------------------------------------------------------------

/// A cookie as a response sets it: its name, its value as it is sent, and its attributes in lower case.
struct SetCookie {
    name: String,
    raw: String,
    attributes: Vec<(String, String)>,
}

impl SetCookie {
    fn read(line: &[u8]) -> Option<Self> {
        let line = String::from_utf8_lossy(line);
        let mut parts = line.split(';');
        let (name, raw) = parts.next()?.split_once('=')?;
        let attributes = parts.map(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            (name.trim().to_ascii_lowercase(), value.trim().to_owned())
        });
        Some(Self { name: name.trim().to_owned(), raw: raw.trim().to_owned(), attributes: attributes.collect() })
    }

    /// What Laravel's EncryptCookies had to encrypt, without the prefix of its name.
    fn decrypted(&self) -> Option<String> {
        let plain = decrypt_string(&url_decode(&self.raw)).ok()?;
        plain.strip_prefix(&cookie_prefix(&self.name).ok()?).map(str::to_owned)
    }

    fn has(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str())
    }
}

fn cookies_of<'a>(headers: impl Iterator<Item = (&'a [u8], &'a [u8])>) -> Vec<SetCookie> {
    headers.filter(|(name, _)| name.eq_ignore_ascii_case(b"set-cookie")).filter_map(|(_, line)| SetCookie::read(line)).collect()
}

fn is_session_id(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Whether the test put a value in the session.
pub fn session_has(key: &str) -> bool {
    held(|held| held.session.iter().any(|(name, _)| *name == text(key)))
}

/// The name that the guard of Laravel's sessions gives its user in them.
pub fn login_key(guard: &str) -> String {
    format!("login_{guard}_{}", hex(&sha1(b"Illuminate\\Auth\\SessionGuard")))
}

/// The user of the default provider with this key, as the guard finds it.
fn user(key: &Value) -> Result<Value> {
    let model = info(crate::factories::AUTH_MODEL)?;
    let every = data::query_method(&query_new(text(model.class), model.table), "withoutGlobalScopes", &[])?;
    data::query_method(&every, "find", std::slice::from_ref(key))
}

fn signs_in(key: &Value) -> Result<()> {
    let found = user(key)?;
    if found == Null {
        return signs_out();
    }
    let same = STATE.with_borrow(|state| state.actor.as_ref().map(|(actor, _)| self::key(actor)));
    // Whoever acts already keeps its token.
    if same.transpose()?.as_ref() != Some(key) {
        acting_as(found.clone(), list!["*"], &Null)?;
    }
    held(|held| (held.user, held.untold) = (Some(found), None));
    Ok(())
}

fn signs_out() -> Result<()> {
    STATE.with_borrow_mut(|state| {
        leave_token(state);
        (state.actor, state.held.user, state.held.untold) = (None, None, None);
    });
    Ok(())
}

/// Who is signed in once the application answered. PHP's test asks its own guard, which the request signed in or
/// out; here the session that the response sets says it. `native`: the session of laravel-rust, when the route has one.
pub fn answered(headers: &[(Value, Value)], native: Option<&serde_json::Value>, has_native: bool, own_token: bool) -> Result<()> {
    let known = |user: Option<Value>, sent: bool| -> Result<()> {
        match user {
            Some(key) => signs_in(&key),
            // A session without a user, of a request that carried none: whoever acts by a token still does.
            None if sent || STATE.with_borrow(|state| state.actor.is_none()) => signs_out(),
            None => Ok(()),
        }
    };
    let sent = held(|held| held.user.is_some() && !held.jar.is_empty());
    let set = cookies_of(headers.iter().filter_map(|(name, value)| match (name, value) {
        (Text(name), Text(value)) => Some((name.as_slice(), value.as_slice())),
        _ => None,
    }));
    let opened: Vec<(&SetCookie, String)> = set.iter().filter_map(|cookie| Some((cookie, cookie.decrypted()?))).collect();
    // Laravel's `cookie` driver keeps the session in a cookie named by its id.
    for (cookie, plain) in &opened {
        if !is_session_id(&cookie.name) {
            continue;
        }
        let Some(value) = parse_json(plain.as_bytes()) else { continue };
        let Some(Text(content)) = value.plain_entry(&text("data")).cloned() else { continue };
        let Some(Array(values)) = unserialize(&content).or_else(|| parse_json(&content)) else {
            held(|held| held.untold = Some("a session with objects of PHP".into()));
            return Ok(());
        };
        let key = login_key("web");
        let user = values.iter().find(|(name, _)| *name == text(&key)).map(|(_, id)| id.clone());
        // One with only what every session has says nothing to the next request; a second step waits in one without a user.
        let tells = user.is_some() || values.iter().any(|(name, _)| !["_token", "_flash", "_previous"].iter().any(|own| *name == text(own)));
        held(|held| {
            held.session = values;
            held.given.clear();
            held.jar = opened.iter().filter(|(other, id)| tells && (other.name == cookie.name || *id == cookie.name)).map(|(cookie, _)| (cookie.name.clone(), cookie.raw.clone())).collect();
        });
        return known(user, sent);
    }
    if has_native {
        let id = native.and_then(|stored| stored.get("id")).map(|id| parse_json(id.to_string().as_bytes()).ok_or("the key of a user")).transpose()?;
        return known(id, sent);
    }
    if opened.iter().any(|(_, plain)| is_session_id(plain)) {
        held(|held| held.untold = Some("its session is in a store that only the application reads".into()));
    } else if own_token && STATE.with_borrow(|state| state.actor.is_none()) {
        held(|held| held.untold = Some("the request had its own token".into()));
    }
    Ok(())
}

/// The `Cookie` header of the next request: those of the session, and those of the test, which PHP adds to a JSON
/// request only after `$this->withCredentials()`.
pub fn cookie_header(json: bool) -> Option<String> {
    let pairs: Vec<String> = held(|held| {
        let own = held.cookies.iter().filter(|_| !json || held.credentials);
        held.jar.iter().chain(own).map(|(name, value)| format!("{name}={value}")).collect()
    });
    (!pairs.is_empty()).then(|| pairs.join("; "))
}

/// Why `auth()` can't be answered, or nothing.
pub fn untold(name: &str) -> Result<()> {
    match held(|held| held.untold.clone()) {
        Some(why) => Err(format!("needs PHP (auth()->{name}() after the application signed someone in or out: {why})").into()),
        None => Ok(()),
    }
}

/// `auth()->forgetGuards()`: the next one asks the session again.
pub fn forget_guards() -> Result<()> {
    let user = held(|held| held.user.clone());
    STATE.with_borrow_mut(|state| {
        leave_token(state);
        state.actor = None;
    });
    match user {
        // The application has that session, and it says whether the user is still in: the requests go without a token.
        Some(_) if held(|held| !held.jar.is_empty()) => Ok(()),
        Some(user) => signs_in(&key(&user)?),
        None => Ok(()),
    }
}

/// Whom the guard finds in the session that the test keeps, when it has forgotten its user.
pub fn remembered() -> Result<Option<Value>> {
    match held(|held| held.user.clone().filter(|_| !held.jar.is_empty())) {
        Some(user) => self::user(&key(&user)?).map(Some),
        None => Ok(None),
    }
}

/// The cookie of the session with the values that the test leaves in it, for a `cookie` driver.
fn seal_session() -> Result<()> {
    let (jar, values) = held(|held| (held.jar.clone(), held.session.clone()));
    let mut sealed = Vec::new();
    for (name, raw) in jar {
        let prefix = cookie_prefix(&name)?;
        let plain = decrypt_string(&url_decode(&raw))?;
        let stored = plain.strip_prefix(&prefix).and_then(|plain| parse_json(plain.as_bytes())).filter(|_| is_session_id(&name));
        let Some(Array(mut stored)) = stored else {
            sealed.push((name, raw));
            continue;
        };
        let old = stored.iter_mut().find(|(key, _)| *key == text("data")).ok_or("the data of a session")?;
        old.1 = if matches!(&old.1, Text(data) if data.starts_with(b"{")) {
            text(&json_text(&Array(values.clone()))?)
        } else {
            Text(serialize(&Array(values.clone()))?)
        };
        let json = json_text(&Array(stored))?;
        sealed.push((name, url_encode(&encrypt_string(&format!("{prefix}{json}"))?, false)));
    }
    held(|held| held.jar = sealed);
    Ok(())
}

pub fn log_out() -> Result<()> {
    held(|held| {
        held.jar.clear();
        let key = text(&login_key("web"));
        held.session.retain(|(name, _)| *name != key);
    });
    signs_out()
}

/// What `$this->withSession()` put in a session that no answer of the application has opened yet.
pub fn unopened_session() -> Vec<(Value, Value)> {
    held(|held| held.given.clone())
}

fn session(name: &str, args: &[Value]) -> Result<Value> {
    if let ("get" | "has" | "exists" | "missing" | "pull" | "all" | "token", Some(why)) = (name, held(|held| held.untold.clone())) {
        return Err(format!("needs PHP (session()->{name}(): {why})").into());
    }
    let values = || Array(held(|held| held.session.clone()));
    Ok(match (name, args) {
        ("get" | "pull", [wanted, rest @ ..]) if rest.len() <= 1 => {
            let found = at(&values(), &string(wanted)?).cloned();
            if name == "pull" {
                session("forget", std::slice::from_ref(wanted))?;
            }
            match (found, rest.first()) {
                (Some(found), _) => found,
                (None, Some(default @ Callback(_))) => invoke(default, Vec::new())?,
                (None, default) => default.cloned().unwrap_or(Null),
            }
        }
        ("has" | "exists" | "missing", [wanted]) => {
            let found = wrapped(wanted).iter().map(|key| Ok(at(&values(), &string(key)?).is_some_and(|value| name != "has" || *value != Null))).collect::<Result<Vec<_>>>()?;
            Bool(found.iter().all(|found| *found) == (name != "missing"))
        }
        ("all", []) => values(),
        ("token", []) => at(&values(), "_token").cloned().unwrap_or(Null),
        ("put", [wanted, value]) => {
            let wanted = string(wanted)?;
            if wanted.contains('.') {
                return Err("needs PHP (session()->put() inside of a value)".into());
            }
            held(|held| {
                held.session.retain(|(name, _)| *name != text(&wanted));
                held.session.push((text(&wanted), value.clone()));
            });
            seal_session()?;
            // The key that a sign-in writes: the guard finds that user.
            if wanted == login_key("web") {
                signs_in(value)?;
            }
            Null
        }
        ("forget", [wanted]) => {
            let wanted = wrapped(wanted).iter().map(string).collect::<Result<Vec<_>>>()?;
            if wanted.iter().any(|key| key.contains('.')) {
                return Err("needs PHP (session()->forget() inside of a value)".into());
            }
            held(|held| held.session.retain(|(name, _)| !wanted.iter().any(|key| *name == text(key))));
            seal_session()?;
            Null
        }
        ("flush" | "invalidate", []) => {
            held(|held| (held.session, held.given, held.jar, held.user) = (Vec::new(), Vec::new(), Vec::new(), None));
            Null
        }
        _ => return Err(format!("needs PHP (session()->{name}())").into()),
    })
}

/// The methods of `$this` that this file answers.
fn test_case(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let cookie = |name: &str, value: &Value, encrypted: bool| -> Result<()> {
        let value = string(value)?;
        let value = if encrypted { url_encode(&encrypt_string(&format!("{}{value}", cookie_prefix(name)?))?, false) } else { value };
        held(|held| {
            held.cookies.retain(|(own, _)| own != name);
            held.cookies.push((name.to_owned(), value));
        });
        Ok(())
    };
    match (name, args) {
        // The guards keep the user that they found: only a new one asks the session.
        ("flushSession", []) => {
            session("flush", &[])?;
        }
        ("withSession", [Array(values)]) => {
            for (key, value) in values {
                session("put", &[key.clone(), value.clone()])?;
                held(|held| {
                    held.given.retain(|(name, _)| name != key);
                    held.given.push((key.clone(), value.clone()));
                });
            }
        }
        ("withCredentials", []) => held(|held| held.credentials = true),
        ("withCookie" | "withUnencryptedCookie", [key, value]) => cookie(&string(key)?, value, name == "withCookie")?,
        ("withCookies" | "withUnencryptedCookies", [Array(values)]) => {
            for (key, value) in values {
                cookie(&string(key)?, value, name == "withCookies")?;
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(target.clone()))
}

// --- What a response has --------------------------------------------------------------------

/// `Response::isRedirect()`.
fn is_redirect(status: i64) -> bool {
    matches!(status, 201 | 301 | 302 | 303 | 307 | 308)
}

/// `app('url')->to()` of an address of the application.
fn absolute(address: &str) -> String {
    if ["#", "//", "http://", "https://", "mailto:", "tel:", "sms:"].iter().any(|start| address.starts_with(start)) {
        return address.to_owned();
    }
    let origin = crate::browser_data::origin();
    let (path, query) = address.split_at(address.find('?').unwrap_or(address.len()));
    format!("{}/{}{query}", origin.trim_end_matches('/'), path.trim_matches('/')).trim_end_matches('/').to_owned()
}

fn response(target: &Value, response: &Response, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let this = || Ok(Some(target.clone()));
    let body = || String::from_utf8_lossy(response.body.as_deref().unwrap_or_default()).into_owned();
    let shown_body = || format!("The response was {} with the body:\n{}", response.status, body().chars().take(2000).collect::<String>());
    let texts = |values: &Value, escape: bool| -> Result<Vec<String>> {
        wrapped(values).into_iter().map(|value| if escape && !matches!(value, Object(_)) { Ok(escaped(text(&string(&value)?))) } else { string(&value) }).collect()
    };
    let escapes = |rest: &[Value]| rest.first().is_none_or(Value::truthy);
    let holds = |holds: bool, why: String| if holds { this() } else { failed(format!("{why}\n{}", shown_body())) };
    let redirects = |uri: &Value| -> Result<Option<Value>> {
        let (wanted, actual) = (absolute(&string(uri)?), absolute(&response.header("location").unwrap_or_default()));
        holds(wanted == actual, format!("expected the location {wanted}, it is {actual}"))
    };
    if name.contains("Cookie") && matches!(target, Object(id) if STATE.with_borrow(|state| state.without_cookies.contains(id))) {
        return Err(format!("needs PHP (->{name}() of a route of the test inside the session, whose cookies only PHP sends)").into());
    }
    let set = || cookies_of(response.headers.iter().map(|(name, value)| (name.as_slice(), value.as_slice())));
    match (name, args) {
        ("isRedirect", []) => Ok(Some(Bool(is_redirect(response.status)))),
        ("assertHeader", [header, rest @ ..]) if rest.len() <= 1 => {
            let header = string(header)?;
            let Some(actual) = response.header(&header) else { return failed(format!("Header [{header}] not present on response.\n{}", shown_body())) };
            match rest.first() {
                Some(wanted) if *wanted != Null => {
                    let wanted = string(wanted)?;
                    holds(wanted.to_lowercase() == actual.to_lowercase(), format!("Header [{header}] was found, but value [{actual}] does not match [{wanted}]."))
                }
                _ => this(),
            }
        }
        ("assertHeaderMissing", [header]) => holds(response.header(&string(header)?).is_none(), format!("Unexpected header [{}] is present on response.", string(header)?)),
        ("assertHeaderContains", [header, part]) => {
            let actual = response.header(&string(header)?);
            holds(actual.as_ref().is_some_and(|actual| string(part).is_ok_and(|part| !part.is_empty() && actual.contains(&part))), format!("Header [{}] is {actual:?}", string(header)?))
        }
        ("assertSee" | "assertDontSee", [values, rest @ ..]) if rest.len() <= 1 => {
            let page = body();
            for part in texts(values, escapes(rest))? {
                if page.contains(&part) != (name == "assertSee") {
                    return failed(format!("{name}({part:?})\n{}", shown_body()));
                }
            }
            this()
        }
        ("assertSeeText" | "assertDontSeeText", [values, rest @ ..]) if rest.len() <= 1 => {
            let page = text_of_html(&body())?;
            for part in texts(values, escapes(rest))? {
                let part = text_of_html(&part)?;
                if !part.is_empty() && page.contains(&part) != (name == "assertSeeText") {
                    return failed(format!("{name}({part:?})\n{}", shown_body()));
                }
            }
            this()
        }
        ("assertSeeInOrder" | "assertSeeTextInOrder", [values, rest @ ..]) if rest.len() <= 1 => {
            // assertSeeInOrder() looks at the page as it is, with its tags.
            let read = |html: &str| if name == "assertSeeInOrder" { super::answers::entities_decoded(html) } else { text_of_html(html) };
            let page = read(&body())?;
            let mut at = 0;
            // PHP goes past what is empty() there.
            for part in texts(values, escapes(rest))?.into_iter().filter(|part| !matches!(part.as_str(), "" | "0")) {
                let part = read(&part)?;
                match page[at..].find(&part) {
                    Some(found) => at += found + part.len(),
                    None => return failed(format!("{name}({part:?})\n{}", shown_body())),
                }
            }
            this()
        }
        ("assertContent", [wanted]) => holds(Text(response.body.clone().unwrap_or_default()) == *wanted, "the content is another".into()),
        ("assertRedirect", rest) if rest.len() <= 1 => {
            if !is_redirect(response.status) {
                return failed(format!("Expected response status code [201, 301, 302, 303, 307, 308] but received {}.\n{}", response.status, shown_body()));
            }
            match rest.first() {
                Some(uri) if *uri != Null => redirects(uri),
                _ => this(),
            }
        }
        ("assertLocation", [uri]) => redirects(uri),
        ("assertRedirectContains", [part]) => {
            if !is_redirect(response.status) {
                return failed(format!("Expected response status code [201, 301, 302, 303, 307, 308] but received {}.\n{}", response.status, shown_body()));
            }
            let (part, location) = (string(part)?, response.header("location").unwrap_or_default());
            // Str::contains() of nothing is false.
            holds(!part.is_empty() && location.contains(&part), format!("Redirect location [{location}] does not contain [{part}]."))
        }
        ("assertJsonFragment", [Array(wanted)]) => {
            let missing = fragments(response.json(), wanted)?.into_iter().find(|(_, found)| !found);
            holds(missing.is_none(), format!("Unable to find JSON fragment: {}", missing.map_or(String::new(), |(needle, _)| needle)))
        }
        ("assertJsonMissing", [Array(unwanted), rest @ ..]) if rest.len() <= 1 => {
            let found = fragments(response.json(), unwanted)?;
            let has = if rest.first().is_some_and(Value::truthy) { found.iter().all(|(_, found)| *found) } else { found.iter().any(|(_, found)| *found) };
            holds(!has, format!("Found unexpected JSON fragment: {}", shown(&Array(unwanted.clone()))))
        }
        ("assertJsonMissingExact", [unwanted]) => self::response(target, response, "assertJsonMissing", &[unwanted.clone(), Bool(true)]),
        ("assertJsonMissingValidationErrors" | "assertValid", rest) if rest.len() <= 3 => {
            let place = if name == "assertValid" { 2 } else { 1 };
            if name == "assertValid" && response.header("content-type").as_deref() != Some("application/json") {
                return Err("needs PHP (->assertValid() of a response whose errors are in its session)".into());
            }
            if response.body.as_deref().is_some_and(<[u8]>::is_empty) {
                return this();
            }
            let under = rest.get(place).map(string).transpose()?.unwrap_or_else(|| "errors".to_owned());
            let errors = at(response.json(), &under).cloned();
            let errors = match errors {
                Some(Array(errors)) => errors,
                _ => return this(),
            };
            match rest.first().filter(|keys| **keys != Null) {
                None => holds(errors.is_empty(), "Response has unexpected validation errors".into()),
                Some(keys) => {
                    for key in wrapped(keys) {
                        if errors.iter().any(|(name, value)| *name == key && *value != Null) {
                            return failed(format!("Found unexpected validation error for key: '{}'\n{}", string(&key)?, shown_body()));
                        }
                    }
                    this()
                }
            }
        }
        ("assertJsonValidationErrorFor", [key, rest @ ..]) if rest.len() <= 1 => {
            let under = rest.first().map(string).transpose()?.unwrap_or_else(|| "errors".to_owned());
            let errors = at(response.json(), &under).cloned().unwrap_or(Null);
            let wanted = super::rust_backend::function("array_key_exists", vec![key.clone(), Array(super::rust_backend::array_items(errors))])?;
            holds(wanted.truthy(), format!("Failed to find a validation error in the response for key: '{}'\n{}", string(key)?, shown_body()))
        }
        // The errors of a page are in its session, which the test doesn't have.
        ("assertInvalid" | "assertOnlyInvalid", _) if response.header("content-type").as_deref() != Some("application/json") => Err(format!("needs PHP (->{name}() of a response whose errors are in its session)").into()),
        ("assertInvalid", [errors, rest @ ..]) if rest.len() <= 2 => {
            let mut given = vec![errors.clone()];
            given.extend(rest.get(1).cloned());
            super::rust_backend::method(target, &Expr::Variable("response".into()), "assertJsonValidationErrors", given).map(Some)
        }
        ("assertOnlyInvalid" | "assertOnlyJsonValidationErrors", [errors]) => {
            super::rust_backend::method(target, &Expr::Variable("response".into()), "assertJsonValidationErrors", vec![errors.clone()])?;
            let wanted: Vec<Value> = match errors {
                Array(items) => items.iter().map(|(key, value)| if matches!(key, Int(_)) { value.clone() } else { key.clone() }).collect(),
                other => vec![other.clone()],
            };
            let other: Vec<String> = array_items(descend(response.json(), "errors")).iter().filter(|(key, _)| !wanted.contains(key)).map(|(key, _)| shown(key)).collect();
            holds(other.is_empty(), format!("Response has unexpected validation errors: {}", other.join(", ")))
        }
        ("assertDownload", rest) if rest.len() <= 1 => {
            let disposition = response.header("content-disposition").unwrap_or_default();
            let mut parts = disposition.split(';');
            let kind = parts.next().unwrap_or_default().trim();
            if kind != "attachment" {
                return failed(format!("Response does not offer a file download. Disposition [{kind}] found in header, [attachment] expected.\n{}", shown_body()));
            }
            let Some(wanted) = rest.first().filter(|wanted| **wanted != Null) else { return this() };
            let wanted = string(wanted)?;
            let (key, value) = parts.next().map(|part| part.split_once('=').unwrap_or((part, ""))).unwrap_or_default();
            let value = value.split('=').next().unwrap_or_default().trim_matches([' ', '"', '\'']);
            holds(key.trim() == "filename" && value == wanted, format!("Expected file [{wanted}] is not present in Content-Disposition header: {disposition}"))
        }
        ("assertCookieMissing", [cookie]) => {
            let cookie = string(cookie)?;
            holds(!set().iter().any(|own| own.name == cookie), format!("Cookie [{cookie}] is present on response."))
        }
        ("getCookie", [cookie, rest @ ..]) if rest.len() <= 1 => {
            let wanted = string(cookie)?;
            let Some(cookie) = set().into_iter().find(|own| own.name == wanted) else { return Ok(Some(Null)) };
            let value = if escapes(rest) { cookie.decrypted().ok_or_else(|| format!("needs PHP (the cookie {wanted}, which the key of the PHP tests doesn't open)"))? } else { url_decode(&cookie.raw) };
            let word = |name: &str| cookie.has(name).map_or(Null, text);
            Ok(Some(object(
                COOKIE,
                vec![
                    ("getName()".into(), text(&cookie.name)),
                    ("getValue()".into(), text(&value)),
                    ("getPath()".into(), word("path")),
                    ("getDomain()".into(), word("domain")),
                    ("isSecure()".into(), Bool(cookie.has("secure").is_some())),
                    ("isHttpOnly()".into(), Bool(cookie.has("httponly").is_some())),
                    ("getSameSite()".into(), cookie.has("samesite").map_or(Null, |value| text(&value.to_ascii_lowercase()))),
                ],
            )))
        }
        _ => Ok(None),
    }
}

// --- What the application reported ------------------------------------------------------------

type Reported = std::sync::Arc<Mutex<Vec<(String, String)>>>;

thread_local! {
    /// The errors that the application of this case reported: the type and the message.
    static REPORTED: Reported = Reported::default();
}

/// The reporter of a case's application, which its errors go through beside those of its own.
pub fn reporter() -> impl Fn(&laravel::Error) + Send + Sync + 'static {
    let reported = REPORTED.with(Clone::clone);
    locked(&reported).clear();
    move |error| locked(&reported).push((error.type_name().to_owned(), error.to_string()))
}

/// How many errors the application of this case has reported.
pub fn reported_count() -> usize {
    REPORTED.with(|reported| locked(reported).len())
}

/// The messages of those that it reported after so many.
pub fn reported_after(count: usize) -> Vec<String> {
    REPORTED.with(|reported| locked(reported).iter().skip(count).map(|(_, message)| message.clone()).collect())
}

fn reported(name: &str, args: &[Value]) -> Result<Value> {
    if name == "fake" {
        held(|held| held.exceptions = true);
        app()?;
        crate::browser_data::quiet_reports();
        REPORTED.with(|reported| locked(reported).clear());
        return if args.iter().all(|classes| wrapped(classes).is_empty()) { Ok(Null) } else { Err("needs PHP (Exceptions::fake() of some exceptions)".into()) };
    }
    if !held(|held| held.exceptions) {
        return Err(format!("needs PHP (Exceptions::{name}() without Exceptions::fake())").into());
    }
    let all = REPORTED.with(|reported| locked(reported).clone());
    let list = || all.iter().map(|(kind, message)| format!("{kind}: {message}")).collect::<Vec<_>>().join("; ");
    match (name, args) {
        ("assertNothingReported", []) => if all.is_empty() { Ok(Null) } else { failed(format!("The following exceptions were reported: {}.", list())) },
        ("assertReportedCount", [count]) => if Int(all.len() as i64) == *count { Ok(Null) } else { failed(format!("The total number of exceptions reported was {} instead of {}.", all.len(), shown(count))) },
        ("assertReported" | "assertNotReported", [wanted]) => {
            let class = match wanted {
                Callback(id) => first_type(*id).filter(|kind| !kind.is_empty()).ok_or("needs PHP (the exception that a function takes)")?,
                class => string(class)?,
            };
            let (mut found, mut unclear) = (false, None);
            for (kind, message) in &all {
                // What the test itself threw into the application has the classes that it has in PHP.
                let is = match super::classes_thrown(message) {
                    Some(classes) => Some(array_items(classes).iter().any(|(_, own)| string(own).is_ok_and(|own| own.trim_start_matches('\\') == class.trim_start_matches('\\')))),
                    None => is_exception(kind, &class),
                };
                if is == Some(false) {
                    continue;
                }
                let passes = match wanted {
                    Callback(_) => invoke(wanted, vec![object(&class, vec![("getMessage()".into(), text(message))])])? == Bool(true),
                    _ => true,
                };
                match is {
                    // PHP's plain exceptions are what Rust has no type for: the message tells them apart.
                    None if passes && matches!(wanted, Callback(_)) && matches!(short(&class), "RuntimeException" | "Exception") => found = true,
                    None if passes => unclear = Some(format!("{kind} ({message})")),
                    _ => found |= passes,
                }
            }
            match (found, unclear) {
                (false, Some(kind)) => Err(format!("needs PHP (Exceptions::{name}(): the application in Rust reported a {kind}, and no name says whether PHP throws a {} there)", short(&class)).into()),
                (found, _) if found == (name == "assertReported") => Ok(Null),
                _ => failed(format!("The expected [{class}] exception was {}reported. Reported: {}", if found { "" } else { "not " }, list())),
            }
        }
        _ => Err(format!("needs PHP (Exceptions::{name}())").into()),
    }
}

// --- The embeddings of laravel/ai ----------------------------------------------------------------

/// `Embeddings::fake()`. PHP's gateway answers before any request; the application in Rust asks the provider by HTTP,
/// so its client answers here with what the gateway would give.
#[derive(Clone, Default)]
struct Embeddings {
    /// A function, or the list with the answer of each call.
    answers: Option<Value>,
    index: usize,
    prevent: bool,
    made: Vec<Value>,
}

const EMBEDDINGS: &str = "*/embeddings";

/// Whether a request is one of those that the fake answers, which PHP doesn't send.
pub fn is_embedding(url: &str) -> bool {
    held(|held| held.embeddings.is_some()) && url.split('?').next().is_some_and(|path| path.ends_with("/embeddings"))
}

fn fake_embedding(dimensions: i64) -> Result<Value> {
    if dimensions <= 0 {
        return Err("needs PHP (a fake embedding without dimensions)".into());
    }
    let values: Vec<f64> = (0..dimensions).map(|_| next_random() as f64 / u64::MAX as f64 * 2.0 - 1.0).collect();
    let length = values.iter().map(|value| value * value).sum::<f64>().sqrt();
    Ok(list_of(values.into_iter().map(|value| Float(value / length))))
}

/// The answer to a request for embeddings, as the providers write it.
fn embed(body: &[u8]) -> std::result::Result<laravel::http::client::FakeHandler, String> {
    let answer = || -> Result<Option<Value>> {
        if held(|held| held.embeddings.is_none()) {
            // PHP changes the configuration in the middle of the case and laravel-rust starts with it.
            return Err("needs PHP (the application asks for embeddings before Embeddings::fake(), with the configuration that the test sets later)".into());
        }
        let asked = parse_json(body).ok_or("needs PHP (Embeddings::fake(): the request for embeddings has no JSON)")?;
        let field = |name: &str| asked.plain_entry(&text(name)).cloned();
        let inputs = list_of(match field("input") {
            Some(one @ Text(_)) => vec![one],
            Some(Array(items)) => items.into_iter().map(|(_, item)| item).collect(),
            _ => return Err("needs PHP (Embeddings::fake(): a request for embeddings without its input)".into()),
        });
        let dimensions = field("dimensions").or_else(|| field("output_dimension")).or_else(|| field("output_dimensionality")).unwrap_or(Int(0));
        let count = array_items(inputs.clone()).len();
        let prompt = object(PROMPT, vec![("inputs".into(), inputs), ("dimensions".into(), dimensions.clone()), ("model".into(), field("model").unwrap_or(Null)), ("count()".into(), Int(count as i64))]);
        let (answers, index, prevent) = held(|held| {
            let fake = held.embeddings.get_or_insert_with(Embeddings::default);
            fake.made.push(prompt.clone());
            (fake.answers.clone(), fake.index, fake.prevent)
        });
        let mut answer = match &answers {
            Some(function @ Callback(_)) => invoke(function, vec![prompt.clone()])?,
            Some(all) => all.plain_entry(&Int(index as i64)).cloned().unwrap_or(Null),
            None => Null,
        };
        if matches!(answer, Callback(_)) {
            answer = invoke(&answer, vec![prompt])?;
        }
        if answer == Null {
            if prevent {
                return Ok(None);
            }
            answer = list_of((0..count).map(|_| fake_embedding(int_of(&dimensions)?)).collect::<Result<Vec<_>>>()?);
        }
        if !matches!(answer.plain_entry(&Int(0)), Some(Array(_))) {
            return Err("needs PHP (Embeddings::fake() with an answer that is no list of vectors)".into());
        }
        held(|held| held.embeddings.as_mut().map(|fake| fake.index += 1));
        let data = array_items(answer).into_iter().map(|(index, vector)| array!["object" => "embedding", "index" => index, "embedding" => vector]);
        Ok(Some(array!["object" => "list", "data" => list_of(data), "model" => field("model").unwrap_or(Null), "usage" => array!["prompt_tokens" => Int(0), "total_tokens" => Int(0)]]))
    };
    // What the gateway throws, the application gets as a provider that fails.
    let refused = || laravel::http::client::FakeHandler::from(500);
    match answer() {
        Ok(Some(answer)) => http_handler(&answer).map_err(|error| error.to_string()),
        Ok(None) => Ok(refused()),
        Err(error) if error.is::<ServiceException>() => Ok(refused()),
        Err(error) => Err(error.to_string()),
    }
}

/// Whether the case faked the embeddings before it started again with its configuration.
pub fn embeds() -> bool {
    held(|held| held.embeds)
}

pub fn answer_embeddings() -> Result<()> {
    if embeds() {
        return Ok(());
    }
    if STATE.with_borrow(|state| state.http_patterns) {
        return Err("needs PHP (Embeddings::fake() after Http::fake() with addresses)".into());
    }
    let home = asks::Home::here();
    let handler = laravel::http::client::FakeHandler::from(move |request: &laravel::http::client::Request| -> laravel::http::client::FakeHandler {
        let body = request.body().to_vec();
        home.run("Embeddings::fake()", move || embed(&body)).unwrap_or_else(|why| {
            home.fail(&why);
            laravel::http::client::FakeHandler::from(500)
        })
    });
    answer_only(EMBEDDINGS, handler)?;
    held(|held| held.embeds = true);
    Ok(())
}

/// The client answers these requests and sends the others where they went.
fn answer_only(pattern: &str, handler: laravel::http::client::FakeHandler) -> Result<()> {
    let faked = HTTP.with_borrow(Option::is_some);
    let pattern = pattern.to_owned();
    http_fake(move |fake| {
        let fake = fake.with(&pattern, handler.clone());
        if faked { fake } else { fake.allow_stray_requests(["*"]) }
    })?;
    held(|held| held.strays |= !faked);
    Ok(())
}

/// The requests of the application in Rust to this address, which PHP sends with a client of Guzzle that answers itself.
#[cfg(not(php_application))]
pub fn answer_for_guzzle(address: &str, handler: laravel::http::client::FakeHandler) -> Result<()> {
    if STATE.with_borrow(|state| state.http_patterns) {
        return Err("needs PHP (a client of Guzzle that answers, after Http::fake() with addresses)".into());
    }
    answer_only(address, handler)?;
    held(|held| held.guzzle.push(address.to_owned()));
    Ok(())
}

/// Whether PHP sends the request with a client of Guzzle, and `Http` records nothing of it.
pub fn is_of_guzzle(url: &str) -> bool {
    held(|held| held.guzzle.clone()).iter().any(|address| like_star(address, url))
}

// --- The broadcasts -------------------------------------------------------------------------------

/// Where Reverb and Pusher take the events.
const BROADCASTS: &str = "*/apps/*/events*";

/// Whether a request is a broadcast that Event::fake() keeps, which PHP doesn't send.
pub fn is_broadcast(url: &str) -> bool {
    held(|held| held.broadcasts) && url.split('?').next().is_some_and(|path| path.ends_with("/events") && path.contains("/apps/"))
}

/// Event::fake(): PHP broadcasts nothing of the events it keeps. The application in Rust publishes them by HTTP once
/// the case names a broadcaster, so its client takes them.
fn keep_broadcasts() -> Result<()> {
    let named = STATE.with_borrow(|state| state.config.iter().any(|(key, value)| key == "broadcasting.default" && matches!(value, Text(_))));
    if cfg!(php_application) || !named || held(|held| held.broadcasts) || STATE.with_borrow(|state| state.http_patterns) {
        return Ok(());
    }
    answer_only(BROADCASTS, laravel::http::client::FakeHandler::from(200))?;
    held(|held| held.broadcasts = true);
    Ok(())
}

/// `config()` of the case's application once the test calls Event::fake(): PHP records an event whether something
/// broadcasts it or not, and an application in Rust may only make one when it has a broadcaster.
pub const EVENT_FAKE: &str = "Illuminate\\Support\\Testing\\Fakes\\EventFake";
pub const RECORDS_EVENTS: &str = "laravel-test.records-events";

thread_local! {
    /// What the application in Rust broadcasts after Event::fake(), until the case ends.
    static EVENTS: std::cell::RefCell<Option<Events>> = const { std::cell::RefCell::new(None) };
}

struct Events {
    fake: laravel::broadcast::BroadcastFake,
    /// Those of the applications that the case was in before.
    before: Vec<laravel::broadcast::BroadcastFake>,
    /// Event::fake([...]) keeps these only, and Event::fakeExcept([...]) all but these.
    except: bool,
    classes: Vec<String>,
}

pub fn fakes_events() -> bool {
    EVENTS.with_borrow(Option::is_some)
}

/// The fake goes before the application's scope ends.
pub fn forget_events() {
    EVENTS.with_borrow_mut(Option::take);
    // The session of the database goes to another case.
    let _ = commits_with(&Null);
}

/// The case went to another application, whose events the test records too.
pub fn follow_events() {
    if !fakes_events() {
        return;
    }
    let fake = here(laravel::broadcast::fake);
    EVENTS.with_borrow_mut(|events| {
        if let Some(events) = events {
            let had = std::mem::replace(&mut events.fake, fake);
            events.before.push(had);
        }
    });
}

/// Event::fake(), which starts to record again when it is called twice.
fn fake_events(except: bool, classes: Option<&Value>) -> Result<()> {
    if cfg!(php_application) {
        return Ok(());
    }
    let classes = match classes {
        None | Some(Null) => Vec::new(),
        Some(given) => wrapped(given).iter().map(string).collect::<Result<_>>()?,
    };
    if !STATE.with_borrow(|state| state.config.iter().any(|(key, _)| key == RECORDS_EVENTS)) {
        return Err(super::rust_backend::again_with(RECORDS_EVENTS, Bool(true)));
    }
    let fake = here(laravel::broadcast::fake);
    EVENTS.with_borrow_mut(|events| *events = Some(Events { fake, before: Vec::new(), except, classes }));
    Ok(())
}

/// `Event::dispatched(OrderShipped::class, fn (...) => ...)`. laravel-rust records what was broadcast, by its name: the
/// project's helper `OrderShipped::broadcastAs` tells the one of the class, and `OrderShipped::dispatched` makes the
/// events of what was recorded with it.
fn dispatched(class: &Value, filter: Option<&Value>) -> Result<Value> {
    let class = string(class)?;
    let class = class.trim_start_matches('\\');
    let helper = |name: &str| super::rust_backend::helper(&format!("{}::{name}", short(class)));
    let (Some(name), Some(events)) = (helper("broadcastAs"), helper("dispatched")) else {
        return Err(format!("needs PHP (Event::dispatched() needs the helpers {0}::broadcastAs and {0}::dispatched)", short(class)).into());
    };
    let name = string(&name(Vec::new())?)?;
    super::rust_backend::reconfigured()?;
    let recorded = EVENTS.with_borrow(|recorded| {
        let recorded = recorded.as_ref()?;
        let named = recorded.classes.iter().any(|named| named.trim_start_matches('\\') == class);
        let kept = if recorded.except { !named } else { named || recorded.classes.is_empty() };
        Some(if kept { recorded.before.iter().chain([&recorded.fake]).flat_map(|fake| fake.broadcast_named(&name)).collect() } else { Vec::new() })
    });
    let recorded = recorded.ok_or("needs PHP (Event::dispatched() without Event::fake())")?;
    let recorded = recorded.into_iter().map(|broadcast| {
        let payload = parse_json(broadcast.payload.to_string().as_bytes()).unwrap_or(Null);
        let channels = list_of(broadcast.channels.iter().map(|channel| text(channel)));
        array!["name" => broadcast.name.as_str(), "channels" => channels, "payload" => payload, "queued" => Bool(broadcast.queued)]
    });
    let recorded = list_of(recorded);
    let mut found = Vec::new();
    for event in wrapped(&events(vec![recorded])?) {
        if match filter {
            Some(filter) if *filter != Null => super::rust_backend::invoke(filter, vec![event.clone()])?.truthy(),
            _ => true,
        } {
            // PHP keeps the arguments of dispatch(): the event, its payload and whether to stop at an answer.
            found.push((Int(found.len() as i64), list![event, list![], Bool(false)]));
        }
    }
    Ok(Array(found))
}

/// The broadcaster of an application whose events the test records, which publishes nothing: in the place of none, when
/// the test names none, and of one that lacks its credentials, with which PHP starts.
pub fn record_events(config: &mut laravel::config::Config, overrides: &[(String, Value)]) {
    use laravel::config::broadcasting::ConnectionConfig;
    if !overrides.iter().any(|(key, _)| key == RECORDS_EVENTS) {
        return;
    }
    let broadcasting = &mut config.broadcasting;
    let silent = matches!(broadcasting.connections.get(&broadcasting.default), None | Some(ConnectionConfig::Discard));
    if silent && !overrides.iter().any(|(key, _)| key == "broadcasting.default") {
        broadcasting.default = "recorded".to_owned();
        broadcasting.connections.insert("recorded".to_owned(), ConnectionConfig::Log);
    } else if lacks_credentials(broadcasting) {
        broadcasting.connections.insert(broadcasting.default.clone(), ConnectionConfig::Log);
    }
}

fn lacks_credentials(broadcasting: &laravel::config::broadcasting::Broadcasting) -> bool {
    use laravel::config::broadcasting::ConnectionConfig;
    let Some(ConnectionConfig::Reverb(connection)) = broadcasting.connections.get(&broadcasting.default) else { return false };
    let named = |id: &str| !id.is_empty() && id.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-'));
    !named(&connection.app_id) || connection.key.is_empty() || connection.secret.is_empty()
}

/// Why the application can't start with its broadcaster, which is then taken away: PHP starts without the
/// credentials of a connection, and laravel-rust checks them first.
pub fn unfinished_broadcaster(config: &mut laravel::config::Config) -> Option<String> {
    use laravel::config::broadcasting::ConnectionConfig;
    let broadcasting = &mut config.broadcasting;
    if !lacks_credentials(broadcasting) {
        return None;
    }
    let reason = format!("needs PHP (laravel-rust doesn't start with the broadcaster {} without its app_id, key and secret)", broadcasting.default);
    broadcasting.default = "discard".to_owned();
    broadcasting.connections.insert("discard".to_owned(), ConnectionConfig::Discard);
    Some(reason)
}

fn embeddings(name: &str, args: &[Value]) -> Result<Value> {
    let made = || held(|held| held.embeddings.as_ref().map(|fake| fake.made.clone())).ok_or_else(|| format!("Embeddings::{name}() without Embeddings::fake()"));
    Ok(match (name, args) {
        ("fake", rest) if rest.len() <= 1 => {
            answer_embeddings()?;
            held(|held| {
                // PHP keeps what was recorded before.
                let made = held.embeddings.take();
                held.embeddings = Some(Embeddings { answers: rest.first().filter(|given| !matches!(given, Array(items) if items.is_empty())).cloned(), made: made.map(|fake| fake.made).unwrap_or_default(), ..Embeddings::default() });
            });
            object(GATEWAY, Vec::new())
        }
        ("fakeEmbedding", [dimensions]) => fake_embedding(int_of(dimensions)?)?,
        ("isFaked", []) => Bool(held(|held| held.embeddings.is_some())),
        ("assertNothingGenerated", []) => if made()?.is_empty() { Null } else { return failed("Unexpected embeddings generations were recorded.") },
        ("assertGenerated" | "assertNotGenerated", [function]) => {
            let mut found = false;
            for prompt in made()? {
                found |= invoke(function, vec![prompt])?.truthy();
            }
            if found != (name == "assertGenerated") {
                return failed(if found { "An unexpected embeddings generation was recorded." } else { "An expected embeddings generation was not recorded." });
            }
            Null
        }
        _ => return Err(format!("needs PHP (Embeddings::{name}() with these arguments)").into()),
    })
}

// --- The tables of the console ---------------------------------------------------------------------

// --- The facades -----------------------------------------------------------------------------------

/// `DB::beforeExecuting()`: the function runs before each query of the application, on the thread of the case.
fn before_executing(function: &Value) -> Result<()> {
    if cfg!(php_application) {
        return Err("needs PHP (the queries of the application in PHP)".into());
    }
    // A function that looks for a query that the application writes in another way never does its part.
    skip("DB::beforeExecuting(): the queries of the application in Rust, which the test tells by their SQL".into());
    before_queries(function, |_| true)
}

/// The same before the queries that this picks: for a helper whose method takes a function that PHP runs in the middle
/// of its work, as a query of it that isn't built yet.
pub fn before_queries(function: &Value, picks: impl Fn(&str) -> bool + Send + Sync + 'static) -> Result<()> {
    let Callback(id) = function else { return Err("needs PHP (a function for a query, without a function)".into()) };
    let id = *id;
    let home = asks::Home::here();
    laravel::db::default_connection().map_err(|error| error.to_string())?.before_executing(move |query| {
        // The evaluator's own queries have no place in PHP's.
        if steps::own_query(query.location) || !picks(&query.sql) {
            return Ok(());
        }
        let (sql, bindings, connection) = (query.sql.clone(), query.bindings.clone(), query.connection.clone());
        let work = move || -> std::result::Result<(), String> {
            let connection = object(CONNECTION, vec![("getName()".into(), text(&connection))]);
            let sql = text(&as_built(&sql));
            data::objects::aside(|| catching(|| invoke(&Callback(id), vec![sql, super::bindings::list(&bindings, None), connection]).and_then(|_| super::bindings::ended()))).map(|_| ()).map_err(told_of)
        };
        home.run("DB::beforeExecuting()", work).map_err(|why| refusal(&home, why))
    });
    Ok(())
}

// --- The transactions ------------------------------------------------------------------------------

const BEGINNING: &str = "Illuminate\\Database\\Events\\TransactionBeginning";
const COMMITTED: &str = "Illuminate\\Database\\Events\\TransactionCommitted";
const ROLLED_BACK: &str = "Illuminate\\Database\\Events\\TransactionRolledBack";

/// The transactions that are open on the connection of the case, besides the one that its rows are in.
#[derive(Default)]
struct Transactions {
    open: std::sync::atomic::AtomicI64,
    has_listeners: std::sync::atomic::AtomicBool,
    /// Those that began and have no statement yet.
    begun: std::sync::atomic::AtomicI64,
    /// Whether a listener of the test hears the emails, which are told once the step is over.
    has_emails_told: std::sync::atomic::AtomicBool,
}

thread_local! {
    static TRANSACTIONS: RefCell<(std::sync::Arc<Transactions>, Vec<(&'static str, Value)>)> = RefCell::default();
}

/// How the savepoint of a transaction that the test begins starts its name.
pub const SAVEPOINT: &str = "laravel_test_step_";

/// What a statement of laravel-rust, or of a test that begins a transaction, does to them: how many it opens, and the
/// event of Laravel.
fn transaction_event(sql: &str) -> Option<(i64, &'static str)> {
    let sql = sql.strip_prefix("RELEASE SAVEPOINT laravel_checkout; ").unwrap_or(sql);
    let saved = |start: &str| {
        let name = sql.strip_prefix(start).and_then(|rest| rest.strip_prefix("SAVEPOINT "));
        name.is_some_and(|name| name.starts_with("laravel_savepoint_") || name.starts_with(SAVEPOINT))
    };
    match sql {
        "BEGIN" | "BEGIN IMMEDIATE" => Some((1, BEGINNING)),
        "COMMIT" => Some((-1, COMMITTED)),
        "ROLLBACK" => Some((-1, ROLLED_BACK)),
        _ if saved("") => Some((1, BEGINNING)),
        _ if saved("RELEASE ") => Some((-1, COMMITTED)),
        _ if saved("ROLLBACK TO ") => Some((-1, ROLLED_BACK)),
        _ => None,
    }
}

/// From the start of a case: a transaction may be open when its PHP first asks.
pub fn watch_transactions() {
    let transactions = std::sync::Arc::new(Transactions::default());
    TRANSACTIONS.set((transactions.clone(), Vec::new()));
    // A case without a database has none.
    let Ok(connection) = laravel::db::default_connection() else { return };
    let home = asks::Home::here();
    connection.listen(move |query| {
        use std::sync::atomic::Ordering::SeqCst;
        let Some((opened, event)) = transaction_event(&query.sql) else { return };
        let open = transactions.open.fetch_add(opened, SeqCst);
        if transactions.has_emails_told.load(SeqCst) {
            on_case(&home, move || mailer::sent_until_now(open).map_err(|error| error.to_string()));
        }
        if !transactions.has_listeners.load(SeqCst) {
            return;
        }
        if event == BEGINNING {
            transactions.begun.fetch_add(1, SeqCst);
            return;
        }
        tell_transaction(&home, event, &query.connection);
    });
}

fn tell_transaction(home: &asks::Home, event: &'static str, connection: &str) {
    let name = connection.to_owned();
    let work = move || {
        data::objects::aside(|| {
            for (_, listener) in TRANSACTIONS.with_borrow(|(_, listeners)| listeners.clone()).into_iter().filter(|(heard, _)| *heard == event) {
                let connection = object(CONNECTION, vec![("getName()".into(), text(&name))]);
                let event = object(event, vec![("connection".into(), connection), ("connectionName".into(), text(&name))]);
                catching(|| invoke(&listener, vec![event])).map_err(|error| error.to_string())?;
            }
            Ok(())
        })
    };
    on_case(home, work);
}

/// Runs what a transaction tells on the thread of the case, whose error it is.
fn on_case(home: &asks::Home, work: impl FnOnce() -> std::result::Result<(), String> + Send + 'static) {
    if let Err(why) = home.run("a listener of the transactions", work) {
        home.fail(&why);
    }
}

/// `Event::listen(TransactionBeginning::class, ...)`: the function runs in the transaction, as in PHP. laravel-rust lets
/// nobody else use one until its first statement, so it runs right before that one.
fn hear_transactions(event: &str, listener: &Value) -> Result<bool> {
    let Some(event) = [BEGINNING, COMMITTED, ROLLED_BACK].into_iter().find(|known| *known == event.trim_start_matches('\\')) else { return Ok(false) };
    if cfg!(php_application) {
        return Err("needs PHP (the transactions of the application in PHP)".into());
    }
    let (transactions, heard) = TRANSACTIONS.with_borrow_mut(|(transactions, listeners)| {
        listeners.push((event, listener.clone()));
        (transactions.clone(), transactions.has_listeners.swap(true, std::sync::atomic::Ordering::SeqCst))
    });
    if !heard {
        let home = asks::Home::here();
        laravel::db::default_connection().map_err(|error| error.to_string())?.before_executing(move |query| {
            for _ in 0..transactions.begun.swap(0, std::sync::atomic::Ordering::SeqCst) {
                tell_transaction(&home, BEGINNING, &query.connection);
            }
            Ok(())
        });
    }
    Ok(true)
}

thread_local! {
    /// The process of PostgreSQL whose commits a double of this case is asked for.
    static ASKED: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// `DB::shouldReceive('commit')`: the double is asked when the outermost transaction of the application is about to
/// commit, which fails with what it throws. Null: the connection commits by itself again.
pub fn commits_with(double: &Value) -> Result<()> {
    if cfg!(php_application) {
        return Err("needs PHP (the transactions of the application in PHP)".into());
    }
    if let Some(process) = ASKED.take() {
        super::relay::wire::ask_before(process, None);
    }
    if *double == Null {
        return Ok(());
    }
    let process = steps::server_process().ok_or("needs PHP (a double of the connection, without the relay of the database)")?;
    let (transactions, double) = (TRANSACTIONS.with_borrow(|(transactions, _)| transactions.clone()), super::doubles::Double::new(double));
    let asked = move |sql: &str| {
        let is_outermost = transactions.open.load(std::sync::atomic::Ordering::SeqCst) == 1;
        if !is_outermost || !matches!(transaction_event(sql), Some((_, COMMITTED))) {
            return None;
        }
        match double.call("commit", Vec::new()) {
            Err(error) => Some(error.to_string()),
            Ok(None) => None,
            Ok(Some(_)) => {
                double.fail("needs PHP (a commit that a double answers for, and that the database then doesn't have)");
                None
            }
        }
    };
    super::relay::wire::ask_before(process, Some(std::sync::Arc::new(asked)));
    ASKED.set(Some(process));
    Ok(())
}

/// `DB::transactionLevel()`: the transactions of the application and of the test, in the one that the rows of a case
/// are in, as with RefreshDatabase.
fn transaction_level() -> Result<Value> {
    if cfg!(php_application) {
        return Err("needs PHP (the transactions of the application in PHP)".into());
    }
    Ok(Int(1 + mailer::open_when_sent().unwrap_or_else(open_transactions)))
}

pub fn open_transactions() -> i64 {
    TRANSACTIONS.with_borrow(|(transactions, _)| transactions.open.load(std::sync::atomic::Ordering::SeqCst))
}

/// From now on, `mailer::sent_until_now` knows of each transaction that begins or ends.
pub fn tell_mailer() {
    TRANSACTIONS.with_borrow(|(transactions, _)| transactions.has_emails_told.store(true, std::sync::atomic::Ordering::SeqCst));
}

/// How many transactions of the application and of the test are open, for a listener that runs in another thread.
pub fn transaction_counter() -> impl Fn() -> i64 + Send + Sync {
    let transactions = TRANSACTIONS.with_borrow(|(transactions, _)| transactions.clone());
    move || transactions.open.load(std::sync::atomic::Ordering::SeqCst)
}

/// `BEGIN`, `COMMIT` and those of the savepoints.
pub fn is_of_transaction(sql: &str) -> bool {
    transaction_event(sql).is_some()
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("session", []) => object(SESSION, Vec::new()),
        // With a fake it is the fake.
        ("resolve" | "app", [Text(name)]) if name == b"events" && !fakes_events() => object(DISPATCHER, Vec::new()),
        ("session", [key @ Text(_), rest @ ..]) if rest.len() <= 1 => session("get", &[std::slice::from_ref(key), rest].concat())?,
        ("sha1", [value]) => text(&hex(&sha1(&bytes_of(value)?))),
        ("serialize", [value]) => Text(serialize(value)?),
        ("unserialize", [Text(data)]) => unserialize(data).ok_or("needs PHP (unserialize() of an object)")?,
        ("unserialize", [job]) if super::jobs::is_job(job) => job.clone(),
        ("encrypt", [value]) => {
            let plain = String::from_utf8(serialize(value)?).map_err(|_| "needs PHP (encrypt() of bytes that are not UTF-8)")?;
            text(&encrypt_string(&plain)?)
        }
        ("encrypt", [value, Bool(false)]) => text(&encrypt_string(&string(value)?)?),
        ("decrypt", [value]) => {
            let value = unserialize(decrypt_string(&string(value)?)?.as_bytes()).ok_or("needs PHP (decrypt() of an object)")?;
            super::data::objects::listed_by_helper(&value);
            value
        }
        ("decrypt", [value, Bool(false)]) => text(&decrypt_string(&string(value)?)?),
        _ => return Ok(None),
    }))
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (facade(class), name, args) {
        ("Embeddings", ..) => embeddings(name, args)?,
        // A class of the tests may have this name too.
        ("Exceptions", "fake" | "assertReported" | "assertNotReported" | "assertNothingReported" | "assertReportedCount", _) => reported(name, args)?,
        ("Event", "fake" | "fakeExcept", _) => {
            keep_broadcasts()?;
            fake_events(name == "fakeExcept", args.first())?;
            return Ok(None);
        }
        ("Event", "dispatched", [class, rest @ ..]) if rest.len() <= 1 && !cfg!(php_application) => dispatched(class, rest.first())?,
        ("Event", "getFacadeRoot", []) if EVENTS.with_borrow(Option::is_some) => object(EVENT_FAKE, Vec::new()),
        // The client had a fake for its own requests only: from here on it answers the others too.
        ("Http", "fake", []) if held(|held| std::mem::take(&mut held.strays)) => {
            http_fake(|fake| fake.with("*", 200))?;
            Null
        }
        ("Http", "preventStrayRequests", _) if held(|held| held.strays) => return Err("needs PHP (Http::preventStrayRequests() after Embeddings::fake() or Event::fake())".into()),
        ("Notification", "swap", [manager]) if cfg!(not(php_application)) && plain_object(manager).is_some_and(|(class, _)| class == jobs::CHANNELS) => {
            #[cfg(not(php_application))]
            forms::send_notices();
            Null
        }
        // A client as it was made: without fakes nor the requests that it recorded.
        ("Http", "swap", [factory]) if cfg!(not(php_application)) && plain_object(factory).is_some_and(|(class, _)| class == HTTP_FACTORY) => {
            if held(|held| held.embeds || held.broadcasts) {
                return Err("needs PHP (Http::swap() after Embeddings::fake() or Event::fake())".into());
            }
            super::forget_http();
            held(|held| held.strays = false);
            STATE.with_borrow_mut(|state| state.http_patterns = false);
            Null
        }
        // What `$mail->send($mailer)` gets, which the application's helper of that mail answers.
        ("Mail", "mailer", [] | [Text(_)]) if cfg!(not(php_application)) => {
            object(MAILER, vec![("name".into(), args.first().cloned().unwrap_or(Null))])
        }
        ("URL", "temporarySignedRoute", [route, expiration, rest @ ..]) if rest.len() <= 2 => signed_route(route, rest.first(), Some(expiration), rest.get(1))?,
        ("URL", "signedRoute", [route, rest @ ..]) if rest.len() <= 3 => signed_route(route, rest.first(), rest.get(1).filter(|expiration| **expiration != Null), rest.get(2))?,
        ("URL", "to", [path]) => super::function("url", vec![path.clone()])?,
        ("URL", "forceRootUrl", [root]) if cfg!(not(php_application)) && !crate::browser_data::PAGE => {
            super::rust_backend::force_root(if *root == Null { None } else { Some(string(root)?) }.as_deref());
            Null
        }
        ("Session", ..) => session(name, args)?,
        ("Config", "set", [values @ Array(_)]) => super::rust_backend::function("config", vec![values.clone()])?,
        ("Config", "set", [key, value]) => super::rust_backend::function("config", vec![array![string(key)?.as_str() => value.clone()]])?,
        ("Config", "get" | "string" | "integer" | "boolean" | "float" | "array", [key @ Text(_), rest @ ..]) if rest.len() <= 1 => read_config(&string(key)?, rest.first())?,
        // They keep the type of the value, as the helpers of the same name do.
        ("Crypt", "encrypt" | "decrypt", _) => return function(name, args),
        ("Crypt", "encryptString", [value]) => text(&encrypt_string(&string(value)?)?),
        ("Crypt", "decryptString", [value]) => text(&decrypt_string(&string(value)?)?),
        ("Password", "broker", []) => object(BROKER, Vec::new()),
        ("Password", "broker", [broker @ Text(_)]) => object(BROKER, vec![("name".into(), broker.clone())]),
        ("Password", "createToken", [user]) => reset_token(user, &Null)?,
        // The lines of a package have a name before theirs.
        ("Lang", "hasForLocale" | "has", [key, rest @ ..]) if !string(key)?.contains("::") => {
            let locale = rest.first().filter(|locale| **locale != Null).map(string).transpose()?;
            Bool(super::rust_backend::has_line(&string(key)?, locale.as_deref(), name == "has" && rest.get(1).is_none_or(Value::truthy)))
        }
        ("Lang", "get" | "trans", _) => super::rust_backend::function("__", args.to_vec())?,
        ("Lang", "choice" | "transChoice", _) => super::rust_backend::function("trans_choice", args.to_vec())?,
        ("Http", "failedConnection", [] | [Null | Text(_)]) => object(FAILED_CONNECTION, vec![("message".into(), args.first().cloned().unwrap_or(Null))]),
        // With values it is of the connections.
        ("DB", "statement", [sql]) if cfg!(not(php_application)) => {
            let connection = super::data::connection()?;
            wait(connection.query(laravel::db::AssertSqlSafe(string(sql)?)).unprepared()).map_err(super::data::refused_statement)?;
            super::data::schema_changed(&string(sql)?);
            Bool(true)
        }
        ("DB", "connection", []) | ("Schema", "getConnection", []) => object(CONNECTION, Vec::new()),
        // The fake itself, whose methods are those of the facade.
        ("Queue", "getFacadeRoot", []) if FAKES.with_borrow(|fakes| fakes.queue.is_some()) => object(QUEUE_FAKE, Vec::new()),
        ("DB", "transactionLevel", []) => transaction_level()?,
        ("DB", "getEventDispatcher", []) => object(DISPATCHER, Vec::new()),
        // The one that it has: the application may have taken it from its own connection, never from this one.
        ("DB", "setEventDispatcher", [events]) if !fakes_events() && plain_object(events).is_some_and(|(class, _)| class == DISPATCHER) => object(CONNECTION, Vec::new()),
        ("Event", "listen", [Text(event), listener @ Callback(_)]) if hear_transactions(&String::from_utf8_lossy(event), listener)? => Null,
        ("DB", "beforeExecuting", [function]) => {
            before_executing(function)?;
            Null
        }
        _ => return Ok(None),
    }))
}

/// `URL::signedRoute()`: the address of the route with the signature of all it says, which both backends check with
/// the key of the application as its variable has it.
fn signed_route(route: &Value, parameters: Option<&Value>, expiration: Option<&Value>, whole: Option<&Value>) -> Result<Value> {
    let mut given = match parameters {
        None | Some(Null) => Vec::new(),
        Some(Array(items)) => items.clone(),
        Some(one) => vec![(Int(0), one.clone())],
    };
    if given.iter().any(|(name, _)| *name == text("signature") || *name == text("expires")) {
        return Err("needs PHP (a signed route with a parameter signature or expires)".into());
    }
    if let Some(expiration) = expiration {
        let at = match expiration {
            Int(seconds) => parse_time(&now())?.as_second() + seconds,
            date => parse_time(&string(date)?)?.as_second(),
        };
        given.push((text("expires"), Int(at)));
    }
    let mut named = given.into_iter().map(|(name, value)| Ok((string(&name)?, name, value))).collect::<Result<Vec<_>>>()?;
    named.sort_by(|(one, ..), (other, ..)| one.cmp(other));
    let whole = whole.is_none_or(Value::truthy);
    let address = |parameters: Vec<(Value, Value)>| -> Result<String> {
        let path = string(&super::rust_backend::function("route", vec![route.clone(), Array(parameters), Bool(false)])?)?;
        Ok(if whole { absolute(&path) } else { path })
    };
    let mut parameters: Vec<(Value, Value)> = named.into_iter().map(|(_, name, value)| (name, value)).collect();
    let key = crate::php_env::APP_KEY.ok_or("needs PHP (a signed route without an APP_KEY)")?;
    let signature = hmac_sha256_hex(key.as_bytes(), address(parameters.clone())?.as_bytes());
    parameters.push((text("signature"), text(&signature)));
    Ok(text(&address(parameters)?))
}

/// What Http::failedConnection() says of the connection, None for its usual words. None for any other answer.
pub fn failed_reason(answer: &Value) -> Option<Option<Vec<u8>>> {
    let (_, properties) = plain_object(answer).filter(|(class, _)| class == FAILED_CONNECTION)?;
    Some(properties.into_iter().next().and_then(|(_, message)| if let Text(message) = message { Some(message) } else { None }))
}

/// The setting of a broker of passwords, the default one for null.
fn of_broker(broker: &Value, setting: &str) -> Result<Value> {
    let broker = match broker {
        Null => match read_config("auth.defaults.passwords", None).or_else(|error| told("auth.defaults.passwords").ok_or(error)) {
            Ok(Text(name)) => String::from_utf8_lossy(&name).into_owned(),
            _ => "users".to_owned(),
        },
        broker => string(broker)?,
    };
    let key = format!("auth.passwords.{broker}.{setting}");
    read_config(&key, None).or_else(|error| told(&key).ok_or(error))
}

/// What the application in PHP has for a key, for an application in Rust that tells its configuration and not that key.
fn told(_key: &str) -> Option<Value> {
    #[cfg(rust_data)]
    if let Some((_, json)) = crate::app_facts::CONFIG.iter().find(|(name, _)| *name == _key) {
        return parse_json(json.as_bytes());
    }
    None
}

/// The rows of the links of a broker, which can be in another store than the database.
fn links(broker: &Value) -> Result<Value> {
    if matches!(of_broker(broker, "driver"), Ok(Text(driver)) if driver != b"database") {
        return Err("needs PHP (a broker of passwords that keeps its tokens out of the database)".into());
    }
    let table = match of_broker(broker, "table") {
        Ok(Text(table)) => String::from_utf8_lossy(&table).into_owned(),
        // The one that Laravel comes with.
        _ if *broker == Null => "password_reset_tokens".to_owned(),
        Err(error) => return Err(error),
        Ok(_) => return Err(format!("needs PHP (the table of the broker {})", shown(broker)).into()),
    };
    Ok(query_new(Null, &table))
}

/// `->getRepository()->exists($user, $token)`: whether the user has that token, and it is still of use.
fn has_token(broker: &Value, user: &Value, token: &Value) -> Result<Value> {
    let own = data::query_method(&links(broker)?, "where", &[text("email"), attribute(user, "email")?])?;
    let row = data::query_method(&own, "first", &[])?;
    if row == Null {
        return Ok(Bool(false));
    }
    let minutes = of_broker(broker, "expire")?;
    let is_past = super::rust_backend::php("Carbon::parse($row->created_at)->addSeconds($minutes * 60)->isPast()\0row\0minutes", vec![row.clone(), minutes])?;
    if is_past.truthy() {
        return Ok(Bool(false));
    }
    let hash = super::rust_backend::php("$row->token\0row", vec![row])?;
    super::rust_backend::static_call("Hash", "check", vec![token.clone(), hash])
}

/// `Password::createToken()`: the link of the user in the table of the resets, where it replaces the one before.
fn reset_token(user: &Value, broker: &Value) -> Result<Value> {
    let email = attribute(user, "email")?;
    let links = || links(broker);
    let own = data::query_method(&links()?, "where", &[text("email"), email.clone()])?;
    data::query_method(&own, "delete", &[])?;
    let token = hmac_sha256_hex(crate::php_env::APP_KEY.unwrap_or_default().as_bytes(), random_text(40).as_bytes());
    let hash = super::rust_backend::static_call("Hash", "make", vec![text(&token)])?;
    data::query_method(&links()?, "insert", &[array!["email" => email, "token" => hash, "created_at" => text(&now())]])?;
    Ok(text(&token))
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if *target == Object(u64::MAX) {
        return test_case(target, name, args);
    }
    if let Some(found) = response_of(target) {
        return response(target, &found, name, args);
    }
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    Ok(Some(match (class.as_str(), name, args) {
        (SESSION, ..) => session(name, args)?,
        (BROKER, "createToken", [user]) => reset_token(user, property(&properties, "name"))?,
        (BROKER, "getRepository", []) => object(TOKENS, properties.clone()),
        (TOKENS, "exists", [user, token @ Text(_)]) => has_token(property(&properties, "name"), user, token)?,
        (QUEUE_FAKE, ..) => fake_call("Queue", name, args)?,
        (CONNECTION, "getDriverName", []) => super::data::static_call("DB", "getDriverName", &[])?.ok_or("the driver of the database")?,
        (CONNECTION, "transactionLevel", []) => transaction_level()?,
        // The one of the facade, as each connection has it.
        (DISPATCHER, "listen", args) => super::static_call("Illuminate\\Support\\Facades\\Event", "listen", args.to_vec())?,
        (CONNECTION, "beforeExecuting", [function]) => {
            before_executing(function)?;
            Null
        }
        (GATEWAY, "preventStrayEmbeddings", rest) if rest.len() <= 1 => {
            let prevent = rest.first().is_none_or(Value::truthy);
            held(|held| held.embeddings.as_mut().map(|fake| fake.prevent = prevent));
            target.clone()
        }
        (PROMPT, "contains", [part]) => {
            let (part, inputs) = (string(part)?, property(&properties, "inputs").clone());
            Bool(!part.is_empty() && array_items(inputs).iter().any(|(_, input)| matches!(input, Text(_)) && string(input).is_ok_and(|input| input.contains(&part))))
        }
        _ => return Ok(None),
    }))
}

/// The parameters of Laravel's own methods that tests name.
pub fn signature(callee: &str) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match callee {
        "URL::temporarySignedRoute" => &[("name", ""), ("expiration", ""), ("parameters", "[]"), ("absolute", "true")],
        "URL::signedRoute" => &[("name", ""), ("parameters", "[]"), ("expiration", "null"), ("absolute", "true")],
        "RateLimiter::increment" => &[("key", ""), ("decaySeconds", "60"), ("amount", "1")],
        "RateLimiter::hit" => &[("key", ""), ("decaySeconds", "60")],
        "Process::result" => &[("output", "''"), ("errorOutput", "''"), ("exitCode", "0")],
        "Http::response" => &[("body", "null"), ("status", "200"), ("headers", "[]")],
        _ => return None,
    })
}
