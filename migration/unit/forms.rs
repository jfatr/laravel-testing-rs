// Objects that a step makes itself: a request of Laravel, and a service of the application that the project has
// helpers for. backend.rs includes it, with the data in Rust.
use super::steps::{list_of, property};

/// The helpers of the project for the methods of a class: `Report->total`. It is made, or resolved from the
/// container, by its name.
fn has_helpers(class: &str) -> bool {
    let method = format!("{}->", short(class));
    info(class).is_err() && crate::helpers::helpers().iter().any(|(name, _)| name.starts_with(&method))
}

/// A property that is a case of an enum, as the object of a helper says in its `enums`: [name => class].
pub fn reads(properties: &[(String, Value)], name: &str) {
    let class = properties.iter().find(|(key, _)| key == "enums").and_then(|(_, enums)| enums.plain_entry(&text(name)).cloned());
    if let (Some(Text(class)), value) = (class, property(properties, name)) {
        data::objects::read(Some(&format!("enum:{}", String::from_utf8_lossy(&class))), value);
    }
}

pub fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    if let Some(made) = helper(&format!("{}::__construct", short(class))) {
        return made(args.to_vec()).map(Some);
    }
    Ok(has_helpers(class).then(|| object(class, vec![("arguments".into(), list_of(args.iter().cloned()))])))
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    match (name, args) {
        ("resolve" | "app", [Text(class)]) => {
            let class = String::from_utf8_lossy(class).into_owned();
            Ok(if class.contains('\\') && has_helpers(&class) { construct(&class, &[])? } else { None })
        }
        // The adapters of the steps, which only name the type of what they are given.
        ("filesystemAdapter", [disk]) => Ok(Some(disk.clone())),
        ("readLocalFile", [path]) => super::rust_backend::function("file_get_contents", vec![path.clone()]).map(Some),
        ("validator", [data, rules]) => validator(data, rules).map(Some),
        ("getrusage", []) => Ok(Some(usage())),
        _ => Ok(None),
    }
}

/// `getrusage()`: the time of the case, which PHP has a process for and here is a thread. The system's part counts
/// with the user's.
fn usage() -> Value {
    #[repr(C)]
    struct Time {
        seconds: i64,
        nanoseconds: i64,
    }
    extern "C" {
        fn clock_gettime(clock: i32, time: *mut Time) -> i32;
    }
    const OF_THE_THREAD: i32 = if cfg!(target_os = "macos") { 16 } else { 3 };
    let mut time = Time { seconds: 0, nanoseconds: 0 };
    // SAFETY: the clock writes one timespec, which has this shape on the 64-bit systems that the tests run on.
    unsafe { clock_gettime(OF_THE_THREAD, &mut time) };
    array![
        "ru_utime.tv_sec" => time.seconds,
        "ru_utime.tv_usec" => time.nanoseconds / 1000,
        "ru_stime.tv_sec" => 0,
        "ru_stime.tv_usec" => 0
    ]
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    match (class, name) {
        (HANDLED, "create") => request(args).map(Some),
        _ if short(class) == "Event" => events(name, args),
        _ if short(class) == "Validator" && name == "make" && args.len() == 2 => validator(&args[0], &args[1]).map(Some),
        _ if short(class) == "DB" && matches!((name, args), ("getDefaultConnection", [])) => super::rust_backend::read_config("database.default", None).map(Some),
        _ if short(class) == "DB" && matches!((name, args), ("getDatabaseName", [])) => database_name().map(Some),
        _ => Ok(None),
    }
}

fn database_name() -> Result<Value> {
    Ok(query_json("SELECT to_json(current_database())::text", Vec::new())?.into_iter().next().unwrap_or(Null))
}

