// The objects of Laravel, Symfony and Octane that a test makes itself and that work on their own, without anything of
// the application: a program that it runs, a Fluent, a recipient without a model, and the end of a request of Octane.

use super::steps::{list_of, property};
use super::*;

const PROCESS: &str = "Symfony\\Component\\Process\\Process";
const PROCESS_FAILED: &str = "Symfony\\Component\\Process\\Exception\\ProcessFailedException";
const PROCESS_TIMED_OUT: &str = "Symfony\\Component\\Process\\Exception\\ProcessTimedOutException";
pub const FLUENT: &str = "Illuminate\\Support\\Fluent";
const RECIPIENT: &str = "Illuminate\\Notifications\\AnonymousNotifiable";
const SOFT_DELETES: &str = "Illuminate\\Database\\Eloquent\\SoftDeletingScope";
pub const ROUTER: &str = "Illuminate\\Routing\\Router";
/// The route of the last request, which nobody can tell: the application in Rust has no object for it.
const LAST_ROUTE: &str = "the route of the last request";
const OCTANE_EVENTS: &str = "Laravel\\Octane\\Events\\";

pub fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    Ok(Some(match (class, args) {
        (PROCESS, [command @ Array(_), rest @ ..]) if rest.len() <= 4 => process(command.clone(), rest)?,
        (FLUENT, [] | [Array(_)]) => fluent(args.first())?,
        (SOFT_DELETES, []) => object(SOFT_DELETES, Vec::new()),
        (RECIPIENT, []) => object(RECIPIENT, vec![("routes".into(), list![])]),
        // What ends one request and begins the next: its application, that of the request, and what the request had.
        _ if class.starts_with(OCTANE_EVENTS) => {
            let names: &[&str] = match (&class[OCTANE_EVENTS.len()..], args.len()) {
                ("RequestReceived", 3) => &["app", "sandbox", "request"],
                ("RequestHandled", 3) => &["sandbox", "request", "response"],
                ("RequestTerminated", 4) => &["app", "sandbox", "request", "response"],
                _ => return Ok(None),
            };
            object(class, names.iter().zip(args).map(|(name, value)| ((*name).to_owned(), value.clone())).collect())
        }
        _ => return Ok(None),
    }))
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    Ok(Some(match (class, name, args) {
        (PROCESS, "fromShellCommandline", [line @ Text(_), rest @ ..]) if rest.len() <= 4 => {
            if string(line)?.contains("\"${:") {
                return Err("needs PHP (Process::fromShellCommandline() with a place for a variable)".into());
            }
            process(line.clone(), rest)?
        }
        // The facade of Laravel has the same short name.
        (PROCESS, _, _) => return Err(format!("needs PHP ({class}::{name}())").into()),
        (FLUENT, "make", [] | [Array(_)]) => fluent(args.first())?,
        // The evaluator keeps none: each call of a facade asks the application again.
        ("Illuminate\\Support\\Facades\\Facade", "clearResolvedInstances", []) | ("Illuminate\\Support\\Facades\\Facade", "clearResolvedInstance", [Text(_)]) => Null,
        _ => return Ok(None),
    }))
}

pub fn method_of(target: &Value, class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    match class {
        PROCESS => process_method(target, properties, name, args).map(Some),
        FLUENT => fluent_method(target, properties, name, args).map(Some),
        RECIPIENT => Ok(Some(match (name, args) {
            ("route", [channel, _]) if *channel == text("database") => {
                let message = "The database channel does not support on-demand notifications.";
                return Err(thrown("InvalidArgumentException", message)?);
            }
            ("route", [channel, route]) => {
                let mut routes = array_items(property(properties, "routes").clone());
                match routes.iter_mut().find(|(known, _)| known == channel) {
                    Some(entry) => entry.1 = route.clone(),
                    None => routes.push((channel.clone(), route.clone())),
                }
                set_property(target, "routes", Array(routes));
                target.clone()
            }
            ("routeNotificationFor", [channel, ..]) => property(properties, "routes").plain_entry(channel).cloned().unwrap_or(Null),
            ("getKey", []) => Null,
            _ => return Err(format!("needs PHP (->{name}() of an AnonymousNotifiable)").into()),
        })),
        ROUTER => match (name, args) {
            ("getCurrentRoute" | "current", []) => Ok(Some(object(LAST_ROUTE, Vec::new()))),
            _ => Err(format!("needs PHP (->{name}() of the router)").into()),
        },
        LAST_ROUTE => match (name, args) {
            // The application in Rust keeps no controller from one request to the next.
            ("flushController", []) => Ok(Some(Null)),
            _ => Err(format!("needs PHP (->{name}() of {LAST_ROUTE})").into()),
        },
        _ => Ok(None),
    }
}

fn thrown(class: &str, message: &str) -> Result<Box<dyn std::error::Error>> {
    super::language::thrown(&object(class, vec![("message".into(), text(message)), ("code".into(), Int(0)), ("previous".into(), Null)]))
}

// --- Illuminate\Support\Fluent -----------------------------------------------------------

