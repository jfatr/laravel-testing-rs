// Objects that a step makes itself: a request of Laravel, and a service of the application that the project has
// helpers for. backend.rs includes it, with the data in Rust.
use super::steps::{list_of, property};

/// A contextual binding that a step is writing: `app()->when(Service::class)`.
const BINDING: &str = "Illuminate\\Container\\ContextualBindingBuilder";

/// The helpers of the project for the methods of a class: `Report->total`. It is made, or resolved from the
/// container, by its name.
fn has_helpers(class: &str) -> bool {
    let method = format!("{}->", short(class));
    info(class).is_err() && super::rust_backend::helpers().iter().any(|(name, _)| name.starts_with(&method))
}

/// Notes what a property of an object is: a case of an enum or a date, as the object of a helper says in its `enums`:
/// [name => class, name => `datetime`]. The property of a data class says it by its type.
pub fn reads(class: &str, properties: &[(String, Value)], name: &str) {
    // When a job is to run is a date, as whoever sent it gave it.
    if name == "delay" && class.contains("\\Jobs\\") && matches!(property(properties, name), Text(_)) {
        data::objects::read(Some("datetime"), property(properties, name));
    }
    if let Some(of) = super::laravel_data::enum_of(class, name) {
        data::objects::read(Some(&format!("enum:{of}")), property(properties, name));
    }
    let class = properties.iter().find(|(key, _)| key == "enums").and_then(|(_, enums)| enums.plain_entry(&text(name)).cloned());
    if let (Some(Text(class)), value) = (class, property(properties, name)) {
        let class = String::from_utf8_lossy(&class);
        let cast = if class == "datetime" { class.into_owned() } else { format!("enum:{class}") };
        data::objects::read(Some(&cast), value);
        return;
    }
}