/// The methods of the test case and of the objects of Laravel that no other module has.
pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if *target == Object(u64::MAX) {
        return match (name, args) {
            ("seed", []) => seed(&text("DatabaseSeeder")).map(|()| Some(target.clone())),
            ("seed", [Array(classes)]) => {
                for (_, class) in classes {
                    seed(class)?;
                }
                Ok(Some(target.clone()))
            }
            ("seed", [class]) => seed(class).map(|()| Some(target.clone())),
            _ => Ok(None),
        };
    }
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    Ok(match (class.as_str(), name, args) {
        (EVENT_FAKE, ..) => events(name, args)?,
        (facades::CONNECTION, "getDatabaseName", []) => Some(database_name()?),
        (VALIDATOR, "fails", []) => Some(Bool(!array_items(property(&properties, "errors").clone()).is_empty())),
        (VALIDATOR, "passes", []) => Some(Bool(array_items(property(&properties, "errors").clone()).is_empty())),
        (VALIDATOR, "errors" | "messages", []) => Some(object(ERRORS, vec![("errors".into(), property(&properties, "errors").clone())])),
        (ERRORS, "first", [key]) => Some(property(&properties, "errors").plain_entry(key).and_then(|of| of.plain_entry(&Int(0))).cloned().unwrap_or_else(|| text(""))),
        (ERRORS, "get", [key]) => Some(property(&properties, "errors").plain_entry(key).cloned().unwrap_or(list![])),
        (ERRORS, "has", [key]) => Some(Bool(property(&properties, "errors").plain_entry(key).is_some())),
        (ERRORS, "keys", []) => Some(list_of(array_items(property(&properties, "errors").clone()).into_iter().map(|(key, _)| key))),
        (ERRORS, "toArray" | "messages" | "getMessages", []) => Some(property(&properties, "errors").clone()),
        (ERRORS, "isEmpty", []) => Some(Bool(array_items(property(&properties, "errors").clone()).is_empty())),
        _ => None,
    })
}

/// `$this->seed(RolesSeeder::class)`: the seeder of the application in Rust, a function that has the name of the class.
fn seed(class: &Value) -> Result<()> {
    let class = string(class)?;
    let whole = snake(short(&class));
    let named = whole.strip_suffix("_seeder").unwrap_or(&whole).to_owned();
    // The default one needs no name.
    let mut names = vec![named.clone(), whole];
    if named == "database" {
        names.insert(0, String::new());
    }
    let mut unknown = String::new();
    for name in names {
        let command = text(format!("db:seed {name}").trim());
        let (code, said) = super::steps::run_command(&command, &list![], &[])?;
        if code == 0 {
            return Ok(());
        }
        if !said.contains("isn't defined") && !said.contains("no default seeder") {
            return Err(Box::new(Failed(format!("{class} failed: {said}"))));
        }
        unknown = said;
    }
    Err(format!("needs PHP (the application in Rust has no seeder for {}: {})", short(&class), unknown.lines().next().unwrap_or_default()).into())
}

fn snake(name: &str) -> String {
    let mut found = String::new();
    for (index, letter) in name.char_indices() {
        if letter.is_ascii_uppercase() && index > 0 {
            found.push('_');
        }
        found.push(letter.to_ascii_lowercase());
    }
    found
}

// --- A validator that no request makes ------------------------------------------------------

const VALIDATOR: &str = "Illuminate\\Validation\\Validator";
const ERRORS: &str = "Illuminate\\Support\\MessageBag";

/// `Validator::make($data, $rules)` of plain fields. A rule that is an object asks the project's helper
/// `TheRule->validate`, which gets it, the attribute and the value, and gives the message of a refusal or null.
fn validator(data: &Value, rules: &Value) -> Result<Value> {
    let mut errors = list![];
    for (field, rules) in array_items(rules.clone()) {
        let name = string(&field)?;
        if name.contains(['.', '*']) {
            return Err("needs PHP (a validator of nested fields)".into());
        }
        let rules: Vec<Value> = match rules {
            Text(_) => string(&rules)?.split('|').map(text).collect(),
            rules => array_items(rules).into_iter().map(|(_, rule)| rule).collect(),
        };
        let value = data.plain_entry(&field);
        let is_present = value.is_some_and(|value| match value {
            Null => false,
            Text(written) => !written.trim_ascii().is_empty(),
            Array(items) => !items.is_empty(),
            _ => true,
        });
        let mut messages = list![];
        for rule in rules {
            // Only `required` and those like it look at an empty value.
            let message = match (&rule, value) {
                (Text(_), value) => plain_rule(&string(&rule)?, &name, value.filter(|_| is_present))?,
                (_, Some(value)) if is_present => {
                    let class = plain_object(&rule).ok_or("needs PHP (a rule of a validator that is an object of PHP)")?.0;
                    let helper = helper(&format!("{}->validate", short(&class))).ok_or_else(|| format!("needs PHP (the rule {class}, without a helper)"))?;
                    match helper(vec![rule.clone(), field.clone(), value.clone()])? {
                        Null => None,
                        message => Some(string(&message)?),
                    }
                }
                _ => None,
            };
            if let Some(message) = message {
                append(&mut messages, text(&message))?;
            }
        }
        if !array_items(messages.clone()).is_empty() {
            errors.put(field, messages)?;
        }
    }
    Ok(object(VALIDATOR, vec![("errors".into(), errors)]))
}

