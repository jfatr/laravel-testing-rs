// Log::spy(), Log::listen() and Event::listen(MessageLogged): what the application in Rust writes to its log with
// `tracing`, as Laravel's logger would tell it. Compiled inside backend.rs.

use super::answers::{list_of, wrapped};
use super::steps::failed;

const LOG_SPY: &str = "Mockery\\LegacyMockInterface";
const VERIFICATION: &str = "Mockery\\VerificationDirector";

/// What a case reads of the log.
#[derive(Default)]
pub struct Logs {
    lines: Vec<Line>,
    spied: bool,
    listeners: Vec<Value>,
    /// What `Log::shouldReceive()` put in the place of the logger.
    double: Option<Value>,
    /// How many of the lines the listeners had.
    told: usize,
}

#[derive(Clone)]
struct Line {
    level: String,
    message: Value,
    /// None when the call gave none. `tracing` doesn't tell that from an empty one.
    context: Option<Value>,
    /// Whether the test wrote it, and not the application.
    own: bool,
}

/// The levels that a line of the application may have here: `tracing` has no others.
const LEVELS: [&str; 4] = ["debug", "info", "warning", "error"];

thread_local! {
    /// Whether the application did something since the spy came: a step that it answers, or a helper of the project.
    static WORKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn worked() {
    WORKED.set(true);
}

fn log<T>(read: impl FnOnce(&mut Logs) -> T) -> T {
    STATE.with_borrow_mut(|state| read(&mut state.logs))
}

/// The lines that the application wrote since the last time.
fn read_lines() -> Result<()> {
    let lines = crate::browser_data::logged()?;
    let lines = lines.into_iter().map(|(level, message, context)| {
        let has_context = !matches!(&context, Array(items) if items.is_empty());
        Line { level, message, context: has_context.then_some(context), own: false }
    });
    log(|log| log.lines.extend(lines));
    Ok(())
}

/// The listeners, and the double, hear them before the step that could read what they wrote.
pub fn tell() -> Result<()> {
    if log(|log| log.listeners.is_empty() && log.double.is_none()) {
        return Ok(());
    }
    read_lines()?;
    let (lines, listeners, double) = log(|log| {
        let told = std::mem::replace(&mut log.told, log.lines.len());
        (log.lines[told..].to_vec(), log.listeners.clone(), log.double.clone())
    });
    for Line { level, message, context, .. } in lines {
        let context = context.unwrap_or_else(|| list![]);
        if let Some(double) = &double {
            give(double, &level, &message, &context)?;
            // No logger is left that tells what it writes.
            continue;
        }
        for listener in &listeners {
            let event = object("Illuminate\\Log\\Events\\MessageLogged", vec![("level".into(), text(&level)), ("message".into(), message.clone()), ("context".into(), context.clone())]);
            invoke(listener, vec![event])?;
        }
    }
    Ok(())
}

/// Whether PHP's log has a method of this name that writes a line, which is all that is known of the application's.
fn is_level(name: &str) -> bool {
    matches!(name, "debug" | "info" | "notice" | "warning" | "error" | "critical" | "alert" | "emergency")
}

/// A line of the application, as the call that PHP's makes to the double. One that the double doesn't expect ends the
/// case: PHP would throw in the middle of the application, if it wrote that line at all.
fn give(double: &Value, level: &str, message: &Value, context: &Value) -> Result<()> {
    let call = |args: &[Value]| doubles::call(double, level, args);
    let alone = matches!(context, Array(items) if items.is_empty());
    let mut heard = if alone { call(std::slice::from_ref(message)) } else { call(&[message.clone(), context.clone()]) };
    if alone && heard.is_err() {
        // The application may have given an empty context, which its line doesn't tell from none.
        heard = call(&[message.clone(), context.clone()]).or(heard);
    }
    match heard {
        Ok(_) => Ok(()),
        Err(failed) if failed.is::<Failed>() => Err(failed),
        Err(error) => Err(format!("needs PHP (the application in Rust wrote {level}: {} to its log, and the double of Log answers: {error})", shown(message)).into()),
    }
}

/// `Log::shouldReceive('warning')`: the double that the application's lines go to from now on.
fn double(name: &str, args: &[Value]) -> Result<Value> {
    let known = |method: &Value| matches!(method, Text(_)) && string(method).is_ok_and(|method| is_level(&method));
    if let Some(other) = args.iter().find(|method| !known(method)) {
        return Err(format!("needs PHP (Log::{name}({}): the application in Rust only tells the lines of its log)", shown(other)).into());
    }
    tell()?;
    let double = match log(|log| log.double.clone()) {
        Some(double) => double,
        None => {
            crate::browser_data::logs()?;
            read_lines()?;
            let double = doubles::of_the_log()?;
            log(|log| (log.told, log.double) = (log.lines.len(), Some(double.clone())));
            double
        }
    };
    doubles::method(&double, name, args)?.ok_or_else(|| "a double of the log".into())
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(match (name, args) {
        // What fakes.php writes around a double: it changes nothing of it.
        ("mockTarget", [spy]) if plain_object(spy).is_some_and(|(class, _)| class == LOG_SPY) => Some(spy.clone()),
        _ => None,
    })
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (class.trim_start_matches('\\'), name, args) {
        ("Illuminate\\Support\\Facades\\Log" | "Log", "spy", []) => {
            crate::browser_data::logs()?;
            // The lines of before are not of this spy.
            crate::browser_data::logged()?;
            WORKED.set(false);
            log(|log| *log = Logs { spied: true, listeners: std::mem::take(&mut log.listeners), ..Logs::default() });
            object(LOG_SPY, Vec::new())
        }
        ("Illuminate\\Support\\Facades\\Log" | "Log", "shouldReceive" | "shouldNotReceive" | "expects", [_, ..]) if !log(|log| log.spied) => double(name, args)?,
        ("Illuminate\\Support\\Facades\\Log" | "Log", level, args) if is_level(level) && log(|log| log.double.is_some()) => {
            tell()?;
            doubles::call(&log(|log| log.double.clone()).ok_or("a double of the log")?, level, args)?
        }
        ("Illuminate\\Support\\Facades\\Log" | "Log", "getFacadeRoot", []) if log(|log| log.spied) => object(LOG_SPY, Vec::new()),
        ("Illuminate\\Support\\Facades\\Log" | "Log", "shouldHaveReceived" | "shouldNotHaveReceived", _) if log(|log| log.spied) => received(name, args)?,
        ("Illuminate\\Support\\Facades\\Log" | "Log", "listen", [listener @ Callback(_)]) => listen(listener)?,
        ("Illuminate\\Support\\Facades\\Event" | "Event", "listen", [event, listener @ Callback(_)]) if string(event)?.trim_start_matches('\\') == "Illuminate\\Log\\Events\\MessageLogged" => listen(listener)?,
        // What the test, or what makes its rows, writes to the log itself.
        ("Illuminate\\Support\\Facades\\Log" | "Log", "debug" | "info" | "notice" | "warning" | "error" | "critical" | "alert" | "emergency", [message, rest @ ..]) if rest.len() <= 1 => {
            if log(|log| log.spied || !log.listeners.is_empty()) {
                // The application's come first: they were written before.
                read_lines()?;
                log(|log| log.lines.push(Line { level: name.to_owned(), message: message.clone(), context: rest.first().cloned(), own: true }));
            }
            Null
        }
        _ => return Ok(None),
    }))
}

