// The environment of a test: `putenv()`, `$_ENV` and `$_SERVER`. Nothing of the process changes, since its cases share
// it. An application of the case made after a change has it: laravel-rust takes the environment of each application.

/// The setting of an application whose environment has another value for the variable after it; null for none.
const VARIABLE: &str = "laravel-test.environment.";
/// `require config_path('mail.php')`: its values are those of an application made with the environment of then.
const FILE: &str = "a configuration file of the application";
const SNAPSHOT: &str = "a snapshot of the environment";

type Changes = Vec<(String, Option<String>)>;

/// What the test changed, in the order in which env() looks for a variable.
#[derive(Default)]
pub struct Bags([Changes; 3]);

const PROCESS: usize = 2;

fn place(bag: &str) -> Result<usize> {
    match bag {
        "_SERVER" => Ok(0),
        "_ENV" => Ok(1),
        _ => Err(format!("needs PHP (the environment in ${bag})").into()),
    }
}

fn bags<T>(read: impl FnOnce(&mut Bags) -> T) -> T {
    STATE.with_borrow_mut(|state| read(&mut state.environment))
}

fn change(place: usize, name: &str, value: Option<String>) {
    bags(|bags| {
        bags.0[place].retain(|(other, _)| other != name);
        bags.0[place].push((name.to_owned(), value));
    });
}

fn written(changes: &Changes) -> Value {
    Array(changes.iter().map(|(name, value)| (text(name), value.as_deref().map_or(Null, text))).collect())
}

fn read(changes: &Value) -> Result<Changes> {
    array_items(changes.clone()).iter().map(|(name, value)| Ok((string(name)?, if *value == Null { None } else { Some(string(value)?) }))).collect()
}

/// The variables that an application made now has in another way, as its settings. env() takes the first place that has
/// the variable, and one that the tests start with is in all of them: a change of a later place says nothing.
fn settings_now() -> Vec<(String, Value)> {
    bags(|bags| {
        let mut names: Vec<&String> = bags.0.iter().flatten().map(|(name, _)| name).collect();
        names.sort_unstable();
        names.dedup();
        let value = |name: &String| {
            let is_defined = crate::php_env::DEFINED.contains(&name.as_str());
            for changes in &bags.0 {
                match changes.iter().find(|(other, _)| other == name) {
                    Some((_, Some(value))) => return Some(text(value)),
                    None if is_defined => return None,
                    _ => {}
                }
            }
            Some(Null)
        };
        names.iter().filter_map(|name| Some((format!("{VARIABLE}{name}"), value(name)?))).collect()
    })
}

pub fn is_setting(key: &str) -> bool {
    key.starts_with(VARIABLE)
}