/// The message of a rule that the value of a field doesn't follow; the value is None when it is empty.
fn plain_rule(rule: &str, field: &str, value: Option<&Value>) -> Result<Option<String>> {
    let (name, given) = rule.split_once(':').map_or((rule, None), |(name, given)| (name, Some(given)));
    let unknown = || Err(format!("needs PHP (the rule {rule:?} of a validator)").into());
    let Some(value) = value else {
        return match name {
            "required" => said("required", field, &[]),
            "nullable" | "string" | "boolean" | "array" | "max" | "url" | "regex" | "sometimes" => Ok(None),
            _ => unknown(),
        };
    };
    let follows = match (name, value) {
        ("required" | "nullable" | "sometimes", _) => true,
        ("string", value) => matches!(value, Text(_)),
        ("array", value) => matches!(value, Array(_)),
        ("boolean", value) => matches!(value, Bool(_) | Int(0 | 1)) || [text("0"), text("1")].contains(value),
        ("max", value @ Text(_)) => {
            let most = given.and_then(|most| most.parse::<usize>().ok()).ok_or("the rule max has a number")?;
            if string(value)?.chars().count() > most {
                return said("max.string", field, &[("max", &most.to_string())]);
            }
            true
        }
        ("regex", value @ Text(_)) => {
            super::rust_backend::function("preg_match", vec![text(given.unwrap_or_default()), value.clone()])? == Int(1)
        }
        ("url", value @ Text(_)) => {
            let address = string(value)?;
            let plain = |part: &str| part.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '.' | '/' | '_'));
            match address.split_once("://") {
                _ if address.contains(char::is_whitespace) => false,
                None => false,
                Some((scheme @ ("http" | "https"), rest)) if plain(rest) && rest.split('/').next().is_some_and(|host| host.contains('.') && !host.contains("..") && host.ends_with(|end: char| end.is_ascii_alphabetic())) => {
                    given.is_none_or(|schemes| schemes.split(',').any(|other| other == scheme))
                }
                // The expression of Laravel for the rest is long.
                Some(_) => return unknown(),
            }
        }
        _ => return unknown(),
    };
    if follows { Ok(None) } else { said(name, field, &[]) }
}

/// The message of the language files, with the name of the field as Laravel writes it.
fn said(rule: &str, field: &str, given: &[(&str, &str)]) -> Result<Option<String>> {
    let translated = |key: &str| super::rust_backend::function("__", vec![text(key)]);
    let own = translated(&format!("validation.custom.{field}.{}", rule.split('.').next().unwrap_or(rule)))?;
    let named = translated(&format!("validation.attributes.{field}"))?;
    let known = |value: &Value, key: &str| matches!(value, Text(_)) && string(value).is_ok_and(|value| !value.starts_with(key));
    if known(&own, "validation.custom") {
        return Err("needs PHP (a message of a validator for one field)".into());
    }
    let attribute = if known(&named, "validation.attributes") { string(&named)? } else { field.replace('_', " ") };
    let mut message = string(&translated(&format!("validation.{rule}"))?)?;
    if message.starts_with("validation.") {
        return Err(format!("needs PHP (the message {message} is in no language file)").into());
    }
    for (name, value) in given.iter().chain(&[("attribute", attribute.as_str())]) {
        message = message.replace(&format!(":{name}"), value);
    }
    Ok(Some(message))
}

// --- Requests that no one sends ---------------------------------------------------------