pub fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    if let Some(made) = helper(&format!("{}::__construct", short(class))) {
        return made(args.to_vec()).map(Some);
    }
    // What a double of the client answers: the same as the fake of `Http` does.
    match (class, args) {
        ("GuzzleHttp\\Psr7\\Response", _) if args.len() <= 3 => {
            let given = |index: usize, other: Value| args.get(index).cloned().unwrap_or(other);
            return Ok(Some(array!["__http_response" => list![given(2, Null), given(0, Int(200)), given(1, list![])]]));
        }
        ("GuzzleHttp\\Exception\\ConnectException", args) => return facades::static_call("Http", "failedConnection", &args[..args.len().min(1)]),
        ("GuzzleHttp\\Psr7\\Request", [_, _, ..]) => {
            return Ok(Some(object(class, vec![("getMethod()".into(), args[0].clone()), ("getUri()".into(), object(URI, vec![("address".into(), args[1].clone())]))])));
        }
        _ => {}
    }
    // What the evaluator makes itself, before an object that only keeps its arguments: the objects of Laravel stay the
    // ones of the steps, though a project has helpers for some of their methods.
    if let Some(value) = steps::construct(class, args)? {
        return Ok(Some(value));
    }
    Ok(has_helpers(class).then(|| object(class, vec![("arguments".into(), list_of(args.iter().cloned()))])))
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    match (name, args) {
        ("resolve" | "app", [Text(class)]) => {
            let class = String::from_utf8_lossy(class).into_owned();
            if class.trim_start_matches('\\') == jobs::CHANNELS {
                return Ok(Some(object(jobs::CHANNELS, Vec::new())));
            }
            Ok(if class.contains('\\') && has_helpers(&class) && helper(&format!("{}::resolve", short(&class))).is_none() { construct(&class, &[])? } else { None })
        }
        // The one that the test put in the container.
        ("request", []) => current_request(),
        ("request", [keys @ Array(_)]) => current_request()?.map(|request| super::rust_backend::method(&request, &Expr::Literal(Null), "only", vec![keys.clone()])).transpose(),
        ("request", [key @ Text(_), rest @ ..]) if rest.len() <= 1 => {
            let Some(request) = current_request()? else { return Ok(None) };
            let of = |name: &str| super::rust_backend::method(&request, &Expr::Literal(Null), name, vec![key.clone()]);
            let found = match of("input")? {
                Null => of("route")?,
                found => found,
            };
            Ok(Some(match (found, rest) {
                (Null, [default @ Callback(_)]) => invoke(default, Vec::new())?,
                (Null, [default]) => default.clone(),
                (found, _) => found,
            }))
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
        _ if short(class) == "Str" && name == "is" && args.len() == 2 => {
            let patterns = if let Array(patterns) = &args[0] { patterns.iter().map(|(_, pattern)| pattern.clone()).collect() } else { vec![args[0].clone()] };
            let value = string(&args[1])?;
            for pattern in patterns {
                if like_star(&string(&pattern)?, &value) {
                    return Ok(Some(Bool(true)));
                }
            }
            Ok(Some(Bool(false)))
        }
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
        // `app()->when(Service::class)->needs(Client::class)->give(fn)`: the double goes to the helper of the project
        // `Service::given`, which puts it where the application in Rust asks for the same.
        (steps::APPLICATION, "when", [class @ Text(_)]) => Some(object(BINDING, vec![("class".into(), class.clone())])),
        (BINDING, "needs", [needed]) => {
            let mut properties = properties.clone();
            properties.push(("needs".into(), needed.clone()));
            Some(object(BINDING, properties))
        }
        (BINDING, "give", [given]) => {
            let class = string(property(&properties, "class"))?;
            let needed = property(&properties, "needs").clone();
            let Some(put) = helper(&format!("{}::given", short(&class))) else {
                return Err(format!("needs PHP (the container gives {} its own {})", short(&class), short(&string(&needed)?)).into());
            };
            let given = if let Callback(_) = given { invoke(given, Vec::new())? } else { given.clone() };
            put(vec![needed, given])?;
            Some(Null)
        }
        (HEADERS, name, args) => header_method(&properties, name, args)?,
        (ATTRIBUTES, name, args) => attribute_method(&properties, name, args)?,
        (facades::CONNECTION, "getDatabaseName", []) => Some(database_name()?),
        (MESSAGE, "to" | "cc" | "bcc", [addresses]) => {
            let more = match addresses {
                Array(items) => items.iter().map(|(_, address)| address.clone()).collect(),
                address => vec![address.clone()],
            };
            if more.iter().any(|address| !matches!(address, Text(_))) {
                return Err("needs PHP (an address of a message that is not a text)".into());
            }
            let known = array_items(property(&properties, name).clone()).into_iter().map(|(_, address)| address);
            set_property(target, name, list_of(known.chain(more)));
            Some(target.clone())
        }
        (MESSAGE, "subject", [subject]) => {
            set_property(target, name, subject.clone());
            Some(target.clone())
        }
        (MAILER, "getSymfonyTransport", []) => Some(object(TRANSPORT, Vec::new())),
        (TRANSPORT, "messages", []) => Some(list_of(STATE.with_borrow(|state| state.sent_mails.clone()))),
        (SENT, "getOriginalMessage", []) => Some(target.clone()),
        (SENT, "getTo" | "getCc", []) => Some(property(&properties, name).clone()),
        (ADDRESS, "getAddress", []) => Some(property(&properties, "address").clone()),
        (VALIDATOR, "fails", []) => Some(Bool(!array_items(property(&properties, "errors").clone()).is_empty())),
        (VALIDATOR, "passes", []) => Some(Bool(array_items(property(&properties, "errors").clone()).is_empty())),
        (VALIDATOR, "errors" | "messages" | "getMessageBag", []) => Some(object(ERRORS, vec![("errors".into(), property(&properties, "errors").clone())])),
        (ERRORS, "first", [key]) => Some(property(&properties, "errors").plain_entry(key).and_then(|of| of.plain_entry(&Int(0))).cloned().unwrap_or_else(|| text(""))),
        (ERRORS, "get", [key]) => Some(property(&properties, "errors").plain_entry(key).cloned().unwrap_or(list![])),
        (ERRORS, "has", [key]) => Some(Bool(property(&properties, "errors").plain_entry(key).is_some())),
        (ERRORS, "keys", []) => Some(list_of(array_items(property(&properties, "errors").clone()).into_iter().map(|(key, _)| key))),
        (ERRORS, "toArray" | "messages" | "getMessages", []) => Some(property(&properties, "errors").clone()),
        (ERRORS, "isEmpty", []) => Some(Bool(array_items(property(&properties, "errors").clone()).is_empty())),
        _ => None,
    })
}

const MESSAGE: &str = "Illuminate\\Mail\\Message";
const MAILER: &str = "Illuminate\\Mail\\Mailer";
const TRANSPORT: &str = "Illuminate\\Mail\\Transport\\ArrayTransport";
const SENT: &str = "Symfony\\Component\\Mailer\\SentMessage";
const ADDRESS: &str = "Symfony\\Component\\Mime\\Address";

/// `Mail::raw($text, fn ($message) => ...)` without a fake, and what its transport got. The helper `Mail::deliver` of
/// the project gives the message [to, cc, bcc, subject, text] to the application in Rust, and answers the [to, cc] that
/// went out, or null for a message that it kept.
#[cfg(not(php_application))]
pub fn mail(name: &str, args: &[Value]) -> Result<Value> {
    match (name, args) {
        ("mailer", []) => Ok(object(MAILER, Vec::new())),
        ("raw", [body, write @ Callback(_)]) => {
            let parts = ["to", "cc", "bcc"].map(|part| (part.to_owned(), list![]));
            let message = object(MESSAGE, parts.into_iter().chain([("subject".to_owned(), text(""))]).collect());
            invoke(write, vec![message.clone()])?;
            let written = plain_object(&message).map(|(_, written)| written).unwrap_or_default();
            let given = written.into_iter().chain([("text".to_owned(), body.clone())]).map(|(part, value)| (text(&part), value)).collect();
            let deliver = helper("Mail::deliver").ok_or("needs PHP (Mail::raw() without a helper Mail::deliver)")?;
            let went = deliver(vec![Array(given)])?;
            if went != Null {
                let addresses = |part: &str| {
                    let listed = array_items(went.plain_entry(&text(part)).cloned().unwrap_or(list![]));
                    list_of(listed.into_iter().map(|(_, address)| object(ADDRESS, vec![("address".into(), address)])))
                };
                let sent = object(SENT, vec![("getTo".into(), addresses("to")), ("getCc".into(), addresses("cc"))]);
                STATE.with_borrow_mut(|state| state.sent_mails.push(sent));
            }
            Ok(Null)
        }
        _ => Err(format!("needs PHP (Mail::{name}() with these arguments)").into()),
    }
}