/// The environment of an application: that of the suite with the changes of the test.
pub fn over(mut envs: Vec<(&'static str, String)>, settings: &[(String, Value)]) -> Vec<(String, String)> {
    let changes: Vec<(&str, &Value)> = settings.iter().filter_map(|(key, value)| Some((key.strip_prefix(VARIABLE)?, value))).collect();
    envs.retain(|(name, _)| !changes.iter().any(|(changed, _)| changed == name));
    let kept = envs.into_iter().map(|(name, value)| (name.to_owned(), value));
    kept.chain(changes.iter().filter_map(|(name, value)| Some(((*name).to_owned(), string(value).ok().filter(|_| **value != Null)?)))).collect()
}

/// The settings of the case with this environment in the place of what they have of it.
fn with(environment: Vec<(String, Value)>) -> Vec<(String, Value)> {
    let mut settings = STATE.with_borrow(|state| state.config.clone());
    settings.retain(|(key, _)| !is_setting(key));
    settings.extend(environment);
    settings
}

/// `$this->refreshApplication()`: the case goes on in an application made with the environment of now. What the test
/// gave to the one before goes with it in PHP.
pub fn refresh() -> Result<Value> {
    if let Some((key, _)) = STATE.with_borrow(|state| state.config_set.first().cloned()) {
        return Err(format!("needs PHP (refreshApplication() forgets config('{key}'))").into());
    }
    if let Some(what) = settings::held() {
        return Err(format!("needs PHP (refreshApplication() forgets {what})").into());
    }
    settings::change(with(settings_now()))?;
    Ok(Null)
}

/// What a PHP file of the application returns where it only has data, such as `require lang_path('en/quota.php')`: an
/// array of texts, numbers and names of classes. An error says what else it does.
pub fn data_of(path: &str) -> Result<Value> {
    let why = |what: &str| format!("needs PHP (require {}: {what})", path.strip_prefix(crate::app_facts::ROOT).unwrap_or(path).trim_start_matches('/'));
    let source = std::fs::read_to_string(path).map_err(|_| why("no such file, or none that is a text"))?;
    let code = source.strip_prefix("<?php").and_then(without_comments).ok_or_else(|| why("it isn't plain PHP"))?;
    let mut parser = Parser { tokens: tokens(&code).map_err(|error| why(&error.to_string()))?, at: 0, depth: 0, returns: String::new() };
    let mut imports: Vec<(String, String)> = Vec::new();
    loop {
        match parser.tokens[parser.at..].first() {
            Some(Token::Name(word)) if word == "return" => break,
            Some(Token::Name(word)) if word == "declare" => parser.at += parser.tokens[parser.at..].iter().position(|token| matches!(token, Token::Symbol(";"))).map_or(0, |end| end + 1).max(1),
            Some(Token::Name(word)) if word == "use" => match &parser.tokens[parser.at + 1..] {
                [Token::Name(class), Token::Symbol(";"), ..] => {
                    imports.push((short(class).to_owned(), class.trim_start_matches('\\').to_owned()));
                    parser.at += 3;
                }
                _ => return Err(why("it imports more than classes").into()),
            },
            _ => return Err(why("it does more than return data").into()),
        }
    }
    parser.at += 1;
    let given = parser.statement().map_err(|error| why(&error))?;
    if !matches!(parser.tokens[parser.at..], [Token::Symbol(";")]) {
        return Err(why("it does more than return data").into());
    }
    data(&given, &imports).ok_or_else(|| why("it does more than return data").into())
}

fn data(expression: &Expr, imports: &[(String, String)]) -> Option<Value> {
    Some(match expression {
        Expr::Literal(value) => value.clone(),
        Expr::Negate(number) => match data(number, imports)? {
            Int(number) => Int(number.checked_neg()?),
            Float(number) => Float(-number),
            _ => return None,
        },
        Expr::Binary(".", one, other) => match (data(one, imports)?, data(other, imports)?) {
            (Text(one), Text(other)) => Text([one, other].concat()),
            _ => return None,
        },
        Expr::Constant(class, name) if name == "class" && !matches!(class.as_str(), "self" | "static" | "parent") => {
            let (first, rest) = class.split_once('\\').map_or((class.as_str(), None), |(first, rest)| (first, Some(rest)));
            text(&match (imports.iter().find(|(known, _)| known.eq_ignore_ascii_case(first)), rest) {
                (Some((_, whole)), None) => whole.clone(),
                (Some((_, whole)), Some(rest)) => format!("{whole}\\{rest}"),
                _ => class.trim_start_matches('\\').to_owned(),
            })
        }
        Expr::Array(entries) => {
            let (mut items, mut next): (Vec<(Value, Value)>, i64) = (Vec::new(), 0);
            for (key, item, spread) in entries {
                if *spread {
                    return None;
                }
                let key = match key {
                    Some(key) => array_key(&data(key, imports).filter(|key| matches!(key, Int(_) | Text(_)))?).ok()?,
                    None => Int(next),
                };
                if let Int(key) = key {
                    next = next.max(key.checked_add(1)?);
                }
                let item = data(item, imports)?;
                match items.iter_mut().find(|(known, _)| *known == key) {
                    Some((_, known)) => *known = item,
                    None => items.push((key, item)),
                }
            }
            Array(items)
        }
        _ => return None,
    })
}

/// The code without its comments. None for what ends the PHP or has a heredoc.
fn without_comments(code: &str) -> Option<String> {
    let mut plain = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(first) = rest.chars().next() {
        if rest.starts_with("?>") || rest.starts_with("<<<") {
            return None;
        }
        let taken = if first == '\'' || first == '"' {
            let mut escaped = false;
            let end = rest[1..].char_indices().find(|(_, letter)| {
                let ends = *letter == first && !escaped;
                escaped = *letter == '\\' && !escaped;
                ends
            });
            let end = end?.0 + 2;
            plain.push_str(&rest[..end]);
            end
        } else if rest.starts_with("//") || first == '#' && !rest.starts_with("#[") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            plain.push(' ');
            rest.find("*/")? + 2
        } else {
            plain.push(first);
            first.len_utf8()
        };
        rest = &rest[taken..];
    }
    Some(plain)
}

/// `require config_path('mail.php')`.
pub fn file(path: &str) -> Option<Value> {
    let name = path.strip_prefix(crate::app_facts::ROOT)?.strip_prefix("/config/")?.strip_suffix(".php")?;
    let environment = settings_now().into_iter().map(|(name, value)| (text(&name), value)).collect();
    Some(object(FILE, vec![("name".into(), text(name)), ("environment".into(), Array(environment))]))
}

