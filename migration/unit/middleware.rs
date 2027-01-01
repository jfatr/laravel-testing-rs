// The middleware that a test leaves out of its requests, and that it gives to a route of its own. The application in
// Rust keeps all of its middleware: what one of Laravel does is known, so a request that it would have let through as it
// was is answered the same without it. Compiled inside backend.rs.

/// What a middleware does to a request.
#[derive(Clone, Copy, Debug)]
enum Does {
    /// Nothing that a test sees.
    Nothing,
    /// It refuses some, with one of these statuses, and leaves the others as they are.
    Refuses(&'static [i64]),
    /// The same, for who isn't signed in.
    Signs,
    /// It changes the texts that have spaces around them or nothing in them.
    Texts,
    /// It reads the headers of a proxy.
    Proxies,
    /// It runs what the application deferred.
    Defers,
    /// It gives the action the models that its parameters name.
    Binds,
    /// It begins the session, and sends its cookies.
    Session,
}

/// Those of Laravel, and of the packages whose middleware only refuses.
const KNOWN: &[(&str, Does)] = &[
    ("Illuminate\\Auth\\Middleware\\Authenticate", Does::Signs),
    ("Illuminate\\Auth\\Middleware\\Authorize", Does::Refuses(&[401, 403, 404])),
    ("Illuminate\\Auth\\Middleware\\EnsureEmailIsVerified", Does::Refuses(&[302, 403, 409])),
    ("Illuminate\\Auth\\Middleware\\RequirePassword", Does::Refuses(&[302, 423])),
    ("Illuminate\\Cookie\\Middleware\\AddQueuedCookiesToResponse", Does::Session),
    ("Illuminate\\Cookie\\Middleware\\EncryptCookies", Does::Session),
    ("Illuminate\\Foundation\\Http\\Middleware\\ConvertEmptyStringsToNull", Does::Texts),
    ("Illuminate\\Foundation\\Http\\Middleware\\InvokeDeferredCallbacks", Does::Defers),
    ("Illuminate\\Foundation\\Http\\Middleware\\PreventRequestForgery", Does::Session),
    ("Illuminate\\Foundation\\Http\\Middleware\\PreventRequestsDuringMaintenance", Does::Refuses(&[503])),
    ("Illuminate\\Foundation\\Http\\Middleware\\TrimStrings", Does::Texts),
    ("Illuminate\\Foundation\\Http\\Middleware\\ValidateCsrfToken", Does::Session),
    ("Illuminate\\Foundation\\Http\\Middleware\\ValidatePostSize", Does::Refuses(&[413])),
    ("Illuminate\\Foundation\\Http\\Middleware\\VerifyCsrfToken", Does::Session),
    ("Illuminate\\Http\\Middleware\\HandleCors", Does::Nothing),
    ("Illuminate\\Http\\Middleware\\TrustProxies", Does::Proxies),
    ("Illuminate\\Http\\Middleware\\ValidatePathEncoding", Does::Refuses(&[400])),
    ("Illuminate\\Http\\Middleware\\ValidatePostSize", Does::Refuses(&[413])),
    ("Illuminate\\Routing\\Middleware\\SubstituteBindings", Does::Binds),
    ("Illuminate\\Routing\\Middleware\\ThrottleRequests", Does::Refuses(&[429])),
    ("Illuminate\\Routing\\Middleware\\ThrottleRequestsWithRedis", Does::Refuses(&[429])),
    ("Illuminate\\Routing\\Middleware\\ValidateSignature", Does::Refuses(&[403])),
    ("Illuminate\\Session\\Middleware\\StartSession", Does::Session),
    ("Illuminate\\View\\Middleware\\ShareErrorsFromSession", Does::Session),
    ("Laravel\\Sanctum\\Http\\Middleware\\CheckAbilities", Does::Refuses(&[401, 403])),
    ("Laravel\\Sanctum\\Http\\Middleware\\CheckForAnyAbility", Does::Refuses(&[401, 403])),
    ("Spatie\\Permission\\Middleware\\PermissionMiddleware", Does::Refuses(&[401, 403])),
    ("Spatie\\Permission\\Middleware\\RoleMiddleware", Does::Refuses(&[401, 403])),
    ("Spatie\\Permission\\Middleware\\RoleOrPermissionMiddleware", Does::Refuses(&[401, 403])),
];

/// What the test left out.
#[derive(Clone, Default)]
pub struct Without {
    all: bool,
    classes: Vec<String>,
}

impl Without {
    fn is_empty(&self) -> bool {
        !self.all && self.classes.is_empty()
    }