/// `$this->seed(RolesSeeder::class)`: the seeder of the application in Rust, a function that has the name of the class.
fn seed(class: &Value) -> Result<()> {
    let class = string(class)?;
    let whole = super::data::snake(short(&class));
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

// --- A validator that no request makes ------------------------------------------------------

const VALIDATOR: &str = "Illuminate\\Validation\\Validator";
const ERRORS: &str = "Illuminate\\Support\\MessageBag";

/// Whether trim() leaves nothing of a text: it knows other blanks than Rust does.
fn is_blank(written: &[u8]) -> bool {
    written.iter().all(|byte| b" \t\n\r\0\x0b".contains(byte))
}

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
            Array(_) => array_items(rules).into_iter().map(|(_, rule)| rule).collect(),
            rule => vec![rule],
        };
        let value = data.plain_entry(&field);
        let is_present = value.is_some_and(|value| match value {
            Null => false,
            Text(written) => !is_blank(written),
            Array(items) => !items.is_empty(),
            _ => true,
        });
        let named = rules.iter().filter(|rule| matches!(rule, Text(_))).map(string).collect::<Result<Vec<_>>>()?;
        let has = |known: &[&str]| named.iter().any(|rule| known.contains(&rule.split(':').next().unwrap_or(rule)));
        // Only `required` and those like it look at an empty text, and at a null when the field may be one.
        let seen = value.filter(|value| match value {
            Null => !has(&["nullable"]),
            Text(_) => is_present,
            _ => true,
        });
        // Those that take no parameter here do something else with one: `array:a` has keys of its own, `boolean:strict`
        // takes no 1. It is asked before any rule, as the first ones may end the field.
        for rule in &named {
            let (name, given) = rule.split_once(':').map_or((rule.as_str(), None), |(name, given)| (name, Some(given)));
            let is_read = match name {
                "required" | "nullable" | "sometimes" | "string" | "boolean" | "array" | "integer" | "numeric" => given.is_none(),
                "required_without" | "in" | "max" | "min" => given.is_some_and(|given| !given.contains(char::is_control)),
                _ => true,
            };
            if !is_read {
                return Err(format!("needs PHP (the rule {rule:?} of a validator)").into());
            }
        }
        // One that is there sometimes says nothing while its key isn't, not even that it is required.
        if value.is_none() && has(&["sometimes"]) {
            continue;
        }
        let mut messages = list![];
        for rule in &rules {
            let written = if let Text(_) = rule { string(rule)? } else { String::new() };
            let is_implicit = matches!(written.split(':').next(), Some("required" | "required_without"));
            let message = match (rule, seen) {
                (Text(_), _) if is_implicit => if is_present { None } else { missing(&written, &name, data)? },
                (Text(_), seen) => plain_rule(&written, &name, seen, &has)?,
                (_, Some(value)) => {
                    let class = plain_object(&rule).ok_or("needs PHP (a rule of a validator that is an object of PHP)")?.0;
                    let helper = helper(&format!("{}->validate", short(&class))).ok_or_else(|| format!("needs PHP (the rule {class}, without a helper)"))?;
                    match helper(vec![rule.clone(), field.clone(), value.clone()])? {
                        Null => None,
                        message => Some(string(&message)?),
                    }
                }
                // `['required']`, a rule in a list, may look at a field without a value.
                (Array(_), None) => return Err("needs PHP (a rule of a validator with its parameters in a list)".into()),
                _ => None,
            };
            if let Some(message) = message {
                // A message is kept once.
                if !array_items(messages.clone()).iter().any(|(_, known)| *known == text(&message)) {
                    append(&mut messages, text(&message))?;
                }
                // What is missing has no more to say.
                if is_implicit {
                    break;
                }
            }
        }
        if !array_items(messages.clone()).is_empty() {
            errors.put(field, messages)?;
        }
    }
    Ok(object(VALIDATOR, vec![("errors".into(), errors)]))
}