/// A value of such a file. The helper `config.mail.from` says what an application of now has for `config('mail.from')`.
pub fn setting(file: &Value, key: &str) -> Result<Option<Value>> {
    let Some((_, properties)) = plain_object(file).filter(|(class, _)| class == FILE) else { return Ok(None) };
    let part = |name: &str| super::answers::property(&properties, name).clone();
    let key = format!("{}.{key}", string(&part("name"))?);
    let ask = helper(&format!("config.{key}")).ok_or_else(|| format!("needs PHP (config('{key}') of an application made with another environment, without a helper `config.{key}`)"))?;
    let environment = by_name(array_items(part("environment")))?;
    let before = STATE.with_borrow(|state| state.config.clone());
    settings::change(with(environment))?;
    let value = settings::within_the_new(|| ask(Vec::new()));
    settings::change(before)?;
    value.map(Some)
}

pub fn is_file(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == FILE)
}

/// `$config['key']` of such a file: the value of its helper, or what is left of the file below that key.
pub fn element(file: &Value, key: &Value) -> Result<Option<Value>> {
    let Some((_, mut properties)) = plain_object(file).filter(|(class, _)| class == FILE) else { return Ok(None) };
    let key = string(key)?;
    let Some((_, name)) = properties.iter_mut().find(|(own, _)| own == "name") else { return Ok(None) };
    let below = format!("{}.{key}", string(name)?);
    if helper(&format!("config.{below}")).is_none() && helpers().iter().any(|(name, _)| name.starts_with(&format!("config.{below}."))) {
        *name = text(&below);
        return Ok(Some(object(FILE, properties)));
    }
    setting(file, &key)
}

/// `getenv('NAME')`. What only the tests in PHP have, from phpunit.xml or a file of the application, is of PHP.
fn of_process(name: &str) -> Result<Value> {
    let changed = bags(|bags| bags.0[PROCESS].iter().find(|(other, _)| other == name).map(|(_, value)| value.clone()));
    let value = changed.unwrap_or_else(|| std::env::var(name).ok());
    if value.is_none() && crate::php_env::DEFINED.contains(&name) {
        return Err(format!("needs PHP (getenv('{name}'), which only the tests in PHP have)").into());
    }
    Ok(value.map_or(Bool(false), |value| text(&value)))
}

/// Where the tests of PHP run, for a path that their code begins with `__DIR__`.
pub fn folder() -> std::io::Result<std::path::PathBuf> {
    Ok(crate::app_facts::ROOT.into())
}

/// `env('NAME', $default)`, which looks in $_SERVER, $_ENV and the process, in this order.
fn of_application(name: &str, default: Option<&Value>) -> Result<Value> {
    let changed = |place: usize| bags(|bags| bags.0[place].iter().find(|(other, _)| other == name).map(|(_, value)| value.clone()));
    // $_SERVER starts with what the process has, and what a file of the application says joins it.
    let first = match changed(0) {
        Some(value) => value,
        None => match std::env::var(name).ok() {
            None if crate::php_env::DEFINED.contains(&name) => return Err(format!("needs PHP (env('{name}'), which only the tests in PHP have)").into()),
            value => value,
        },
    };
    let Some(value) = first.or_else(|| changed(1).flatten()).or_else(|| changed(PROCESS).flatten()) else {
        return match default {
            Some(function @ Callback(_)) => invoke(function, Vec::new()),
            default => Ok(default.cloned().unwrap_or(Null)),
        };
    };
    Ok(match value.to_ascii_lowercase().as_str() {
        "true" | "(true)" => Bool(true),
        "false" | "(false)" => Bool(false),
        "empty" | "(empty)" => text(""),
        "null" | "(null)" => Null,
        _ => {
            let within = |quote: char| value.strip_prefix(quote)?.strip_suffix(quote).filter(|within| !within.contains('\n'));
            text(within('"').or_else(|| within('\'')).unwrap_or(&value))
        }
    })
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("env", [name @ Text(_), default @ ..]) if default.len() < 2 => of_application(&string(name)?, default.first())?,
        ("getenv", [name @ Text(_)] | [name @ Text(_), Bool(_)]) => of_process(&string(name)?)?,
        ("putenv", [setting @ Text(_)]) => {
            let setting = string(setting)?;
            if setting.is_empty() || setting.starts_with('=') {
                return Err("needs PHP (putenv() without a name, which throws)".into());
            }
            put(&setting)
        }
        _ => return Ok(None),
    }))
}