fn listen(listener: &Value) -> Result<Value> {
    tell()?;
    crate::browser_data::logs()?;
    if log(|log| log.listeners.is_empty()) {
        read_lines()?;
        log(|log| log.told = log.lines.len());
    }
    log(|log| log.listeners.push(listener.clone()));
    Ok(Null)
}

pub fn method(class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    match class {
        LOG_SPY if matches!(name, "shouldHaveReceived" | "shouldNotHaveReceived") => received(name, args).map(Some),
        VERIFICATION => verification(properties, name, args).map(Some),
        _ => Ok(None),
    }
}

/// `shouldHaveReceived('warning')` checks at once that there was one, and gives what narrows it.
fn received(name: &str, args: &[Value]) -> Result<Value> {
    let [level, given @ ..] = args else { return Err(format!("needs PHP ({name}() without a method)").into()) };
    let asked = match given {
        [] | [Null] => Null,
        [asked @ (Array(_) | Callback(_))] => asked.clone(),
        _ => return Err(format!("needs PHP ({name}() with these arguments)").into()),
    };
    if name == "shouldNotHaveReceived" {
        let count = matching(level, &asked, 0, Some(0))?;
        return if count == 0 { Ok(Null) } else { failed(format!("the log had {count} lines of {} like that", string(level)?)) };
    }
    checked(level.clone(), asked, 1, None)
}