/// `Request::create($uri, $method, $parameters, $cookies, $files, $server, $content)`.
fn request(args: &[Value]) -> Result<Value> {
    let given = |at: usize| args.get(at).cloned().unwrap_or(Null);
    if [3, 4].iter().any(|at| !array_items(given(*at)).is_empty()) {
        return Err("needs PHP (Request::create() with cookies or files)".into());
    }
    let uri = string(&given(0))?;
    let method = if given(1) == Null { "GET".to_owned() } else { string(&given(1))?.to_ascii_uppercase() };
    let (scheme, rest) = uri.split_once("://").map_or(("http", None), |(scheme, rest)| (scheme, Some(rest)));
    let (host, address) = match rest {
        Some(rest) => rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len())),
        None => ("localhost", uri.as_str()),
    };
    let address = address.split('#').next().unwrap_or_default();
    let (path, asked) = address.split_once('?').unwrap_or((address, ""));
    let mut query = parse_query(asked);
    let mut sent = list![];
    // What reads takes the parameters as its query.
    let reads = !matches!(method.as_str(), "POST" | "PUT" | "DELETE" | "PATCH");
    for (name, value) in array_items(given(2)) {
        if reads { query.put(name, value)? } else { sent.put(name, value)? }
    }
    let mut headers = list![];
    let (mut address, mut port) = (text("127.0.0.1"), Null);
    for (name, value) in array_items(given(5)) {
        let name = string(&name)?;
        match name.strip_prefix("HTTP_").or_else(|| name.starts_with("CONTENT_").then_some(&*name)) {
            Some(header) => headers.put(text(&header.replace('_', "-").to_ascii_lowercase()), value)?,
            None if name == "REMOTE_ADDR" => address = value,
            None if name == "SERVER_PORT" => port = value,
            None => {}
        }
    }
    if !reads && method != "GET" && headers.plain_entry(&text("content-type")).is_none() {
        headers.put(text("content-type"), text("application/x-www-form-urlencoded"))?;
    }
    let path = path.trim_matches('/');
    let host = if port == Null { host.to_owned() } else { format!("{host}:{}", string(&port)?) };
    Ok(object(HANDLED, vec![
        ("method".into(), text(&method)),
        ("path".into(), text(if path.is_empty() { "/" } else { path })),
        ("query".into(), query),
        ("host".into(), text(&host)),
        ("scheme".into(), text(scheme)),
        ("sent".into(), sent),
        ("content".into(), if given(6) == Null { text("") } else { given(6) }),
        ("server headers".into(), headers),
        ("ip".into(), address),
        ("resolver".into(), Null),
    ]))
}

/// Whether the request says that its body is JSON.
fn is_json(properties: &[(String, Value)]) -> bool {
    property(properties, "server headers").plain_entry(&text("content-type")).and_then(|kind| string(kind).ok()).is_some_and(|kind| kind.contains("/json") || kind.contains("+json"))
}

/// The body as the request reads it: its JSON, or the fields of its form.
fn body_of(properties: &[(String, Value)]) -> Result<Value> {
    if !is_json(properties) {
        return Ok(property(properties, "sent").clone());
    }
    Ok(match parse_json(&bytes_of(property(properties, "content"))?) {
        Some(found @ Array(_)) => found,
        _ => list![],
    })
}

/// The methods of a request that `Request::create()` made; of another, None.
pub fn request_method(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    if !properties.iter().any(|(key, _)| key == "resolver") {
        return Ok(None);
    }
    let input = || -> Result<Value> {
        // The body comes before the query.
        let mut all = property(properties, "query").clone();
        if !matches!(property(properties, "method"), Text(method) if matches!(method.as_slice(), b"GET" | b"HEAD")) {
            for (key, value) in array_items(body_of(properties)?) {
                all.put(key, value)?;
            }
        }
        Ok(all)
    };
    let or_default = |found: Value, rest: &[Value]| if found == Null { rest.first().cloned().unwrap_or(Null) } else { found };
    Ok(Some(match (name, args) {
        ("setUserResolver", [resolver @ Callback(_)]) => {
            set_property(target, "resolver", resolver.clone());
            target.clone()
        }
        ("user", rest) if rest.len() <= 1 => match property(properties, "resolver") {
            Null => super::rust_backend::method(&super::rust_backend::function("auth", Vec::new())?, &Expr::Literal(Null), "user", Vec::new())?,
            resolver => invoke(resolver, vec![rest.first().cloned().unwrap_or(Null)])?,
        },
        ("header", [header, rest @ ..]) if rest.len() <= 1 => {
            let header = string(header)?.to_ascii_lowercase();
            or_default(property(properties, "server headers").plain_entry(&text(&header)).cloned().unwrap_or(Null), rest)
        }
        ("hasHeader", [header]) => Bool(property(properties, "server headers").plain_entry(&text(&string(header)?.to_ascii_lowercase())).is_some()),
        ("getContent", []) => property(properties, "content").clone(),
        ("ip", []) => property(properties, "ip").clone(),
        ("isJson", []) => Bool(is_json(properties)),
        ("all" | "input", []) => input()?,
        ("input", [key, rest @ ..]) if rest.len() <= 1 => or_default(descend(&input()?, &string(key)?), rest),
        ("json", []) => body_of(properties)?,
        ("fullUrl" | "getUri", []) if array_items(property(properties, "query").clone()).is_empty() => return request_method(target, properties, "url", &[]),
        ("url", []) => {
            let path = string(property(properties, "path"))?;
            text(format!("{}://{}/{}", string(property(properties, "scheme"))?, string(property(properties, "host"))?, path.trim_matches('/')).trim_end_matches('/'))
        }
        ("has" | "filled" | "string" | "str" | "integer" | "get", _) if *property(properties, "method") != text("GET") => {
            return Err(format!("needs PHP (->{name}() of a request with a body)").into());
        }
        _ => return Ok(None),
    }))
}

