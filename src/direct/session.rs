//! The session of a direct test behind Playwright's names: cookies, storage, headers and requests that share
//! the cookies. What only holds data, such as a cookie, is Playwright's own type.
use std::collections::HashMap;
use std::io::{ErrorKind, Read};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use brotli_decompressor::Decompressor;
use flate2::{bufread::GzDecoder, read::ZlibDecoder};
use laravel_browser::playwright_rs::protocol::{
    ClearCookiesOptions, Cookie, FetchOptions, LocalStorageItem, Origin, StorageState,
};
use reqwest::{Method, Url, header};

use super::{Duration, Error, Result, Serialize, Tab, engine, sleep, timeout};

/// What follows a body, for a decoder that doesn't tell one that ends too soon from a broken one.
struct Ended;

impl Read for Ended {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(ErrorKind::UnexpectedEof.into())
    }
}

/// The members of a gzip body, one after another. Playwright takes one that ends too soon for whole, not one that
/// begins with anything else, and it stops at a zero after a member.
fn gunzipped(mut rest: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut plain = Vec::new();
    loop {
        // The decoder reads a whole header first, and zlib two bytes at a time: the mark, then the method and its flags.
        let is_gzip = match *rest {
            [mark, more, 8, flags, ..] => [mark, more] == [0x1f, 0x8b] && flags < 0x20,
            [_, _, _, _, ..] => false,
            [mark, more, ..] => [mark, more] == [0x1f, 0x8b],
            _ => true,
        };
        if !is_gzip {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut member = GzDecoder::new(rest);
        match member.read_to_end(&mut plain) {
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(plain),
            read => read?,
        };
        rest = member.into_inner();
        if matches!(rest, [] | [0, ..]) {
            return Ok(plain);
        }
    }
}

/// A body as it was before its compression. As in Playwright, gzip and brotli that end too soon give what came, and
/// an encoding that it doesn't know stays as it is.
fn unpacked(body: Vec<u8>, encoding: &[u8]) -> std::io::Result<Vec<u8>> {
    let encoding = encoding.to_ascii_lowercase();
    let mut packed: Box<dyn Read> = match encoding.as_slice() {
        _ if body.is_empty() => return Ok(body),
        b"gzip" | b"x-gzip" => return gunzipped(&body),
        b"br" => Box::new(Decompressor::new(body.chain(Ended), 4096)),
        b"deflate" => Box::new(ZlibDecoder::new(&*body)),
        _ => return Ok(body),
    };
    let mut plain = Vec::new();
    match packed.read_to_end(&mut plain) {
        Err(error) if error.kind() != ErrorKind::UnexpectedEof || encoding == b"deflate" => {
            Err(error)
        }
        _ => Ok(plain),
    }
}

/// Whether the server closed the connection before it answered, which is ECONNRESET for Node.
fn hung_up(error: &reqwest::Error) -> bool {
    let mut cause = std::error::Error::source(error);
    while let Some(error) = cause {
        let kind = error.downcast_ref().map(std::io::Error::kind);
        if kind == Some(ErrorKind::ConnectionReset)
            || error
                .to_string()
                .contains("connection closed before message completed")
        {
            return true;
        }
        cause = error.source();
    }
    false
}

/// What a context keeps beside the engine's.
#[derive(Debug)]
pub struct Session {
    context: engine::Context,
    proxy: Option<String>,
    headers: Mutex<Headers>,
    http: OnceLock<reqwest::Client>,
    https: OnceLock<reqwest::Client>,
}

/// The headers that a test adds to every request. The page's go before the context's.
#[derive(Debug, Default)]
struct Headers {
    context: HashMap<String, String>,
    page: HashMap<String, String>,
}

impl Session {
    pub(super) fn new(context: engine::Context, proxy: Option<String>) -> Self {
        Self {
            context,
            proxy,
            headers: Mutex::default(),
            http: OnceLock::new(),
            https: OnceLock::new(),
        }
    }

    /// The client for a URL. Only the one for HTTPS reads the system's certificates.
    fn client(&self, url: &Url) -> &reqwest::Client {
        let client = if url.scheme() == "https" {
            &self.https
        } else {
            &self.http
        };
        client.get_or_init(|| {
            crate::http_builder(url.as_str(), self.proxy.as_deref())
                .build()
                .expect("a client builds")
        })
    }

    async fn set_headers(&self, change: impl FnOnce(&mut Headers)) -> Result<()> {
        let all: Vec<_> = {
            let mut headers = self.headers.lock().unwrap_or_else(PoisonError::into_inner);
            change(&mut headers);
            let lower = |(name, value): (&String, &String)| (name.to_lowercase(), value.clone());
            let mut all: HashMap<_, _> = headers.context.iter().map(lower).collect();
            all.extend(headers.page.iter().map(lower));
            all.into_iter().collect()
        };
        Ok(self.context.page().set_extra_headers(&all).await?)
    }
}

impl std::ops::Deref for Session {
    type Target = engine::Context;
    fn deref(&self) -> &engine::Context {
        &self.context
    }
}

fn other(message: impl Into<String>) -> Error {
    Error::Other(message.into())
}

/// The context of a tab.
#[derive(Debug, Clone)]
pub struct BrowserContext(pub(super) Tab);

#[allow(clippy::missing_errors_doc)]
impl BrowserContext {
    /// The cookies, or those that a request to one of `urls` would carry.
    pub async fn cookies(&self, urls: Option<&[&str]>) -> Result<Vec<Cookie>> {
        let urls = urls.unwrap_or_default().iter().map(|url| parse(url));
        let urls = urls.collect::<Result<Vec<_>>>()?;
        let cookies = self.0.0.context.cookies().await?;
        Ok(cookies
            .iter()
            .filter(|cookie| urls.is_empty() || urls.iter().any(|url| is_for(cookie, url)))
            .map(shared)
            .collect())
    }

    /// Add cookies, each with a URL, or with a domain and a path.
    pub async fn add_cookies(&self, cookies: &[Cookie]) -> Result<()> {
        let cookies = cookies.iter().map(own).collect::<Result<Vec<_>>>()?;
        Ok(self.0.0.context.add_cookies(&cookies).await?)
    }

    /// Forget every cookie, or those that have the name, the domain and the path of the options.
    pub async fn clear_cookies(
        &self,
        options: impl Into<Option<ClearCookiesOptions>>,
    ) -> Result<()> {
        let context = &self.0.0.context;
        let Some(ClearCookiesOptions {
            name,
            name_regex_source,
            domain,
            domain_regex_source,
            path,
            path_regex_source,
            ..
        }) = options.into()
        else {
            return Ok(context.clear_cookies().await?);
        };
        if [name_regex_source, domain_regex_source, path_regex_source]
            .iter()
            .any(Option::is_some)
        {
            return Err(other(
                "the direct engine clears cookies by their exact name, domain and path only",
            ));
        }
        if (&name, &domain, &path) == (&None, &None, &None) {
            return Ok(context.clear_cookies().await?);
        }
        let mut cookies = context.cookies().await?;
        cookies.retain_mut(|cookie| {
            cookie.expires = 0.0;
            name.as_ref().is_none_or(|name| *name == cookie.name)
                && domain
                    .as_ref()
                    .is_none_or(|domain| *domain == cookie.domain)
                && path.as_ref().is_none_or(|path| *path == cookie.path)
        });
        if cookies.is_empty() {
            return Ok(());
        }
        Ok(context.add_cookies(&cookies).await?)
    }

    /// The cookies and the local storage of every origin that the context showed.
    pub async fn storage_state(&self, _options: Option<()>) -> Result<StorageState> {
        let state = self.0.0.context.storage_state().await?;
        let origin = |(origin, items): (String, Vec<(String, String)>)| {
            let items = items.into_iter();
            Origin::new(
                origin,
                items
                    .map(|(name, value)| LocalStorageItem::new(name, value))
                    .collect(),
            )
        };
        Ok(StorageState::default()
            .cookies(state.cookies.iter().map(shared).collect())
            .origins(state.local_storage.into_iter().map(origin).collect()))
    }

    /// Put `state` in the place of the cookies and the storage.
    pub async fn set_storage_state(&self, state: StorageState) -> Result<()> {
        let more = |origin: &Origin| origin.indexed_db.is_some() || origin.opfs.is_some();
        if state.credentials.is_some_and(|keys| !keys.is_empty()) || state.origins.iter().any(more)
        {
            return Err(other(
                "the direct engine restores cookies and local storage only, and this state has more",
            ));
        }
        let cookies = state.cookies.iter().map(own).collect::<Result<Vec<_>>>()?;
        let origins = state.origins.into_iter().map(|origin| {
            let items = origin.local_storage.into_iter();
            (
                origin.origin,
                items.map(|item| (item.name, item.value)).collect(),
            )
        });
        let state = engine::StorageState::new(cookies, origins.collect());
        Ok(self.0.0.context.set_storage_state(&state).await?)
    }

    /// Send these headers with every later request.
    pub async fn set_extra_http_headers(&self, headers: HashMap<String, String>) -> Result<()> {
        self.0.0.set_headers(|all| all.context = headers).await
    }

    /// Run a script in each later document, before its own.
    pub async fn add_init_script(&self, script: &str) -> Result<()> {
        Ok(self.0.0.context.add_init_script(script).await?)
    }

    /// Cut the context off from the network.
    pub async fn set_offline(&self, offline: bool) -> Result<()> {
        Ok(self.0.page().set_offline(offline).await?)
    }

    /// Requests that carry the cookies of the context, and leave theirs in it.
    ///
    /// Never fails, but Playwright's can.
    #[allow(clippy::unused_async)]
    pub async fn request(&self) -> Result<APIRequestContext> {
        Ok(APIRequestContext(self.clone()))
    }
}

impl Tab {
    /// Send these headers with every later request of the page.
    ///
    /// # Errors
    /// Returns the engine's error when Chrome refuses one.
    pub async fn set_extra_http_headers(&self, headers: HashMap<String, String>) -> Result<()> {
        self.0.set_headers(|all| all.page = headers).await
    }

    /// Run a script in each later document, before its own.
    ///
    /// # Errors
    /// Returns the engine's error when Chrome refuses it.
    pub async fn add_init_script(&self, script: &str) -> Result<()> {
        Ok(self.page().add_init_script(script).await?)
    }

    /// The local storage of the page's origin.
    pub fn local_storage(&self) -> WebStorage {
        WebStorage(self.clone(), "localStorage")
    }

    /// The session storage of the page's origin.
    pub fn session_storage(&self) -> WebStorage {
        WebStorage(self.clone(), "sessionStorage")
    }
}

/// The local or the session storage of the page's origin.
#[derive(Debug, Clone)]
pub struct WebStorage(Tab, &'static str);

#[allow(clippy::missing_errors_doc)]
impl WebStorage {
    async fn run<T: serde::de::DeserializeOwned>(
        &self,
        script: &str,
        argument: &(impl Serialize + Sync),
    ) -> Result<T> {
        let script = script.replace("STORAGE", self.1);
        self.0.evaluate(&script, Some(argument)).await
    }

    /// The value of `name`.
    pub async fn get_item(&self, name: &str) -> Result<Option<String>> {
        self.run("name => STORAGE.getItem(name)", &name).await
    }

    /// Set the value of `name`.
    pub async fn set_item(&self, name: &str, value: &str) -> Result<()> {
        let set = "([name, value]) => { STORAGE.setItem(name, value); return null }";
        self.run(set, &(name, value)).await
    }

    /// Remove `name`.
    pub async fn remove_item(&self, name: &str) -> Result<()> {
        let remove = "name => { STORAGE.removeItem(name); return null }";
        self.run(remove, &name).await
    }

    /// Remove everything.
    pub async fn clear(&self) -> Result<()> {
        self.run("() => { STORAGE.clear(); return null }", &())
            .await
    }

    /// Every name with its value.
    pub async fn items(&self) -> Result<Vec<(String, String)>> {
        self.run("() => Object.entries(STORAGE)", &()).await
    }
}

/// Requests outside the page, with the cookies, the headers and the proxy of its context.
#[derive(Debug, Clone)]
pub struct APIRequestContext(BrowserContext);

macro_rules! methods {
    ($($name:ident = $method:literal),*) => {
        #[allow(missing_docs, clippy::missing_errors_doc)]
        impl APIRequestContext {
            $(pub async fn $name(&self, url: &str, options: impl Into<Option<FetchOptions>>) -> Result<APIResponse> {
                let mut options = options.into().unwrap_or_default();
                options.method = Some($method.into());
                self.fetch(url, options).await
            })*
        }
    };
}
methods!(
    get = "GET",
    post = "POST",
    put = "PUT",
    patch = "PATCH",
    delete = "DELETE",
    head = "HEAD"
);

#[allow(clippy::missing_errors_doc)]
impl APIRequestContext {
    /// As [`BrowserContext::cookies`].
    pub async fn cookies(&self, urls: Option<&[&str]>) -> Result<Vec<Cookie>> {
        self.0.cookies(urls).await
    }

    /// As [`BrowserContext::add_cookies`].
    pub async fn add_cookies(&self, cookies: &[Cookie]) -> Result<()> {
        self.0.add_cookies(cookies).await
    }

    /// As [`BrowserContext::clear_cookies`].
    pub async fn clear_cookies(
        &self,
        options: impl Into<Option<ClearCookiesOptions>>,
    ) -> Result<()> {
        self.0.clear_cookies(options).await
    }

    /// Send a request and follow its redirects, 20 unless told otherwise.
    pub async fn fetch(
        &self,
        url: &str,
        options: impl Into<Option<FetchOptions>>,
    ) -> Result<APIResponse> {
        let options = options.into().unwrap_or_default();
        let limit = options.timeout.unwrap_or(30_000.0);
        // Playwright counts no time at zero.
        if limit <= 0.0 {
            return self.attempts(url, &options).await;
        }
        let late = |_| Error::Timeout(format!("the request to {url}: {limit} ms exceeded"));
        timeout(
            Duration::from_secs_f64(limit / 1000.0),
            self.attempts(url, &options),
        )
        .await
        .map_err(late)?
    }

    /// Send a request and, while the server hangs up without an answer, all of it again from its first URL. Any
    /// other failure is the answer.
    async fn attempts(&self, url: &str, options: &FetchOptions) -> Result<APIResponse> {
        let mut left = options.max_retries.unwrap_or(0);
        let mut wait = Duration::from_millis(250);
        let mut cookies = None;
        loop {
            match self.send(url, options, &mut cookies).await? {
                Ok(answer) => return Ok(answer),
                Err(error) if left > 0 && hung_up(&error) => sleep(wait).await,
                Err(error) => return Err(other(format!("the request to {url}: {error}"))),
            }
            left -= 1;
            wait *= 2;
        }
    }

    /// The error within is of a request that got no answer. The first URL is asked with `first_cookies`, which are
    /// the ones of the first time, whatever came after them.
    async fn send(
        &self,
        url: &str,
        options: &FetchOptions,
        first_cookies: &mut Option<header::HeaderValue>,
    ) -> Result<std::result::Result<APIResponse, reqwest::Error>> {
        let session = &self.0.0.0;
        let mut url = parse(url)?;
        let mut method = options.method.clone().unwrap_or_else(|| "GET".into());
        method.make_ascii_uppercase();
        let mut method = Method::from_bytes(method.as_bytes())
            .map_err(|_| other(format!("no method {method}")))?;
        let mut headers = header::HeaderMap::new();
        let agent = session.context.user_agent().await?;
        set(&mut headers, "user-agent", &agent)?;
        set(&mut headers, "accept", "*/*")?;
        let extra = {
            let headers = session
                .headers
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            headers.context.clone()
        };
        for (name, value) in extra.iter().chain(options.headers.iter().flatten()) {
            set(&mut headers, name, value)?;
        }
        // Playwright gives the body as it was before its compression: ask for it that way.
        headers.remove(header::ACCEPT_ENCODING);
        let mut body = options
            .post_data
            .clone()
            .map(String::into_bytes)
            .or_else(|| options.post_data_bytes.clone());
        if body.is_some() && !headers.contains_key(header::CONTENT_TYPE) {
            set(&mut headers, "content-type", "application/octet-stream")?;
        }
        if let Some(cookies) = &*first_cookies {
            headers.insert(header::COOKIE, cookies.clone());
        }
        let mut is_first = true;
        // None: a redirect is the answer.
        let mut left = Some(options.max_redirects.unwrap_or(20)).filter(|left| *left > 0);
        loop {
            // A header of the test is in the place of the cookies, until a redirect.
            if !headers.contains_key(header::COOKIE) {
                let cookies = self.0.cookies(Some(&[url.as_str()])).await?;
                let pair = |cookie: &Cookie| {
                    if cookie.name.is_empty() {
                        return cookie.value.clone();
                    }
                    format!("{}={}", cookie.name, cookie.value)
                };
                let cookies: Vec<_> = cookies.iter().map(pair).collect();
                if !cookies.is_empty() {
                    set(&mut headers, "cookie", &cookies.join("; "))?;
                }
            }
            if std::mem::take(&mut is_first) {
                *first_cookies = headers.get(header::COOKIE).cloned();
            }
            let mut request = session.client(&url).request(method.clone(), url.clone());
            request = request.headers(headers.clone());
            if let Some(body) = &body {
                request = request.body(body.clone());
            } else if matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
                // Node says that there is no body when the method could have one.
                request = request.header(header::CONTENT_LENGTH, 0);
            }
            let answer = match request.send().await {
                Ok(answer) => answer,
                Err(error) => return Ok(Err(error)),
            };
            self.keep(&url, answer.headers()).await;
            let status = answer.status().as_u16();
            let location = answer.headers().get(header::LOCATION);
            let location = location.filter(|to| !to.is_empty());
            if let Some(hops) = left
                && matches!(status, 301 | 302 | 303 | 307 | 308)
            {
                if hops == 0 {
                    return Err(other("Max redirect count exceeded"));
                }
                if let Some(location) = location {
                    let location = String::from_utf8_lossy(location.as_bytes());
                    let next = url.join(&location).map_err(|_| {
                        other(format!(
                            "uri requested responds with an invalid redirect URL: {location}"
                        ))
                    })?;
                    headers.remove(header::COOKIE);
                    let is_read = method == Method::GET || method == Method::HEAD;
                    if (matches!(status, 301 | 302) && method == Method::POST)
                        || (status == 303 && !is_read)
                    {
                        method = Method::GET;
                        body = None;
                        for name in ["encoding", "language", "length", "location", "type"] {
                            headers.remove(format!("content-{name}"));
                        }
                    }
                    if next.origin() != url.origin() {
                        headers.remove(header::AUTHORIZATION);
                    }
                    url = next;
                    left = Some(hops - 1);
                    continue;
                }
            }
            let failed =
                |error: &dyn std::fmt::Display| other(format!("the body of {url}: {error}"));
            let encoding = answer.headers().get(header::CONTENT_ENCODING).cloned();
            let body = answer.bytes().await.map_err(|error| failed(&error))?;
            // A server may compress it without being asked to.
            let encoding = encoding.as_ref().map_or(&b""[..], |one| one.as_bytes());
            let body = unpacked(body.to_vec(), encoding).map_err(|error| failed(&error))?;
            return Ok(Ok(APIResponse {
                url: url.into(),
                status,
                body,
            }));
        }
    }

    /// Put the cookies of an answer in the context. One that Chrome refuses doesn't take the others along.
    async fn keep(&self, url: &Url, headers: &header::HeaderMap) {
        let given = headers.get_all(header::SET_COOKIE).iter();
        let cookies: Vec<_> = given
            .filter_map(|header| set_cookie(&String::from_utf8_lossy(header.as_bytes()), url))
            .collect();
        let context = &self.0.0.0.context;
        if !cookies.is_empty() && context.add_cookies(&cookies).await.is_err() {
            for cookie in cookies {
                let _ = context.add_cookies(&[cookie]).await;
            }
        }
    }

    /// Nothing: the requests end with their context.
    #[allow(clippy::unused_async)]
    pub async fn dispose(&self) -> Result<()> {
        Ok(())
    }
}

/// What a request got.
#[derive(Clone)]
pub struct APIResponse {
    url: String,
    status: u16,
    body: Vec<u8>,
}

impl std::fmt::Debug for APIResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("APIResponse")
            .field("url", &self.url)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

#[allow(clippy::missing_errors_doc, clippy::unused_async)]
impl APIResponse {
    /// The URL after the redirects.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Its status.
    pub const fn status(&self) -> u16 {
        self.status
    }

    /// Whether its status is from 200 to 299.
    pub const fn ok(&self) -> bool {
        self.status >= 200 && self.status < 300
    }

    /// Its body.
    pub async fn body(&self) -> Result<Vec<u8>> {
        Ok(self.body.clone())
    }

    /// Its body, which has to be UTF-8.
    pub async fn text(&self) -> Result<String> {
        String::from_utf8(self.body.clone())
            .map_err(|error| other(format!("Response body is not valid UTF-8: {error}")))
    }

    /// Its body, read as JSON.
    pub async fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body)
            .map_err(|error| other(format!("Failed to parse response JSON: {error}")))
    }

    /// Nothing: its body goes with it.
    pub async fn dispose(&self) -> Result<()> {
        Ok(())
    }
}