/// Its attributes are the properties of the object: that is how it is read and written.
fn fluent(attributes: Option<&Value>) -> Result<Value> {
    let attributes = attributes.cloned().map(array_items).unwrap_or_default();
    Ok(object(FLUENT, attributes.iter().map(|(key, value)| Ok((string(key)?, value.clone()))).collect::<Result<_>>()?))
}

fn fluent_method(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    // PHP makes a number of a key that is one.
    let whole = || Array(properties.iter().map(|(key, value)| (key.parse().ok().filter(|number: &i64| number.to_string() == *key).map_or_else(|| text(key), Int), value.clone())).collect());
    Ok(match (name, args) {
        ("toArray" | "getAttributes" | "all" | "jsonSerialize", []) => whole(),
        ("get", [key]) => super::function("data_get", vec![whole(), key.clone()])?,
        ("get", [key, default]) => super::function("data_get", vec![whole(), key.clone(), default.clone()])?,
        ("fill", [Array(attributes)]) => {
            for (key, value) in attributes {
                set_property(target, &string(key)?, value.clone());
            }
            target.clone()
        }
        ("toJson", options) if options.len() <= 1 => super::function("json_encode", std::iter::once(whole()).chain(options.iter().cloned()).collect())?,
        ("isEmpty", []) => Bool(properties.is_empty()),
        ("isNotEmpty", []) => Bool(!properties.is_empty()),
        // Any name that it has no method for is an attribute, and only PHP has all of its methods.
        _ => return Err(format!("needs PHP (->{name}() of a Fluent)").into()),
    })
}

// --- Symfony\Component\Process\Process ---------------------------------------------------

/// The arguments after the command: the folder, the variables, the input and the seconds.
fn process(command: Value, rest: &[Value]) -> Result<Value> {
    let of = |at: usize| rest.get(at).cloned().unwrap_or(Null);
    let made = object(PROCESS, vec![("command".into(), command), ("cwd".into(), of(0)), ("env".into(), of(1))]);
    set_property(&made, "input", input_of(&of(2))?);
    set_property(&made, "timeout", timeout_of(rest.get(3).unwrap_or(&Int(60)))?);
    Ok(made)
}

fn input_of(given: &Value) -> Result<Value> {
    match given {
        Null | Text(_) => Ok(given.clone()),
        Int(_) | Float(_) | Bool(_) => string(given).map(|given| text(&given)),
        other => Err(format!("needs PHP (the input {} of a process)", shown(other)).into()),
    }
}

/// None for zero, as in PHP.
fn timeout_of(given: &Value) -> Result<Value> {
    let seconds = if *given == Null { 0.0 } else { given.number()? };
    if seconds < 0.0 {
        return Err(thrown("Symfony\\Component\\Process\\Exception\\InvalidArgumentException", "The timeout value must be a valid positive integer or float number.")?);
    }
    Ok(if seconds == 0.0 { Null } else { Float(seconds) })
}

/// The command as `getCommandLine()` says it: each word for a shell.
fn line_of(command: &Value) -> Result<String> {
    let Array(words) = command else { return string(command) };
    let word = |word: &Value| Ok(match string(word)? {
        word if word.is_empty() => "\"\"".to_owned(),
        word => format!("'{}'", word.replace('\'', "'\\''")),
    });
    Ok(words.iter().map(|(_, given)| word(given)).collect::<Result<Vec<_>>>()?.join(" "))
}

fn folder_of(properties: &[(String, Value)]) -> Result<String> {
    match property(properties, "cwd") {
        Null => string(&super::function("getcwd", Vec::new())?),
        folder => string(folder),
    }
}

/// Runs it to its end: the code that it ends with.
fn run(target: &Value, properties: &[(String, Value)], more: &[(Value, Value)]) -> Result<i64> {
    let given = property(properties, "command");
    let words = if let Array(words) = given { words.iter().map(|(_, word)| string(word)).collect::<Result<Vec<_>>>()? } else { vec!["/bin/sh".to_owned(), "-c".to_owned(), string(given)?] };
    let (program, rest) = words.split_first().ok_or("needs PHP (a process without a command)")?;
    let folder = folder_of(properties)?;
    if !std::path::Path::new(&folder).is_dir() {
        return Err(thrown("Symfony\\Component\\Process\\Exception\\RuntimeException", &format!("The provided cwd \"{folder}\" does not exist."))?);
    }
    let mut command = std::process::Command::new(program);
    command.args(rest).current_dir(&folder);
    // Its own over those of this process. `false` leaves one out, and the ones of run() come last.
    for (name, value) in array_items(property(properties, "env").clone()).iter().chain(more) {
        match value {
            Bool(false) => command.env_remove(string(name)?),
            value => command.env(string(name)?, string(value)?),
        };
    }
    let input = if *property(properties, "input") == Null { Vec::new() } else { bytes_of(property(properties, "input"))? };
    let timeout = if let Float(seconds) = property(properties, "timeout") { Some(std::time::Duration::from_secs_f64(*seconds)) } else { None };
    let (code, output, error) = match finish(&mut command, input, timeout) {
        Ok(Some(ended)) => match ended.status.code() {
            Some(code) => (i64::from(code), Text(ended.stdout), Text(ended.stderr)),
            None => return Err("needs PHP (a process that a signal ended)".into()),
        },
        Ok(None) => {
            let seconds = string(property(properties, "timeout"))?;
            return Err(thrown(PROCESS_TIMED_OUT, &format!("The process \"{}\" exceeded the timeout of {seconds} seconds.", line_of(given)?))?);
        }
        // What the shell says of it is in the words of the system.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (127, text(""), Null),
        Err(error) => return Err(format!("needs PHP (a process that doesn't start: {error})").into()),
    };
    for (name, value) in [("exitCode", Int(code)), ("output", output), ("errorOutput", error)] {
        set_property(target, name, value);
    }
    Ok(code)
}