// --- Notifications that the application sends with jobs of its own ----------------------
//
// An application in Rust may send its notifications without those of laravel-rust: a job for each one, and a mail
// beside it. The project's helper `Notification::jobs` names those jobs, and `Notification::recorded` says which
// notifications of PHP the recorded ones are: it gets [job => its records] and gives a list of [notification,
// notifiable, channels, locale]. It reads the mails with `mails_of_notices`.

/// What Notification::fake() holds: the records of the queue before another fake took its place, and the mails.
pub struct Notices {
    before: Vec<laravel::queue::QueueFake>,
    mail: std::rc::Rc<laravel::mail::MailFake>,
}

/// The jobs that send notifications.
fn notice_jobs() -> Vec<&'static crate::app_jobs::AppJob> {
    let Some(helper) = helper("Notification::jobs") else { return Vec::new() };
    let names = helper(Vec::new()).map(array_items).unwrap_or_default();
    names.iter().filter_map(|(_, name)| jobs::app_job(&string(name).ok()?)).collect()
}

/// Whether the job, as the queue names it, sends a notification.
pub fn sends_notices(queued: &str) -> bool {
    notice_jobs().iter().any(|job| (job.queued_as)() == queued)
}

/// The jobs that a fake of only some takes too, once Notification::fake() was called.
pub fn jobs_of_notices() -> Vec<&'static crate::app_jobs::AppJob> {
    if FAKES.with_borrow(|fakes| fakes.notices.is_some()) { notice_jobs() } else { Vec::new() }
}

/// Before another fake of the queue takes the place of the one that has some notifications.
pub fn keep_notices(fakes: &mut Fakes) {
    if let (Some(notices), Some(queue)) = (&mut fakes.notices, fakes.queue.take()) {
        notices.before.push(queue);
    }
}

/// `Notification::fake()`: the jobs that send them are recorded and don't run, and the others do as before.
pub fn fake_notices() -> Result<()> {
    let jobs = notice_jobs();
    if jobs.is_empty() {
        return Ok(());
    }
    let (faked, mail) = FAKES.with_borrow_mut(|fakes| {
        fakes.notices = None;
        let taken = |selection: &Option<Selection>| selection.as_ref().map(|selection| (selection.only, selection.classes.is_empty()));
        ([taken(&fakes.pushed), taken(&fakes.bus)], fakes.mail.take())
    });
    let own = mail.is_some();
    let mail = match mail {
        Some(mail) => mail,
        None => std::rc::Rc::new(laravel::mail::fake()),
    };
    match faked {
        [None, None] => {
            let fake = jobs.into_iter().fold(laravel::queue::fake(), |fake, job| (job.only)(fake));
            FAKES.with_borrow_mut(|fakes| fakes.queue = Some(fake));
        }
        // The one that is there takes every job, or all but some.
        faked if faked.iter().flatten().all(|(only, _)| !only) => {}
        _ => return Err("needs PHP (Notification::fake() after Queue::fake() of some jobs)".into()),
    }
    FAKES.with_borrow_mut(|fakes| {
        fakes.notices = Some(Notices { before: Vec::new(), mail: mail.clone() });
        if own {
            fakes.mail = Some(mail);
        }
    });
    Ok(())
}

