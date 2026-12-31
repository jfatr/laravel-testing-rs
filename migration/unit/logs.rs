// Log::spy(), Log::listen() and Event::listen(MessageLogged): what the application in Rust writes to its log with
// `tracing`, as Laravel's logger would tell it. Compiled inside backend.rs.

use super::answers::{list_of, wrapped};

const LOG_SPY: &str = "Mockery\\LegacyMockInterface";
const VERIFICATION: &str = "Mockery\\VerificationDirector";

/// What a case reads of the log.
#[derive(Default)]
pub struct Logs {
    /// The level, the message and the context of each line, in order.
    lines: Vec<(String, Value, Value)>,
    spied: bool,
    listeners: Vec<Value>,
    /// How many of the lines the listeners had.
    told: usize,
}

fn failed<T>(why: String) -> Result<T> {
    Err(Box::new(Failed(why)))
}

fn log<T>(read: impl FnOnce(&mut Logs) -> T) -> T {
    STATE.with_borrow_mut(|state| read(&mut state.logs))
}

/// The lines that the application wrote since the last time.
fn read_lines() -> Result<()> {
    let lines = crate::browser_data::logged()?;
    log(|log| log.lines.extend(lines));
    Ok(())
}

/// The listeners run before the step that could read what they wrote.
pub fn tell() -> Result<()> {
    if log(|log| log.listeners.is_empty()) {
        return Ok(());
    }
    read_lines()?;
    let (lines, listeners) = log(|log| {
        let told = std::mem::replace(&mut log.told, log.lines.len());
        (log.lines[told..].to_vec(), log.listeners.clone())
    });
    for (level, message, context) in lines {
        for listener in &listeners {
            let event = object("Illuminate\\Log\\Events\\MessageLogged", vec![("level".into(), text(&level)), ("message".into(), message.clone()), ("context".into(), context.clone())]);
            invoke(listener, vec![event])?;
        }
    }
    Ok(())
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
            log(|log| *log = Logs { spied: true, listeners: std::mem::take(&mut log.listeners), ..Logs::default() });
            object(LOG_SPY, Vec::new())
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
                let context = rest.first().cloned().unwrap_or_else(|| list![]);
                log(|log| log.lines.push((name.to_owned(), message.clone(), context)));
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

pub fn method(target: &Value, class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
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
        let count = matching(level, &asked)?;
        return if count == 0 { Ok(Null) } else { failed(format!("the log had {count} lines of {} like that", string(level)?)) };
    }
    checked(level.clone(), asked, 1, None)
}

/// Mockery checks the calls again after each condition, with the limits that it has by then.
fn checked(level: Value, asked: Value, least: i64, most: Option<i64>) -> Result<Value> {
    let count = matching(&level, &asked)?;
    if count < least || most.is_some_and(|most| count > most) {
        let lines = log(|log| log.lines.iter().map(|(level, message, context)| format!("{level}: {} {}", shown(message), shown(context))).collect::<Vec<_>>());
        return failed(format!("the log had {count} lines of {} like that; it has {lines:?}", string(&level)?));
    }
    Ok(object(VERIFICATION, vec![("level".into(), level), ("asked".into(), asked), ("least".into(), Int(least)), ("most".into(), most.map_or(Null, Int))]))
}

fn verification(properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let property = |name: &str| properties.iter().find(|(key, _)| key == name).map_or(Null, |(_, value)| value.clone());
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

/// The lines of a level whose arguments, the message and its context when there is one, are those asked.
fn matching(level: &Value, asked: &Value) -> Result<i64> {
    read_lines()?;
    let level = string(level)?;
    let mut count = 0;
    for (_, message, context) in log(|log| log.lines.clone()).into_iter().filter(|(of, ..)| *of == level) {
        let mut args = vec![message];
        if !matches!(&context, Array(items) if items.is_empty()) {
            args.push(context);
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
    Ok(count)
}

/// Whether Mockery takes this argument for the one asked, which it compares as `==` does.
fn accepts(asked: &Value, arg: &Value) -> Result<bool> {
    match plain_object(asked) {
        Some((class, _)) if class == super::doubles::MATCHER => super::doubles::fits(asked, arg),
        Some((class, _)) => Err(format!("needs PHP (the matcher {class})").into()),
        None => Ok(loosely(arg, asked)),
    }
}