/// The program with its input, until it ends. None when its time is over before.
pub fn finish(command: &mut std::process::Command, input: Vec<u8>, timeout: Option<std::time::Duration>) -> std::io::Result<Option<std::process::Output>> {
    use std::io::{Read, Write};
    use std::process::Stdio;
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let stdin = child.stdin.take();
    // One that ends without reading all of it is no error.
    std::thread::spawn(move || stdin.map(|mut stdin| stdin.write_all(&input)));
    fn read(from: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut read = Vec::new();
            let _ = from.map(|mut from| from.read_to_end(&mut read));
            read
        })
    }
    let (stdout, stderr) = (read(child.stdout.take()), read(child.stderr.take()));
    let ends = timeout.map(|timeout| std::time::Instant::now() + timeout);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if ends.is_some_and(|ends| std::time::Instant::now() > ends) {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    Ok(Some(std::process::Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() }))
}

fn process_method(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    // What it says of a run, once there was one.
    let ran = |name: &str| match properties.iter().find(|(known, _)| known == name) {
        None => Err(format!("needs PHP (the {name} of a process that hasn't run)").into()),
        Some((_, Null)) => Err::<Value, Box<dyn std::error::Error>>("needs PHP (what the system says of a program that isn't there)".into()),
        Some((_, value)) => Ok(value.clone()),
    };
    let set = |name: &str, value: Value| {
        set_property(target, name, value);
        target.clone()
    };
    Ok(match (name, args) {
        ("run" | "mustRun", [] | [Null] | [Null, Array(_)]) => {
            let more = args.get(1).cloned().map(array_items).unwrap_or_default();
            let code = run(target, properties, &more)?;
            if name == "run" {
                return Ok(Int(code));
            }
            if code != 0 {
                return Err(thrown(PROCESS_FAILED, &failure(target)?)?);
            }
            target.clone()
        }
        ("getOutput", []) => ran("output")?,
        ("getErrorOutput", []) => ran("errorOutput")?,
        ("getExitCode", []) => properties.iter().find(|(known, _)| known == "exitCode").map_or(Null, |(_, code)| code.clone()),
        ("isSuccessful", []) => Bool(properties.iter().any(|(known, code)| known == "exitCode" && *code == Int(0))),
        ("isRunning", []) => Bool(false),
        ("isStarted", []) => Bool(properties.iter().any(|(known, _)| known == "exitCode")),
        ("setTimeout", [seconds]) => set("timeout", timeout_of(seconds)?),
        ("getTimeout", []) => property(properties, "timeout").clone(),
        ("setInput", [input]) => set("input", input_of(input)?),
        ("getInput", []) => property(properties, "input").clone(),
        ("setEnv", [variables @ Array(_)]) => set("env", variables.clone()),
        ("getEnv", []) => if *property(properties, "env") == Null { list![] } else { property(properties, "env").clone() },
        ("setWorkingDirectory", [folder @ Text(_)]) => set("cwd", folder.clone()),
        ("getWorkingDirectory", []) => text(&folder_of(properties)?),
        ("getCommandLine", []) => text(&line_of(property(properties, "command"))?),
        _ => return Err(format!("needs PHP (->{name}() of a process)").into()),
    })
}

/// The message of its ProcessFailedException.
fn failure(target: &Value) -> Result<String> {
    let (_, properties) = plain_object(target).ok_or("a process")?;
    let code = int_of(property(&properties, "exitCode"))?;
    let why = match code {
        1 => "General error",
        2 => "Misuse of shell builtins",
        126 => "Invoked command cannot execute",
        127 => "Command not found",
        128 => "Invalid exit argument",
        129.. => return Err(format!("needs PHP (what Symfony calls the exit code {code})").into()),
        _ => "Unknown error",
    };
    let said = |name: &str| if *property(&properties, name) == Null { Err("needs PHP (what the system says of a program that isn't there)".into()) } else { string(property(&properties, name)) };
    Ok(format!(
        "The command \"{}\" failed.\n\nExit Code: {code}({why})\n\nWorking directory: {}\n\nOutput:\n================\n{}\n\nError Output:\n================\n{}",
        line_of(property(&properties, "command"))?,
        folder_of(&properties)?,
        said("output")?,
        said("errorOutput")?
    ))
}