/// The message of `required`, or of `required_without:other`, for a field that has nothing.
fn missing(rule: &str, field: &str, data: &Value) -> Result<Option<String>> {
    let Some((name, others)) = rule.split_once(':') else { return said(rule, field, &[]) };
    let others: Vec<&str> = others.split(',').collect();
    // A name in digits is a place of the data, and not a text.
    if others.iter().any(|other| other.contains(['.', '*', '"', '\\']) || other.starts_with(|first: char| first.is_ascii_digit())) {
        return Err(format!("needs PHP (the rule {rule:?} of a validator)").into());
    }
    let is_filled = |value: &Value| match value {
        Null => false,
        Text(written) => !is_blank(written),
        Array(items) => !items.is_empty(),
        _ => true,
    };
    if others.iter().all(|other| data.plain_entry(&text(other)).is_some_and(is_filled)) {
        return Ok(None);
    }
    let others = others.iter().map(|other| attribute_name(other)).collect::<Result<Vec<_>>>()?.join(" / ");
    said(name, field, &[("values", &others)])
}

/// The values of a rule, `"diesel","gas"`, where a quote inside is written twice.
fn listed(given: &str) -> Option<Vec<String>> {
    if given.contains('\\') {
        return None;
    }
    let mut found = Vec::new();
    let mut rest = given;
    loop {
        let (value, after) = match rest.strip_prefix('"') {
            None => {
                let end = rest.find(',').unwrap_or(rest.len());
                (rest[..end].to_owned(), &rest[end..])
            }
            Some(quoted) => {
                let (mut value, mut quoted) = (String::new(), quoted);
                loop {
                    let end = quoted.find('"')?;
                    value.push_str(&quoted[..end]);
                    quoted = &quoted[end + 1..];
                    let Some(more) = quoted.strip_prefix('"') else { break (value, quoted) };
                    value.push('"');
                    quoted = more;
                }
            }
        };
        if value.contains('"') && !rest.starts_with('"') {
            return None;
        }
        found.push(value);
        if after.is_empty() {
            return Some(found);
        }
        rest = after.strip_prefix(',')?;
    }
}

/// How a size is against its limit: whole numbers, or others that a Float has exactly enough.
fn against(size: &str, limit: &str) -> Option<std::cmp::Ordering> {
    if let (Ok(size), Ok(limit)) = (size.parse::<i64>(), limit.parse::<i64>()) {
        return Some(size.cmp(&limit));
    }
    let plain = |number: &str| (number.len() <= 15 && number.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'-'))).then(|| number.parse::<f64>().ok()).flatten();
    plain(size)?.partial_cmp(&plain(limit)?)
}