fn parse(url: &str) -> Result<Url> {
    Url::parse(url).map_err(|error| other(format!("Invalid URL {url:?}: {error}")))
}

fn set(headers: &mut header::HeaderMap, name: &str, value: &str) -> Result<()> {
    let bad = |error: String| other(format!("the header {name}: {error}"));
    let key = header::HeaderName::from_bytes(name.as_bytes()).map_err(|e| bad(e.to_string()))?;
    let value = header::HeaderValue::from_str(value).map_err(|e| bad(e.to_string()))?;
    headers.insert(key, value);
    Ok(())
}

/// The latest end that Playwright takes for a cookie, in the year 9999.
const LAST: f64 = 253_402_300_799.0;

/// A cookie of the engine in Playwright's words.
fn shared(cookie: &engine::Cookie) -> Cookie {
    let written = Cookie::new(&cookie.name, &cookie.value)
        .domain(&cookie.domain)
        .path(&cookie.path)
        .expires(cookie.expires)
        .http_only(cookie.http_only)
        .secure(cookie.secure);
    match &cookie.same_site {
        Some(same_site) => written.same_site(same_site),
        None => written,
    }
}

/// A cookie of Playwright for the engine, with the same demands.
fn own(cookie: &Cookie) -> Result<engine::Cookie> {
    let bad = |why: &str| Err(other(format!("the cookie {}: {why}", cookie.name)));
    if cookie.expires > LAST || (cookie.expires < 0.0 && cookie.expires != -1.0) {
        return bad("it needs a valid end, or -1 for none");
    }
    let (domain, path) = (cookie.domain.clone(), cookie.path.clone());
    let mut written = match &cookie.url {
        Some(_) if !domain.is_empty() || !path.is_empty() => {
            return bad("it has a URL, and a domain or a path");
        }
        Some(url) => {
            let url = parse(url)?;
            let Some(host) = url.host_str() else {
                return bad("its URL has no host");
            };
            let mut written = engine::Cookie::new(&cookie.name, &cookie.value, host);
            let path = url.path();
            written.path = path[..=path.rfind('/').unwrap_or_default()].to_owned();
            written.secure = url.scheme() == "https";
            written
        }
        None if domain.is_empty() || path.is_empty() => {
            return bad("it needs a URL, or a domain and a path");
        }
        None => {
            let mut written = engine::Cookie::new(&cookie.name, &cookie.value, domain);
            written.path = path;
            written.secure = cookie.secure;
            written
        }
    };
    written.expires = cookie.expires;
    written.http_only = cookie.http_only;
    written.same_site.clone_from(&cookie.same_site);
    Ok(written)
}