/// Mockery checks the calls again after each condition, with the limits that it has by then.
fn checked(level: Value, asked: Value, least: i64, most: Option<i64>) -> Result<Value> {
    let count = matching(&level, &asked, least, most)?;
    if count < least || most.is_some_and(|most| count > most) {
        let lines = log(|log| log.lines.iter().map(|line| format!("{}: {} {}", line.level, shown(&line.message), line.context.as_ref().map(shown).unwrap_or_default())).collect::<Vec<_>>());
        return failed(format!("the log had {count} lines of {} like that; it has {lines:?}", string(&level)?));
    }
    Ok(object(VERIFICATION, vec![("level".into(), level), ("asked".into(), asked), ("least".into(), Int(least)), ("most".into(), most.map_or(Null, Int))]))
}

fn verification(properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let property = |name: &str| steps::property(properties, name).clone();
    let (level, asked, bound) = (property("level"), property("asked"), property("bound"));
    let number = |value: &Value| if let Int(value) = value { Some(*value) } else { None };
    let (least, most) = (number(&property("least")).unwrap_or(1), number(&property("most")));
    let times = |count: i64| match &bound {
        Text(bound) if bound == b"atLeast" => checked(level.clone(), asked.clone(), count, None),
        Text(_) => checked(level.clone(), asked.clone(), 0, Some(count)),
        _ => checked(level.clone(), asked.clone(), count, Some(count)),
    };
    match (name, args) {
        ("with", args) => checked(level, list_of(args.iter().cloned()), least, most),
        ("withArgs", [asked @ (Array(_) | Callback(_))]) => checked(level, asked.clone(), least, most),
        ("withNoArgs", []) => checked(level, list![], least, most),
        ("withAnyArgs", []) => checked(level, Null, least, most),
        ("once", []) => times(1),
        ("twice", []) => times(2),
        ("times", [Int(count)]) => times(*count),
        ("between", [Int(least), Int(most)]) => checked(level, asked, *least, Some(*most)),
        ("atLeast" | "atMost", []) => Ok(object(VERIFICATION, vec![("level".into(), level), ("asked".into(), asked), ("bound".into(), text(name))])),
        _ => Err(format!("needs PHP (->{name}() of what a spy received)").into()),
    }
}

/// How many lines of a level have the arguments asked, the message and its context when there is one. An error when that
/// doesn't say whether there are `least` and no more than `most`.
fn matching(level: &Value, asked: &Value, least: i64, most: Option<i64>) -> Result<i64> {
    read_lines()?;
    let level = string(level)?;
    let mut count = 0;
    for Line { message, context, own, .. } in log(|log| log.lines.clone()).into_iter().filter(|line| line.level == level) {
        let args: Vec<Value> = std::iter::once(message).chain(context).collect();
        if let ([message], false, [asked, Array(context)]) = (args.as_slice(), own, wrapped(asked).as_slice()) {
            if context.is_empty() && accepts(asked, message)? {
                return Err("needs PHP (whether the application gave its line of the log an empty context)".into());
            }
        }
        let fits = match asked {
            Null => true,
            Callback(_) => invoke(asked, args)?.truthy(),
            asked => {
                let asked = wrapped(asked);
                let mut fits = asked.len() == args.len();
                for (asked, arg) in asked.iter().zip(&args) {
                    fits = fits && accepts(asked, arg)?;
                }
                fits
            }
        };
        count += i64::from(fits);
    }
    let is_settled = most.map_or(count >= least, |most| count > most);
    if !is_settled && WORKED.get() && !LEVELS.contains(&level.as_str()) {
        return Err(format!("needs PHP (Log::{level}() of the application, which `tracing` has no level for)").into());
    }
    Ok(count)
}

/// Whether Mockery takes this argument for the one asked, as a double does.
fn accepts(asked: &Value, arg: &Value) -> Result<bool> {
    match plain_object(asked) {
        Some((class, _)) if class == super::doubles::MATCHER => super::doubles::fits(asked, arg),
        Some((class, _)) => Err(format!("needs PHP (the matcher {class})").into()),
        None => super::doubles::fits(asked, arg),
    }
}