/// The mails that the application sent since Notification::fake(), for the project's helper.
pub fn mails_of_notices<T>(read: impl FnOnce(&laravel::mail::MailFake) -> T) -> Option<T> {
    FAKES.with_borrow(|fakes| fakes.notices.as_ref().map(|notices| read(&notices.mail)))
}

/// A notification that the application sent: [notification, notifiable, channels, locale].
struct Notice {
    class: String,
    parts: [Value; 4],
}

fn recorded_notices() -> Result<Vec<Notice>> {
    let told = helper("Notification::recorded").ok_or("needs PHP (the project has Notification::jobs, and no helper Notification::recorded)")?;
    let mut given = Vec::new();
    for job in notice_jobs() {
        let records = FAKES.with_borrow(|fakes| {
            let before = fakes.notices.iter().flat_map(|notices| notices.before.iter());
            before.chain(&fakes.queue).map(|fake| (job.recorded)(fake)).collect::<laravel::Result<Vec<_>>>()
        });
        let records = records.map_err(|error| error.to_string())?.into_iter().flatten();
        let records = records.map(|(fields, ..)| parse_json(fields.to_string().as_bytes()).ok_or("a job")).collect::<std::result::Result<Vec<_>, _>>()?;
        given.push((text(job.name.rsplit("::").next().unwrap_or(job.name)), list_of(records)));
    }
    let notice = |(_, one): (Value, Value)| -> Result<Notice> {
        let parts: Vec<Value> = array_items(one).into_iter().map(|(_, part)| part).collect();
        let parts: [Value; 4] = parts.try_into().map_err(|_| "a notification of Notification::recorded has four parts")?;
        let class = plain_object(&parts[0]).ok_or("a notification of Notification::recorded is an object")?.0;
        Ok(Notice { class: class.trim_start_matches('\\').to_owned(), parts })
    };
    array_items(told(vec![Array(given)])?).into_iter().map(notice).collect()
}