/// Whether a request to `url` carries the cookie.
fn is_for(cookie: &engine::Cookie, url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let path = url.path();
    let is_local = host == "localhost"
        || host.ends_with(".localhost")
        || host == "[::1]"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback());
    is_in(host, &cookie.domain)
        && path.strip_prefix(cookie.path.as_str()).is_some_and(|rest| {
            rest.is_empty() || cookie.path.ends_with('/') || rest.starts_with('/')
        })
        && (!cookie.secure || url.scheme() == "https" || is_local)
}

fn is_in(host: &str, domain: &str) -> bool {
    host == domain || (domain.starts_with('.') && format!(".{host}").ends_with(domain))
}

/// The cookie that a `Set-Cookie` header of `url` gives, or none for another site.
fn set_cookie(header: &str, url: &Url) -> Option<engine::Cookie> {
    let mut parts = header.split(';');
    let pair = parts.next().unwrap_or_default();
    let (name, value) = pair.split_once('=').unwrap_or(("", pair));
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty() && value.is_empty() {
        return None;
    }
    let host = url.host_str()?;
    let mut cookie = engine::Cookie::new(name, value, host);
    let path = url.path();
    cookie.path = match path.rfind('/') {
        Some(at) if at > 0 => path[..at].to_owned(),
        _ => "/".into(),
    };
    cookie.same_site = Some("Lax".into());
    let mut ends = None;
    for part in parts {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "expires" => {
                if let Some(at) = date(value) {
                    cookie.expires = at.clamp(0.0, LAST);
                }
            }
            "max-age" => {
                let digits = value.strip_prefix('-').unwrap_or(value);
                if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
                    let age = value.parse::<f64>().unwrap_or_default();
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
                    ends = Some(if age <= 0.0 {
                        0.0
                    } else {
                        (now.as_secs_f64() + age).min(LAST)
                    });
                }
            }
            "domain" if !value.is_empty() => {
                let value = value.to_lowercase();
                let is_wide = !value.starts_with('.') && value.contains('.');
                cookie.domain = if is_wide { format!(".{value}") } else { value };
            }
            "path" if value.starts_with('/') => value.clone_into(&mut cookie.path),
            "secure" => cookie.secure = true,
            "httponly" => cookie.http_only = true,
            "samesite" => {
                for known in ["None", "Lax", "Strict"] {
                    if value.eq_ignore_ascii_case(known) {
                        cookie.same_site = Some(known.into());
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(ends) = ends {
        cookie.expires = ends;
    }
    is_in(host, &cookie.domain).then_some(cookie)
}

/// The seconds since 1970 of `Wed, 21 Oct 2026 07:28:00 GMT`, with spaces or hyphens.
fn date(text: &str) -> Option<f64> {
    let mut parts = text
        .split([' ', ',', '-'])
        .filter(|part| !part.is_empty())
        .skip_while(|part| !part.starts_with(|first: char| first.is_ascii_digit()));
    let day: i64 = parts.next()?.parse().ok()?;
    let month = parts.next()?.get(..3)?.to_ascii_lowercase();
    let month = "janfebmaraprmayjunjulaugsepoctnovdec".find(&month)?;
    let month = i64::try_from(month / 3).ok()? + 1;
    let year: i64 = parts.next()?.parse().ok()?;
    let mut time = parts
        .next()?
        .split(':')
        .map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (time.next()??, time.next()??, time.next()??);
    // The days since 1970 of the calendar that began in March.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days =
        365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 719_469;
    Some((days * 86_400 + hour * 3600 + minute * 60 + second) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(header: &str) -> Option<engine::Cookie> {
        let url = Url::parse("http://shop.test/account/login").unwrap();
        set_cookie(header, &url)
    }

    #[test]
    fn a_header_gives_the_cookie_that_playwright_reads() {
        let cookie = given("session=a=b; expires=Wed, 21 Oct 2026 07:28:00 GMT; Max-Age=0; path=/; HttpOnly; samesite=strict").unwrap();
        assert_eq!(
            (cookie.name.as_str(), cookie.value.as_str()),
            ("session", "a=b")
        );
        assert_eq!(
            (cookie.path.as_str(), cookie.domain.as_str()),
            ("/", "shop.test")
        );
        assert!(cookie.http_only && !cookie.secure && cookie.expires == 0.0);
        assert_eq!(cookie.same_site.as_deref(), Some("Strict"));
        assert_eq!(given("a=1").unwrap().path, "/account");
        assert_eq!(given("a=1; path=x").unwrap().path, "/account");
        assert_eq!(given("a=1; domain=shop.test").unwrap().domain, ".shop.test");
        assert!(given("a=1; domain=other.test").is_none());
        assert!(given("; path=/").is_none());
    }

    #[test]
    fn a_date_is_read_in_the_ways_that_servers_write_it() {
        for text in [
            "Wed, 21 Oct 2026 07:28:00 GMT",
            "Wed, 21-Oct-2026 07:28:00 GMT",
        ] {
            assert_eq!(date(text), Some(1_792_567_680.0), "{text}");
        }
        assert_eq!(date("Thu, 01 Jan 1970 00:00:01 GMT"), Some(1.0));
        assert_eq!(date("Tue, 29 Feb 2028 00:00:00 GMT"), Some(1_835_395_200.0));
        assert_eq!(date("tomorrow"), None);
    }

    #[test]
    fn a_cookie_goes_only_where_it_is_for() {
        let is_sent = |domain: &str, path: &str, secure: bool, url: &str| {
            let mut cookie = engine::Cookie::new("a", "1", domain);
            cookie.path = path.into();
            cookie.secure = secure;
            is_for(&cookie, &Url::parse(url).unwrap())
        };
        assert!(is_sent("shop.test", "/", false, "http://shop.test/a"));
        assert!(is_sent(".shop.test", "/", false, "http://eu.shop.test/a"));
        assert!(is_sent("127.0.0.1", "/", true, "http://127.0.0.1:80/a"));
        assert!(is_sent("shop.test", "/a", false, "http://shop.test/a/b"));
        assert!(!is_sent("shop.test", "/", false, "http://eu.shop.test/a"));
        assert!(!is_sent(
            ".shop.test",
            "/",
            false,
            "http://othershop.test/a"
        ));
        assert!(!is_sent("shop.test", "/a", false, "http://shop.test/ab"));
        assert!(!is_sent("shop.test", "/", true, "http://shop.test/a"));
    }
}