    fn said(&self) -> String {
        format!("$this->withoutMiddleware({})", if self.all { String::new() } else { self.classes.iter().map(|class| short(class)).collect::<Vec<_>>().join(", ") })
    }
}

fn classes(given: &Value) -> Result<Vec<String>> {
    let named = |class: &Value| string(class).map(|class| class.trim_start_matches('\\').to_owned());
    match given {
        Array(classes) => classes.iter().map(|(_, class)| named(class)).collect(),
        class => Ok(vec![named(class)?]),
    }
}

/// `$this->withoutMiddleware($classes)`.
pub fn leave_out(given: Option<&Value>) -> Result<()> {
    let given = given.filter(|given| **given != Null).map(classes).transpose()?;
    STATE.with_borrow_mut(|state| match given {
        None => state.without.all = true,
        Some(classes) => state.without.classes.extend(classes),
    });
    Ok(())
}

/// `$this->withMiddleware($classes)`.
pub fn put_back(given: Option<&Value>) -> Result<()> {
    let given = given.filter(|given| **given != Null).map(classes).transpose()?;
    STATE.with_borrow_mut(|state| match given {
        None => state.without.all = false,
        Some(classes) => state.without.classes.retain(|class| !classes.contains(class)),
    });
    Ok(())
}

/// `class:parameters`, or `child=class` for one of the application that changes nothing of it.
fn parts(written: &str) -> (&str, &str, &str) {
    let (class, parameters) = written.split_once(':').unwrap_or((written, ""));
    let (name, parent) = class.split_once('=').unwrap_or((class, class));
    (name, parent, parameters)
}

fn does(class: &str) -> Option<Does> {
    KNOWN.iter().find(|(known, _)| *known == class).map(|(_, does)| *does)
}

/// Whether Laravel would change a text: with what is no letter, number or sign at one of its ends, or with nothing in it.
fn is_changed(value: &Value) -> bool {
    let is_kept = |letter: Option<char>| letter.is_some_and(|letter| letter.is_ascii_graphic() || letter.is_alphanumeric());
    match value {
        Text(bytes) => std::str::from_utf8(bytes).map_or(true, |text| !is_kept(text.chars().next()) || !is_kept(text.chars().next_back())),
        Array(items) => items.iter().any(|(_, item)| is_changed(item)),
        _ => false,
    }
}

/// A request without some of the middleware of its route.
pub struct Left {
    said: String,
    refusals: Vec<(String, &'static [i64])>,
}

/// Before a request: whether what the test left out of it can be told.
pub fn left_out(method: &str, uri: &str, body: &Value, headers: &Value) -> Result<Option<Left>> {
    let without = STATE.with_borrow(|state| state.without.clone());
    if without.is_empty() {
        return Ok(None);
    }
    if let Some(helper) = helper("TestCase::withoutMiddleware") {
        if helper(vec![if without.all { Null } else { Array(without.classes.iter().enumerate().map(|(at, class)| (Int(at as i64), text(class))).collect()) }])?.truthy() {
            return Ok(None);
        }
    }
    let said = without.said();
    let asked = format!("{method} {}", super::routes::path_of(uri));
    let why = |why: String| -> Box<dyn std::error::Error> { format!("needs PHP ({said}: {why})").into() };
    let Some(through) = super::routes::through(method, uri) else { return Err(why(format!("the route of {asked} can't be told"))) };
    let has_header = |wanted: &[&str]| matches!(headers, Array(headers) if headers.iter().any(|(name, _)| string(name).is_ok_and(|name| wanted.iter().any(|wanted| name.to_ascii_lowercase().starts_with(wanted)))));
    let mut left = Left { said: said.clone(), refusals: Vec::new() };
    for written in crate::app_facts::EVERYWHERE.iter().chain(through) {
        let (name, class, parameters) = parts(written);
        if name.starts_with("//") || !without.all && !without.classes.iter().any(|left| left == name) {
            continue;
        }
        let Some(does) = does(class) else {
            return Err(why(format!("{asked} goes through {name}, and laravel-rust leaves no middleware out of a test: a helper `TestCase::withoutMiddleware` can")));
        };
        match does {
            Does::Nothing => {}
            Does::Refuses(statuses) => left.refusals.push((short(name).to_owned(), statuses)),
            Does::Signs => {
                if STATE.with_borrow(|state| state.actor.is_none()) && (has_header(&["authorization"]) || super::facades::remembered()?.is_some()) {
                    return Err(why(format!("{name}{} is what signs in who sends {asked}", if parameters.is_empty() { String::new() } else { format!(":{parameters}") })));
                }
                left.refusals.push((short(name).to_owned(), &[302, 401]));
            }
            Does::Texts => {
                let query = uri.split_once('?').map_or(list![], |(_, query)| parse_query(query));
                if is_changed(body) || is_changed(&query) {
                    return Err(why(format!("{} would change a text of {asked}, and the application in Rust does", short(name))));
                }
            }
            Does::Proxies if has_header(&["x-forwarded", "forwarded"]) => return Err(why(format!("{asked} has headers of a proxy"))),
            Does::Proxies => {}
            Does::Defers if crate::app_facts::DEFERS => return Err(why("the application defers what PHP then never runs".to_owned())),
            Does::Defers => {}
            Does::Binds if through.contains(&"//bound") => return Err(why(format!("{asked} takes a model of its address, which PHP then gives empty"))),
            Does::Binds => {}
            Does::Session => return Err(why(format!("the route of {asked} then has no session, and the application in Rust keeps it"))),
        }
    }
    Ok(Some(left))
}

impl Left {
    /// A refusal is that of the middleware, or may be.
    pub fn answered(&self, status: i64) -> Result<()> {
        match self.refusals.iter().find(|(_, statuses)| statuses.contains(&status)) {
            Some((name, _)) => Err(format!("needs PHP ({}: the application in Rust answered {status}, as its {name} does)", self.said).into()),
            None => Ok(()),
        }
    }
}

/// The middleware that a route of the test has, before its closure answers. Whether it has one of the session.
pub fn passes(names: &[String]) -> Result<bool> {
    let mut has_session = false;
    for name in names {
        let (alias, parameters) = name.split_once(':').unwrap_or((name, ""));
        let classes: Vec<&str> = match crate::app_facts::MIDDLEWARE.iter().find(|(known, _)| *known == alias) {
            Some((_, classes)) => classes.to_vec(),
            None => vec![alias.trim_start_matches('\\')],
        };
        for written in classes {
            let (own, class, given) = parts(written);
            let parameters = if given.is_empty() { parameters } else { given };
            match does(class) {
                Some(Does::Nothing | Does::Texts | Does::Proxies | Does::Binds) => {}
                Some(Does::Session) => has_session = true,
                Some(Does::Signs) => {
                    let is_known = |guard: &str| matches!(guard, "" | "web" | "sanctum") || read_config("auth.defaults.guard", None).is_ok_and(|default| default == text(guard));
                    if STATE.with_borrow(|state| state.actor.is_none()) || !parameters.split(',').any(is_known) {
                        return Err(format!("needs PHP (->middleware(\"{name}\") of a route of the test, for who isn't signed in)").into());
                    }
                }
                _ => return Err(format!("needs PHP (->middleware(\"{name}\") of a route of the test: {} runs only around the routes that the application in Rust was made with)", short(own)).into()),
            }
        }
    }
    Ok(has_session)
}

/// The names that `->middleware()` takes: a text, several, or a list.
pub fn names(args: &[Value]) -> Result<Vec<String>> {
    let mut all = Vec::new();
    for given in args {
        match given {
            Text(_) | Array(_) => all.extend(classes(given)?),
            _ => return Err("needs PHP (->middleware() of a route of the test, with a function)".into()),
        }
    }
    Ok(all)
}