/// `Notification::assertSentTo()` and the others, of what the application sent with its own jobs.
pub fn notices(name: &str, args: &[Value]) -> Result<Option<Value>> {
    if FAKES.with_borrow(|fakes| fakes.notices.is_none()) {
        return Ok(None);
    }
    let sent = recorded_notices()?;
    let fail = |message: String| -> Result<Option<Value>> { Err(Box::new(Failed(format!("Notification::{name}(): {message}")))) };
    let counted = |count: usize, expected: &Value| {
        let expected = int_of(expected)?;
        if count as i64 == expected { Ok(Some(Null)) } else { fail(format!("{count} recorded, {expected} expected")) }
    };
    let same_class = |notice: &Notice, class: &str| {
        let class = class.trim_start_matches('\\');
        if class.contains('\\') { notice.class == class } else { short(&notice.class) == class }
    };
    let whose = |value: &Value| -> Result<(String, String)> {
        let found = model(value).ok_or_else(|| format!("needs PHP (Notification::{name}() of {}, which is no model)", shown(value)))?;
        Ok((found.class.trim_start_matches('\\').to_owned(), string(&key(value)?)?))
    };
    // Those of the class that reached the notifiable and that the callback takes.
    let reached = |notifiable: &Value, class: &str, filter: Option<&Value>| -> Result<Vec<Value>> {
        let who = whose(notifiable)?;
        let mut found = Vec::new();
        for notice in sent.iter().filter(|notice| same_class(notice, class)) {
            if whose(&notice.parts[1])? != who {
                continue;
            }
            let taken = match filter.filter(|filter| **filter != Null) {
                Some(filter) => invoke(filter, notice.parts.to_vec())?.truthy(),
                None => true,
            };
            if taken {
                found.push(notice.parts[0].clone());
            }
        }
        Ok(found)
    };
    let everyone = |notifiable: &Value| -> Result<Vec<Value>> {
        match notifiable {
            Array(items) if items.is_empty() => Err(Box::new(Failed(format!("Notification::{name}(): No notifiable given.")))),
            Array(items) => Ok(items.iter().map(|(_, one)| one.clone()).collect()),
            one => Ok(vec![one.clone()]),
        }
    };
    // `assertSentTo($user, fn (InvoicePaid $notification) => ...)`: the class is the type of the parameter.
    let typed;
    let args = match (name, args) {
        ("assertSentTo" | "assertNotSentTo", [notifiable, filter @ Callback(id)]) => {
            let class = id.checked_sub(CLOSURES).and_then(|index| STATE.with_borrow(|state| state.closures.get(index).and_then(|closure| closure.params.first()).map(|param| text(param.kind.trim_start_matches('\\')))));
            typed = [notifiable.clone(), class.ok_or_else(|| format!("needs PHP (Notification::{name}() with a callable without a type)"))?, filter.clone()];
            typed.as_slice()
        }
        _ => args,
    };
    match (name, args) {
        ("assertSentTo", [notifiable, class, times @ Int(_)]) | ("assertSentToTimes", [notifiable, class, times]) => counted(reached(notifiable, &string(class)?, None)?.len(), times),
        ("assertSentToTimes" | "assertSentToOnce", [notifiable, class]) => counted(reached(notifiable, &string(class)?, None)?.len(), &Int(1)),
        ("assertSentTo" | "assertNotSentTo", [notifiable, class, filter @ ..]) if filter.len() <= 1 => {
            let class = string(class)?;
            for one in everyone(notifiable)? {
                let count = reached(&one, &class, filter.first())?.len();
                if (count > 0) != (name == "assertSentTo") {
                    let (_, who) = whose(&one)?;
                    return fail(format!("{count} {} like that reached {who}; sent: {}", short(&class), sent.iter().map(|notice| short(&notice.class)).collect::<Vec<_>>().join(", ")));
                }
            }
            Ok(Some(Null))
        }
        ("sent", [notifiable, class, filter @ ..]) if filter.len() <= 1 => Ok(Some(list_of(reached(notifiable, &string(class)?, filter.first())?))),
        ("hasSent", [notifiable, class]) => Ok(Some(Bool(!reached(notifiable, &string(class)?, None)?.is_empty()))),
        ("assertNothingSent", []) if sent.is_empty() => Ok(Some(Null)),
        ("assertNothingSent", []) => fail(format!("sent {}", sent.iter().map(|notice| short(&notice.class)).collect::<Vec<_>>().join(", "))),
        ("assertNothingSentTo", [notifiable]) => {
            for one in everyone(notifiable)? {
                let who = whose(&one)?;
                for notice in &sent {
                    if whose(&notice.parts[1])? == who {
                        return fail(format!("{} reached {}", short(&notice.class), who.1));
                    }
                }
            }
            Ok(Some(Null))
        }
        ("assertSentTimes", [class, times]) => {
            let class = string(class)?;
            counted(sent.iter().filter(|notice| same_class(notice, &class)).count(), times)
        }
        ("assertCount", [count]) => counted(sent.len(), count),
        // [class of the notifiable => [its key => [class of the notification => [what was sent]]]]
        ("sentNotifications", []) => {
            let mut all = list![];
            for notice in &sent {
                let (class, id) = whose(&notice.parts[1])?;
                let [notification, notifiable, channels, locale] = notice.parts.clone();
                let entry = array!["notification" => notification, "channels" => channels, "notifiable" => notifiable, "locale" => locale];
                let kind = text(&notice.class);
                let mut of_class = all.plain_entry(&text(&class)).cloned().unwrap_or(list![]);
                let mut of_one = of_class.plain_entry(&text(&id)).cloned().unwrap_or(list![]);
                let mut of_kind = of_one.plain_entry(&kind).cloned().unwrap_or(list![]);
                append(&mut of_kind, entry)?;
                of_one.put(kind, of_kind)?;
                of_class.put(text(&id), of_one)?;
                all.put(text(&class), of_class)?;
            }
            Ok(Some(all))
        }
        _ => Err(format!("needs PHP (Notification::{name}() with these arguments)").into()),
    }
}

// --- Events that the application dispatches ---------------------------------------------------
//
// Only the project knows which event of its application each class of PHP is. Its helper `Event::recorded` reads them
// with `events_of` and gives a list of [class, event], in the order that they were dispatched in.

/// What Event::fake() holds, and the classes that it takes: all without any.
pub struct Events {
    fake: std::rc::Rc<laravel::event::EventFake>,
    only: bool,
    classes: Vec<String>,
}

const EVENT_FAKE: &str = "Illuminate\\Support\\Testing\\Fakes\\EventFake";