pub fn static_call(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("read", [name]) => of_process(&string(name)?)?,
        // `chmod($file, 0755)`
        ("executable", [file]) => {
            if fixtures::function("chmod", &[file.clone(), Int(0o755)])? != Some(Bool(true)) {
                return Err(format!("chmod() of {}", shown(file)).into());
            }
            Bool(true)
        }
        ("put", [setting]) => put(&string(setting)?),
        ("set" | "literalFixture", [bag, name, value]) => {
            change(place(&string(bag)?)?, &string(name)?, if *value == Null { None } else { Some(string(value)?) });
            Null
        }
        ("snapshot", [bag]) => {
            let bag = string(bag)?;
            let place = place(&bag)?;
            object(SNAPSHOT, vec![("bag".into(), text(&bag)), ("changes".into(), bags(|bags| written(&bags.0[place])))])
        }
        ("restore", [bag, snapshot]) => {
            let (_, properties) = plain_object(snapshot).filter(|(class, _)| class == SNAPSHOT).ok_or("a snapshot of the environment")?;
            let [(_, of), (_, changes)] = properties.as_slice() else { return Err("a snapshot of the environment".into()) };
            if of != bag {
                return Err("needs PHP (a snapshot of the environment restored in another place)".into());
            }
            let (place, changes) = (place(&string(bag)?)?, read(changes)?);
            bags(|bags| bags.0[place] = changes);
            Null
        }
        _ => return Ok(None),
    }))
}

/// The variables that PHP has once it starts a test: `$_ENV`, those of the process and the names of `$_SERVER`.
struct Started {
    env: std::collections::BTreeMap<String, String>,
    process: std::collections::BTreeMap<String, String>,
    server: std::collections::BTreeSet<String>,
}

/// The environment of a program that the test starts, whole: what Symfony's Process takes from `$_ENV`, and else from
/// the process when `$_SERVER` has the name. What `suite rust` runs in has neither APP_ENV nor the database of the
/// tests: with that one, an artisan would use the database of the project's .env.
pub fn of_program() -> Result<Vec<(String, String)>> {
    static STARTED: std::sync::OnceLock<Option<Started>> = std::sync::OnceLock::new();
    let started = STARTED.get_or_init(|| {
        let said: serde_json::Value = serde_json::from_str(&std::env::var("LARAVEL_TESTING_RS_PROGRAM_ENV").ok()?).ok()?;
        let values = |place: &str| said[place].as_object()?.iter().map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned()))).collect::<Option<std::collections::BTreeMap<_, _>>>();
        let server = said["server"].as_array()?.iter().map(|name| Some(name.as_str()?.to_owned())).collect::<Option<_>>()?;
        Some(Started { env: values("env")?, process: values("process")?, server })
    });
    let started = started.as_ref().ok_or("needs PHP (a program, whose environment only the tests in PHP have here)")?;
    // An URL goes before the name of the database.
    let value = |name: &str| started.env.get(name).or_else(|| started.process.get(name)).filter(|value| !value.is_empty());
    let database = value("DB_DATABASE").filter(|_| value("APP_ENV").is_some_and(|name| name == "testing")).ok_or("needs PHP (a program without the APP_ENV and the database of the tests)")?;
    for name in ["DB_URL", "DATABASE_URL"] {
        let is_of_tests = |url: &String| url.split(['?', '#']).next().and_then(|url| url.rsplit_once('/')).is_some_and(|(_, named)| named == database);
        if value(name).is_some_and(|url| !is_of_tests(url)) {
            return Err(format!("needs PHP (a program with a {name} that doesn't name the database of the tests)").into());
        }
    }
    bags(|bags| {
        let [server, env, process] = &bags.0;
        let changed = |changes: &Changes, name: &str| changes.iter().find(|(other, _)| other == name).map(|(_, value)| value.clone());
        let names: std::collections::BTreeSet<&String> = started.env.keys().chain(started.process.keys()).chain(env.iter().chain(process).map(|(name, _)| name)).collect();
        let value = |name: &String| {
            let own = changed(env, name).unwrap_or_else(|| started.env.get(name).cloned());
            own.or_else(|| {
                let is_named = changed(server, name).map_or_else(|| started.server.contains(name), |value| value.is_some());
                changed(process, name).unwrap_or_else(|| started.process.get(name).cloned()).filter(|_| is_named)
            })
        };
        Ok(names.into_iter().filter_map(|name| Some((name.clone(), value(name)?))).collect())
    })
}

/// `putenv('NAME=value')`, and `putenv('NAME')`, which takes the variable away.
pub fn put(setting: &str) -> Value {
    match setting.split_once('=') {
        Some((name, value)) => change(PROCESS, name, Some(value.to_owned())),
        None => change(PROCESS, setting, None),
    }
    Bool(true)
}