/// The message of a rule that the value of a field doesn't follow; the value is None when no rule but the implicit ones
/// looks at it. `has` says whether the field has one of some rules.
fn plain_rule(rule: &str, field: &str, value: Option<&Value>, has: &dyn Fn(&[&str]) -> bool) -> Result<Option<String>> {
    let (name, given) = rule.split_once(':').map_or((rule, None), |(name, given)| (name, Some(given)));
    let unknown = || Err(format!("needs PHP (the rule {rule:?} of a validator)").into());
    let Some(value) = value else {
        return match name {
            "nullable" | "string" | "boolean" | "array" | "max" | "min" | "url" | "regex" | "sometimes" | "integer" | "numeric" | "in" => Ok(None),
            _ => unknown(),
        };
    };
    let follows = match (name, value) {
        ("nullable" | "sometimes", _) => true,
        ("integer", Int(_)) => true,
        ("integer", value @ Text(_)) => super::rust_backend::function("filter_var", vec![value.clone(), Int(257)])? != Bool(false),
        ("integer" | "numeric", Null | Array(_)) => false,
        ("numeric", Int(_) | Float(_)) => true,
        ("numeric", value @ Text(written)) => !written.iter().any(|byte| matches!(byte, 0x0b | 0x0c)) && super::rust_backend::function("is_numeric", vec![value.clone()])? == Bool(true),
        ("in", Array(_)) if !has(&["array"]) => false,
        ("in", value @ (Null | Bool(_) | Int(_) | Text(_))) => {
            let Some(values) = listed(given.unwrap_or_default()) else { return unknown() };
            let value = if *value == Null { String::new() } else { string(value)? };
            if values.contains(&value) {
                return Ok(None);
            }
            let message = said("in", field, &[])?;
            // The language files may have a name for each value.
            return if message.as_ref().is_some_and(|message| message.to_ascii_lowercase().contains(":values")) { unknown() } else { Ok(message) };
        }
        ("string", value) => matches!(value, Text(_)),
        ("array", value) => matches!(value, Array(_)),
        ("boolean", value) => matches!(value, Bool(_) | Int(0 | 1)) || [text("0"), text("1")].contains(value),
        ("max" | "min", value) => {
            let is_number = has(&["integer", "numeric", "decimal"]);
            let size = match value {
                Null => "0".to_owned(),
                Array(items) => items.len().to_string(),
                Int(_) | Text(_) if is_number && super::rust_backend::function("is_numeric", vec![value.clone()])? == Bool(true) => string(value)?.trim_ascii().to_owned(),
                Int(_) | Text(_) => string(value)?.chars().count().to_string(),
                _ => return unknown(),
            };
            let limit = given.unwrap_or_default();
            let Some(found) = against(&size, limit.trim_ascii()) else { return unknown() };
            if found == if name == "max" { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less } {
                let kind = if is_number { "numeric" } else if has(&["array"]) { "array" } else { "string" };
                return said(&format!("{name}.{kind}"), field, &[(name, limit)]);
            }
            true
        }
        ("regex" | "url", Null | Bool(_) | Array(_)) => false,
        ("regex", value @ Text(_)) => {
            super::rust_backend::function("preg_match", vec![text(given.unwrap_or_default()), value.clone()])? == Int(1)
        }
        ("url", value @ Text(_)) => {
            let address = string(value)?;
            let plain = |part: &str| part.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '.' | '/' | '_'));
            match address.split_once("://") {
                // The expression of Laravel lets one line end pass.
                _ if address.ends_with('\n') => return unknown(),
                _ if address.contains(char::is_whitespace) => false,
                None => false,
                Some((scheme @ ("http" | "https"), rest)) if plain(rest) && rest.split('/').next().is_some_and(|host| host.contains('.') && !host.contains("..") && host.ends_with(|end: char| end.is_ascii_alphabetic())) => {
                    // Laravel compares them without their case, and takes quotes away.
                    if given.is_some_and(|schemes| !schemes.split(',').all(|other| !other.is_empty() && other.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9')))) {
                        return unknown();
                    }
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

/// The name of a field in a message: that of the language files, or its own in words, `frameId` as `frame id`.
fn attribute_name(field: &str) -> Result<String> {
    let named = super::rust_backend::function("__", vec![text(&format!("validation.attributes.{field}"))])?;
    // PHP takes these two as no name.
    let is_known = matches!(named, Text(_)) && !string(&named)?.starts_with("validation.attributes") && ![text(""), text("0")].contains(&named);
    if is_known {
        return string(&named);
    }
    let snake = super::static_call("Illuminate\\Support\\Str", "snake", vec![text(field)])?;
    Ok(string(&snake)?.replace('_', " "))
}

/// The message of the language files, with the name of the field as Laravel writes it.
fn said(rule: &str, field: &str, given: &[(&str, &str)]) -> Result<Option<String>> {
    let translated = |key: &str| super::rust_backend::function("__", vec![text(key)]);
    let own = format!("validation.custom.{field}.{}", rule.split('.').next().unwrap_or(rule));
    // A message or a name may also be of each field that a `*` stands for.
    let of_size = ["numeric", "string", "array"].map(|kind| format!("{own}.{kind}"));
    let is_wild = of_size.iter().chain([&own, &format!("validation.attributes.{field}")]).any(|key| super::rust_backend::has_wild_line(key));
    if translated(&own)? != text(&own) || is_wild {
        return Err("needs PHP (a message of a validator for one field)".into());
    }
    let attribute = attribute_name(field)?;
    let mut message = string(&translated(&format!("validation.{rule}"))?)?;
    if message.starts_with("validation.") {
        return Err(format!("needs PHP (the message {message} is in no language file)").into());
    }
    if [":ATTRIBUTE", ":Attribute", ":input", ":index", ":position", ":ordinal-position"].iter().any(|other| message.contains(other)) {
        return Err(format!("needs PHP (the message of the rule {rule} has more than its field)").into());
    }
    for (name, value) in given.iter().chain(&[("attribute", attribute.as_str())]) {
        message = message.replace(&format!(":{name}"), value);
    }
    Ok(Some(message))
}

// --- Requests that no one sends ---------------------------------------------------------

/// `request()`: the one that the test put in the container, or the one that Laravel makes of `app.url` for what no
/// request runs. None: that of the last answer, which only a helper of the project could tell.
fn current_request() -> Result<Option<Value>> {
    let bound = super::doubles::resolved("request").or_else(|| super::doubles::resolved(HANDLED));
    if bound.is_some() || cfg!(php_application) || crate::browser_data::PAGE || helper("request").is_some() {
        return Ok(bound);
    }
    if STATE.with_borrow(|state| state.served) {
        return Err("needs PHP (request() after a request: the application in Rust gave its own to its action, and keeps none)".into());
    }
    if let Some(made) = STATE.with_borrow(|state| state.console.0.clone()) {
        return Ok(Some(made));
    }
    let url = crate::app_facts::URL.trim_end_matches('/');
    if url.split_once("://").is_none_or(|(_, rest)| rest.contains('/')) {
        return Err(format!("needs PHP (request() of an application whose address is {url})").into());
    }
    let made = request(&[text(url)])?;
    STATE.with_borrow_mut(|state| state.console.0 = Some(made.clone()));
    Ok(Some(made))
}

/// `$request->merge([...])` and `$request->replace([...])`, for the input that the request reads.
fn write_input(target: &Value, properties: &[(String, Value)], values: Vec<(Value, Value)>, is_whole: bool) -> Result<()> {
    if is_json(properties) {
        return Err("needs PHP (what a test writes in the input of a JSON request)".into());
    }
    let reads = matches!(property(properties, "method"), Text(method) if matches!(method.as_slice(), b"GET" | b"HEAD"));
    let source = if reads { "query" } else { "sent" };
    let mut input = if is_whole { list![] } else { property(properties, source).clone() };
    for (name, value) in values {
        if !is_whole && string(&name)?.contains('.') {
            return Err("needs PHP (->merge() of a request with a key that has a dot)".into());
        }
        input.put(name, value)?;
    }
    set_property(target, source, input);
    STATE.with_borrow_mut(|state| state.console.1 |= state.console.0.as_ref() == Some(target));
    Ok(())
}

/// `Request::create($uri, $method, $parameters, $cookies, $files, $server, $content)`.
pub fn request(args: &[Value]) -> Result<Value> {
    let given = |at: usize| args.get(at).cloned().unwrap_or(Null);
    if [3, 4].iter().any(|at| !array_items(given(*at)).is_empty()) {
        return Err("needs PHP (Request::create() with cookies or files)".into());
    }
    let uri = string(&given(0))?;
    let method = if given(1) == Null { "GET".to_owned() } else { string(&given(1))?.to_ascii_uppercase() };
    let (scheme, rest) = uri.split_once("://").map_or((None, None), |(scheme, rest)| (Some(scheme.to_ascii_lowercase()), Some(rest)));
    let (host, address) = match rest {
        Some(rest) => {
            let (host, address) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
            (Some(host), address)
        }
        None => (None, uri.as_str()),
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
    let (mut address, mut is_secure) = (text("127.0.0.1"), false);
    for (name, value) in array_items(given(5)) {
        let name = string(&name)?;
        match name.strip_prefix("HTTP_").or_else(|| name.starts_with("CONTENT_").then_some(&*name)) {
            Some(header) => headers.put(text(&header.replace('_', "-").to_ascii_lowercase()), value)?,
            None if name == "REMOTE_ADDR" => address = value,
            None if name == "HTTPS" => is_secure = value.truthy() && !string(&value)?.eq_ignore_ascii_case("off"),
            // Symfony reads the one of the host.
            None if name == "SERVER_PORT" => {}
            None => return Err(format!("needs PHP (the variable {name} of the server, in Request::create())").into()),
        }
    }
    if !reads && method != "GET" && headers.plain_entry(&text("content-type")).is_none() {
        headers.put(text("content-type"), text("application/x-www-form-urlencoded"))?;
    }
    let path = path.trim_matches('/');
    // That of the address comes before HTTP_HOST.
    if let Some(host) = host.or_else(|| headers.plain_entry(&text("host")).is_none().then_some("localhost")) {
        headers.put(text("host"), text(host))?;
    }
    let scheme = scheme.unwrap_or_else(|| if is_secure { "https" } else { "http" }.to_owned());
    Ok(object(HANDLED, vec![
        ("method".into(), text(&method)),
        ("path".into(), text(if path.is_empty() { "/" } else { path })),
        ("query".into(), query),
        ("scheme".into(), text(&scheme)),
        ("sent".into(), sent),
        ("content".into(), if given(6) == Null { text("") } else { given(6) }),
        ("server headers".into(), headers),
        ("route".into(), Null),
        ("attributes".into(), list![]),
        ("ip".into(), address),
        ("resolver".into(), Null),
    ]))
}

const HEADERS: &str = "Symfony\\Component\\HttpFoundation\\HeaderBag";
const ATTRIBUTES: &str = "Symfony\\Component\\HttpFoundation\\ParameterBag";

/// `getHttpHost()` of a request that the test made: what its header says now, without the port of its scheme.
pub fn http_host(properties: &[(String, Value)]) -> Result<String> {
    let host = property(properties, "server headers").plain_entry(&text("host")).map(string).transpose()?.unwrap_or_default().trim().to_ascii_lowercase();
    if host.is_empty() || host.contains(|letter: char| !letter.is_ascii_alphanumeric() && !matches!(letter, '.' | '-' | '_' | ':')) {
        return Err(format!("needs PHP (a request whose host is \"{host}\")").into());
    }
    let usual = if *property(properties, "scheme") == text("https") { ":443" } else { ":80" };
    Ok(host.strip_suffix(usual).unwrap_or(&host).to_owned())
}

/// What `Request::create()` puts for those that the test doesn't give.
const OF_SYMFONY: [(&str, &str); 4] = [
    ("user-agent", "Symfony"),
    ("accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    ("accept-language", "en-us,en;q=0.5"),
    ("accept-charset", "ISO-8859-1,utf-8;q=0.7,*;q=0.7"),
];

/// `$request->headers` and `$request->attributes` of a request that the test made: what it changes there, the request has.
pub fn bag_of(request: &Value, class: &str, properties: &[(String, Value)], name: &str) -> Option<Value> {
    let bag = match name {
        "headers" => HEADERS,
        "attributes" => ATTRIBUTES,
        _ => return None,
    };
    let is_made = class == HANDLED && properties.iter().any(|(key, _)| key == "server headers");
    is_made.then(|| object(bag, vec![("request".into(), request.clone())]))
}

/// The methods of `$request->headers`, whose names are in lower case.
fn header_method(bag: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    let request = property(bag, "request");
    let Some((_, properties)) = plain_object(request) else { return Ok(None) };
    let given = property(&properties, "server headers").clone();
    let key = || Ok::<_, Box<dyn std::error::Error>>(text(&string(&args[0])?.to_ascii_lowercase().replace('_', "-")));
    let of_symfony = |key: &Value| OF_SYMFONY.iter().find(|(name, _)| text(name) == *key).map(|(_, value)| text(value));
    let found = |key: &Value| given.plain_entry(key).cloned().or_else(|| of_symfony(key));
    Ok(Some(match (name, args) {
        ("get", [_, rest @ ..]) if rest.len() <= 1 => found(&key()?).unwrap_or_else(|| rest.first().cloned().unwrap_or(Null)),
        ("has", [_]) => Bool(found(&key()?).is_some()),
        ("set", [_, value @ (Text(_) | Int(_))]) => {
            let mut headers = given;
            headers.put(key()?, text(&string(value)?))?;
            set_property(request, "server headers", headers);
            Null
        }
        // Without its host, PHP answers that of the server.
        ("remove", [_]) if of_symfony(&key()?).is_none() && key()? != text("host") => {
            let gone = key()?;
            set_property(request, "server headers", Array(array_items(given).into_iter().filter(|(name, _)| *name != gone).collect()));
            Null
        }
        ("all", []) => {
            let mut all = array!["host" => list![given.plain_entry(&text("host")).cloned().unwrap_or(Null)]];
            for (name, value) in OF_SYMFONY {
                all.put(text(name), list![text(value)])?;
            }
            for (name, value) in array_items(given) {
                all.put(name, list![value])?;
            }
            all
        }
        _ => return Err(format!("needs PHP (->headers->{name}() of a request)").into()),
    }))
}

/// The methods of `$request->attributes`, which start with none.
fn attribute_method(bag: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    let request = property(bag, "request");
    let Some((_, properties)) = plain_object(request) else { return Ok(None) };
    let mut given = match property(&properties, "attributes") {
        Null => list![],
        given => given.clone(),
    };
    let found = |key: &Value| given.plain_entry(key).cloned();
    Ok(Some(match (name, args) {
        ("all", []) => given,
        ("has", [key]) => Bool(found(key).is_some()),
        ("get", [key, rest @ ..]) if rest.len() <= 1 => found(key).unwrap_or_else(|| rest.first().cloned().unwrap_or(Null)),
        ("getBoolean", [key]) => Bool(match found(key) {
            Some(Text(value)) => matches!(string(&Text(value))?.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            Some(value) => value == Bool(true) || value == Int(1),
            None => false,
        }),
        ("set", [key, value]) => {
            given.put(key.clone(), value.clone())?;
            set_property(request, "attributes", given);
            Null
        }
        ("remove", [key]) => {
            set_property(request, "attributes", Array(array_items(given).into_iter().filter(|(name, _)| name != key).collect()));
            Null
        }
        _ => return Err(format!("needs PHP (->attributes->{name}() of a request)").into()),
    }))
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
        let query = property(properties, "query").clone();
        if !is_json(properties) && matches!(property(properties, "method"), Text(method) if matches!(method.as_slice(), b"GET" | b"HEAD")) {
            return Ok(query);
        }
        // The body comes before the query, and keeps its own of a name that both have.
        let mut all = body_of(properties)?;
        for (key, value) in array_items(query) {
            if all.plain_entry(&key).is_none() {
                all.put(key, value)?;
            }
        }
        Ok(all)
    };
    // The default is for what is missing: a null that is there stays.
    let or_default = |found: Option<Value>, rest: &[Value]| found.unwrap_or_else(|| rest.first().cloned().unwrap_or(Null));
    Ok(Some(match (name, args) {
        ("merge" | "replace", [Array(values)]) => {
            write_input(target, properties, values.clone(), name == "replace")?;
            target.clone()
        }
        ("only" | "except", [_, ..]) => {
            let keys = args.iter().flat_map(|given| if let Array(keys) = given { keys.iter().map(|(_, key)| key.clone()).collect() } else { vec![given.clone()] }).map(|key| string(&key)).collect::<Result<Vec<_>>>()?;
            if keys.iter().any(|key| key.contains('.')) {
                return Err(format!("needs PHP (->{name}() of a request with a key that has a dot)").into());
            }
            let all = input()?;
            if name == "only" {
                let mut some = list![];
                for key in &keys {
                    if let Some(found) = found_at(&all, key) {
                        some.put(text(key), found)?;
                    }
                }
                some
            } else {
                Array(array_items(all).into_iter().filter(|(key, _)| !string(key).is_ok_and(|key| keys.contains(&key))).collect())
            }
        }
        ("mergeIfMissing", [Array(values)]) => {
            let there = input()?;
            let missing = values.iter().filter(|(key, _)| string(key).is_ok_and(|key| found_at(&there, &key).is_none())).cloned().collect();
            write_input(target, properties, missing, false)?;
            target.clone()
        }
        ("setUserResolver", [resolver @ Callback(_)]) => {
            set_property(target, "resolver", resolver.clone());
            target.clone()
        }
        ("setRouteResolver", [resolver @ Callback(_)]) => {
            set_property(target, "route", resolver.clone());
            target.clone()
        }
        ("route", wanted) if wanted.len() <= 2 => {
            let route = match property(properties, "route") {
                Null => Null,
                resolver => invoke(resolver, Vec::new())?,
            };
            match (wanted, plain_object(&route)) {
                ([], _) => route,
                ([name, other @ ..], found) => {
                    let parameters = found.map_or(Null, |(_, route)| property(&route, "parameters").clone());
                    or_default(parameters.plain_entry(name).cloned(), other)
                }
            }
        }
        ("user", rest) if rest.len() <= 1 => match property(properties, "resolver") {
            Null => super::rust_backend::method(&super::rust_backend::function("auth", Vec::new())?, &Expr::Literal(Null), "user", Vec::new())?,
            resolver => invoke(resolver, vec![rest.first().cloned().unwrap_or(Null)])?,
        },
        ("header", [header, rest @ ..]) if rest.len() <= 1 => {
            let asked: Vec<Value> = std::iter::once(header).chain(rest).cloned().collect();
            return header_method(&[("request".into(), target.clone())], "get", &asked);
        }
        ("hasHeader", [_]) => return header_method(&[("request".into(), target.clone())], "has", args),
        ("getContent", []) => property(properties, "content").clone(),
        ("ip", []) => property(properties, "ip").clone(),
        ("isJson", []) => Bool(is_json(properties)),
        ("all" | "input", []) => input()?,
        ("input", [key, rest @ ..]) if rest.len() <= 1 => or_default(found_at(&input()?, &string(key)?), rest),
        ("json", []) => body_of(properties)?,
        ("fullUrl" | "getUri", []) if array_items(property(properties, "query").clone()).is_empty() => return request_method(target, properties, "url", &[]),
        ("url", []) => {
            let path = string(property(properties, "path"))?;
            text(format!("{}://{}/{}", string(property(properties, "scheme"))?, http_host(properties)?, path.trim_matches('/')).trim_end_matches('/'))
        }
        ("has" | "filled" | "string" | "str" | "integer" | "get", _) if *property(properties, "method") != text("GET") || is_json(properties) => {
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
pub fn notice_jobs() -> Vec<&'static crate::app_jobs::AppJob> {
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
        None => std::rc::Rc::new(here(laravel::mail::fake)),
    };
    match faked {
        [None, None] => {
            let fake = jobs.into_iter().fold(here(laravel::queue::fake), |fake, job| (job.only)(fake));
            FAKES.with_borrow_mut(|fakes| fakes.queue = Some(fake));
        }
        // The one that is there takes every job, or all but some.
        faked if faked.iter().flatten().all(|(only, _)| !only) => {}
        // The one that takes some takes those of the notifications too: what Queue::assertPushed() asks for is told
        // apart from them.
        _ => {
            let fake = FAKES.with_borrow_mut(|fakes| fakes.queue.take()).ok_or("no fake of the queue")?;
            let fake = jobs.into_iter().fold(fake, |fake, job| (job.only)(fake));
            FAKES.with_borrow_mut(|fakes| fakes.queue = Some(fake));
        }
    }
    FAKES.with_borrow_mut(|fakes| {
        fakes.notices = Some(Notices { before: Vec::new(), mail: mail.clone() });
        if own {
            fakes.mail = Some(mail);
        }
    });
    Ok(())
}

/// `Notification::swap(new ChannelManager(app()))`: the notifications go out again, with the jobs that send them.
#[cfg(not(php_application))]
pub fn send_notices() {
    FAKES.with_borrow_mut(|fakes| {
        fakes.notification = None;
        fakes.notices = None;
        // The fake of the queue that Notification::fake() put for those jobs alone, when the test asked for none.
        if fakes.pushed.is_none() && fakes.bus.is_none() {
            fakes.queue = None;
        }
    });
}

/// The mails that the application sent since Notification::fake(), for the project's helper.
pub fn mails_of_notices<T>(read: impl FnOnce(&laravel::mail::MailFake) -> T) -> Option<T> {
    FAKES.with_borrow(|fakes| fakes.notices.as_ref().map(|notices| read(&notices.mail)))
}

/// The emails since Notification::fake(), when the application sends its notifications with jobs of its own.
pub fn kept_mail() -> Option<std::rc::Rc<laravel::mail::MailFake>> {
    FAKES.with_borrow(|fakes| fakes.notices.as_ref().map(|notices| notices.mail.clone()))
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
        let records = records.map(|(fields, ..)| jobs::in_value(&fields)).collect::<Result<Vec<_>>>()?;
        given.push((text(jobs::short_name(job.name)), list_of(records)));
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
                Some(filter) => {
                    let [notification, notifiable, channels, locale] = notice.parts.clone();
                    invoke(filter, vec![notification, channels, notifiable, locale])?.truthy()
                }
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
            let class = first_type(*id).ok_or_else(|| format!("needs PHP (Notification::{name}() with a callable without a type)"))?;
            typed = [notifiable.clone(), text(class.trim_start_matches('\\')), filter.clone()];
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