/// The events that the application dispatched since Event::fake(), for the project's helper.
pub fn events_of<T>(read: impl FnOnce(&laravel::event::EventFake) -> T) -> Option<T> {
    let fake = FAKES.with_borrow(|fakes| fakes.events.as_ref().map(|events| events.fake.clone()));
    fake.map(|fake| read(&fake))
}

fn events(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some(told) = helper("Event::recorded") else { return Ok(None) };
    if matches!(name, "fake" | "fakeExcept") {
        let classes = match args {
            [] | [Null] => Vec::new(),
            [Array(classes)] => classes.iter().map(|(_, class)| string(class)).collect::<Result<Vec<_>>>()?,
            [class @ Text(_)] => vec![string(class)?],
            _ => return Ok(None),
        };
        // The one before goes first: a fake gives way to the one that it found.
        drop(FAKES.with_borrow_mut(|fakes| fakes.events.take()));
        let fake = std::rc::Rc::new(laravel::event::fake());
        let events = Events { fake, only: name == "fake" && !classes.is_empty(), classes };
        FAKES.with_borrow_mut(|fakes| fakes.events = Some(events));
        return Ok(None);
    }
    let Some((only, classes)) = FAKES.with_borrow(|fakes| fakes.events.as_ref().map(|events| (events.only, events.classes.clone()))) else { return Ok(None) };
    if name == "getFacadeRoot" {
        return Ok(Some(object(EVENT_FAKE, Vec::new())));
    }
    let own = |class: &str, other: &str| class.trim_start_matches('\\') == other.trim_start_matches('\\');
    let mut recorded = Vec::new();
    for (_, one) in array_items(told(Vec::new())?) {
        let [(_, class), (_, event)] = array_items(one).try_into().map_err(|_| "an event of Event::recorded has its class and itself")?;
        let class = string(&class)?;
        if classes.iter().any(|other| own(&class, other)) == only || classes.is_empty() {
            recorded.push((class, event));
        }
    }
    let matching = |class: &Value, filter: Option<&Value>| -> Result<Vec<Value>> {
        let class = string(class)?;
        if !classes.is_empty() && classes.iter().any(|other| own(&class, other)) != only {
            return Err(format!("needs PHP (Event::{name}() of {}, which Event::fake() lets through)", short(&class)).into());
        }
        let mut found = Vec::new();
        for (_, event) in recorded.iter().filter(|(other, _)| own(&class, other)) {
            let taken = match filter.filter(|filter| **filter != Null) {
                Some(filter) => invoke(filter, vec![event.clone()])?.truthy(),
                None => true,
            };
            if taken {
                found.push(event.clone());
            }
        }
        Ok(found)
    };
    let fail = |message: String| -> Result<Option<Value>> { Err(Box::new(Failed(format!("Event::{name}(): {message}")))) };
    let counted = |count: usize, expected: i64| if count as i64 == expected { Ok(Some(Null)) } else { fail(format!("{count} dispatched, {expected} expected")) };
    match (name, args) {
        ("assertDispatched", [class, Int(times)]) | ("assertDispatchedTimes", [class, Int(times)]) => counted(matching(class, None)?.len(), *times),
        ("assertDispatchedTimes" | "assertDispatchedOnce", [class]) => counted(matching(class, None)?.len(), 1),
        ("assertDispatched" | "assertNotDispatched", [class @ Text(_), filter @ ..]) if filter.len() <= 1 => {
            let count = matching(class, filter.first())?.len();
            if (count > 0) == (name == "assertDispatched") {
                return Ok(Some(Null));
            }
            fail(format!("{count} {} like that; dispatched: {}", short(&string(class)?), recorded.iter().map(|(class, _)| short(class)).collect::<Vec<_>>().join(", ")))
        }
        ("assertNothingDispatched", []) if recorded.is_empty() => Ok(Some(Null)),
        ("assertNothingDispatched", []) => fail(format!("dispatched {}", recorded.iter().map(|(class, _)| short(class)).collect::<Vec<_>>().join(", "))),
        ("hasDispatched", [class]) => Ok(Some(Bool(!matching(class, None)?.is_empty()))),
        // What a listener gets: the event alone.
        ("dispatched", [class, filter @ ..]) if filter.len() <= 1 => Ok(Some(list_of(matching(class, filter.first())?.into_iter().map(|event| list![event])))),
        _ => Ok(None),
    }
}
