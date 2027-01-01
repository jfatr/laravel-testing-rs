// `Process::fake()`: the commands that the application in Rust runs, answered by the test. As in PHP, one that no fake
// answers runs for real and nobody records it. `double()` is for the helpers of a project, whose double stands for a
// service that runs a program.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::answers::*;
use laravel::process::{self, FakeResult, Invocation, ProcessFake};
use laravel::str::Str;

const RESULT: &str = "Illuminate\\Process\\FakeProcessResult";
const SEQUENCE: &str = "Illuminate\\Process\\FakeProcessSequence";
/// What a double answers for a program that doesn't end in time: PHP's gives no result of a process then.
pub const TIMED_OUT: &str = "Symfony\\Component\\Process\\Exception\\ProcessTimedOutException";
/// What a double answers for a program that is not in the machine.
pub const MISSING: &str = "A program that is not in the machine";
/// What a double answers for what it leaves to its parent: the program runs.
pub const REALLY: &str = "A program that runs";
const PENDING: &str = "Illuminate\\Process\\PendingProcess";

/// The results of a `Process::sequence()` that are left, and the one that it gives without any.
#[derive(Default)]
struct Results {
    left: VecDeque<FakeResult>,
    empty: Option<FakeResult>,
}

type Sequence = Arc<Mutex<Results>>;
type Answer = Arc<dyn Fn(&Invocation) -> FakeResult + Send + Sync>;

/// Who answers each command: the first pattern that fits.
#[derive(Default)]
struct Rules {
    doubles: Vec<(String, Answer)>,
    given: Vec<(String, Answer)>,
    /// The programs that PHP doesn't run, since an extension of its own does their work: `Process::extensions`.
    extensions: Vec<String>,
    prevents_strays: bool,
    ran: Vec<Invocation>,
}

type Shared = Arc<Mutex<Rules>>;

thread_local! {
    static FAKE: RefCell<Option<(ProcessFake, Shared)>> = const { RefCell::new(None) };
    static SEQUENCES: RefCell<Vec<Sequence>> = const { RefCell::new(Vec::new()) };
}

/// The commands run again once the case ends.
pub fn end() {
    FAKE.take();
    SEQUENCES.take();
}

fn change(with: impl FnOnce(&mut Rules)) -> Result<()> {
    if FAKE.with_borrow(Option::is_none) {
        let extensions = match helper("Process::extensions") {
            Some(helper) => array_items(helper(Vec::new())?).iter().map(|(_, name)| string(name)).collect::<Result<_>>()?,
            None => Vec::new(),
        };
        let rules = Shared::new(Mutex::new(Rules { extensions, ..Rules::default() }));
        FAKE.set(Some((fake_with(rules.clone()), rules)));
    }
    FAKE.with_borrow(|fake| {
        if let Some((_, rules)) = fake {
            with(&mut locked(rules));
        }
    });
    Ok(())
}

fn fake_with(rules: Shared) -> ProcessFake {
    let home = asks::Home::here();
    here(process::fake).with("*", move |invocation: &Invocation| {
        answer(&rules, invocation).unwrap_or_else(|why| {
            home.fail(&why);
            process::result().failed_to_start(std::io::ErrorKind::Other)
        })
    })
}

/// The same answers in the application that the case goes on in.
pub fn follow() {
    if let Some((_, rules)) = FAKE.take() {
        FAKE.set(Some((fake_with(rules.clone()), rules)));
    }
}

/// The commands that fit the pattern are answered by the function, before any fake of the test: PHP asks the double, and
/// runs nothing. The last double of a program is the one that counts.
pub fn double(pattern: &str, function: &Value) -> Result<()> {
    let answer = handler(function)?;
    change(|rules| {
        rules.doubles.retain(|(known, _)| known != pattern);
        rules.doubles.push((pattern.to_owned(), answer));
    })
}

fn answer(rules: &Shared, invocation: &Invocation) -> std::result::Result<FakeResult, String> {
    let fits = |known: &[(String, Answer)]| known.iter().find(|(pattern, _)| invocation.command().resembles(pattern)).map(|(_, answer)| answer.clone());
    let (double, given, prevents, is_an_extension) = {
        let rules = locked(rules);
        let is_an_extension = rules.extensions.iter().any(|name| invocation.program() == name.as_str());
        (fits(&rules.doubles), fits(&rules.given), rules.prevents_strays, is_an_extension)
    };
    // Outside the lock: what answers may run another process.
    Ok(match (double, given) {
        (Some(double), _) => double(invocation),
        _ if is_an_extension => really(invocation)?,
        (None, Some(given)) => {
            let result = given(invocation);
            locked(rules).ran.push(invocation.clone());
            result
        }
        (None, None) if prevents => process::result().failed_to_start(std::io::ErrorKind::Other),
        (None, None) => really(invocation)?,
    })
}

/// What the command does without a fake.
fn really(invocation: &Invocation) -> std::result::Result<FakeResult, String> {
    let mut command = std::process::Command::new(invocation.program());
    command.args(invocation.arguments()).current_dir(invocation.path());
    if !invocation.inherits_env() {
        command.env_clear();
    }
    for name in variables(invocation).ok_or("needs PHP (a process that no fake answers: laravel-rust doesn't tell the variables that the application gives it)")? {
        match invocation.env(&name) {
            Some(value) => command.env(&name, value),
            None => command.env_remove(&name),
        };
    }
    let mut ran = || -> std::io::Result<Option<std::process::Output>> {
        use std::io::{Read, Write};
        use std::process::Stdio;
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let (stdin, input) = (child.stdin.take(), invocation.input().unwrap_or_default().to_vec());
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
        let ends = invocation.timeout().map(|timeout| std::time::Instant::now() + *timeout);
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
    };
    Ok(match ran() {
        // One that a signal ended has no code, which a fake can't say.
        Ok(Some(output)) => process::result().output(output.stdout).error_output(output.stderr).exit_code(output.status.code().unwrap_or(137)),
        Ok(None) => process::result().timed_out(),
        Err(error) => process::result().failed_to_start(error.kind()),
    })
}

/// The variables that the application gives the process, whose names laravel-rust tells only in what it prints of it.
fn variables(invocation: &Invocation) -> Option<Vec<String>> {
    let printed = format!("{invocation:?}");
    let names = printed.rsplit_once(", env: ").and_then(|(_, rest)| rest.split_once(']')).map(|(names, _)| format!("{names}]"));
    serde_json::from_str(&names?).ok()
}

/// What `FakeProcessResult` makes of an output: it ends in one new line, unless it is a list of lines.
fn output(given: &Value) -> Result<Vec<u8>> {
    let trimmed = |line: &[u8]| {
        let end = line.iter().rposition(|byte| *byte != b'\n').map_or(0, |last| last + 1);
        line[..end].to_vec()
    };
    match given {
        Null => Ok(Vec::new()),
        // empty() of PHP: '0' is too.
        Text(line) if line.is_empty() || line == b"0" => Ok(Vec::new()),
        Text(line) => Ok([trimmed(line), b"\n".to_vec()].concat()),
        Array(lines) => {
            let lines = lines.iter().map(|(_, line)| Ok(trimmed(&bytes_of(line)?))).collect::<Result<Vec<_>>>()?;
            Ok(trimmed(&lines.join(&b'\n')))
        }
        other => Err(format!("needs PHP (the output {} of a process)", shown(other)).into()),
    }
}

/// What a function answers: a double may leave the process as it is.
fn answered(given: &Value, invocation: &Invocation) -> Result<FakeResult> {
    match plain_object(given) {
        Some((class, _)) if class == REALLY => Ok(really(invocation)?),
        Some((class, _)) if class == TIMED_OUT => Ok(process::result().timed_out()),
        Some((class, _)) if class == MISSING => Ok(process::result().failed_to_start(std::io::ErrorKind::NotFound)),
        _ => result_of(given),
    }
}

fn result_of(given: &Value) -> Result<FakeResult> {
    if let Some((class, properties)) = plain_object(given) {
        if class != RESULT {
            return Err(format!("needs PHP ({class} as the result of a process)").into());
        }
        let of = |name: &str| property(&properties, name);
        return Ok(process::result().output(bytes_of(of("output"))?).error_output(bytes_of(of("errorOutput"))?).exit_code(int_of(of("exitCode"))? as i32));
    }
    Ok(match given {
        Int(code) => process::result().exit_code(*code as i32),
        _ => process::result().output(output(given)?),
    })
}

fn sequence_of(given: &Value) -> Option<Sequence> {
    let (class, properties) = plain_object(given)?;
    let index = int_of(&properties.iter().find(|(name, _)| name == "index")?.1).ok()?;
    (class == SEQUENCE).then(|| SEQUENCES.with_borrow(|all| all.get(index as usize).cloned())).flatten()
}

/// The next result, or that of a command that doesn't start: PHP throws once a sequence is empty.
fn next(sequence: &Sequence) -> FakeResult {
    let mut results = locked(sequence);
    let next = results.left.pop_front().or_else(|| results.empty.clone());
    next.unwrap_or_else(|| process::result().failed_to_start(std::io::ErrorKind::Other))
}

fn handler(given: &Value) -> Result<Answer> {
    if let Some(sequence) = sequence_of(given) {
        return Ok(Arc::new(move |_: &Invocation| next(&sequence)));
    }
    // A function of the test runs in the thread of the case, where its PHP is.
    let Callback(id) = given else {
        let result = result_of(given)?;
        return Ok(Arc::new(move |_: &Invocation| result.clone()));
    };
    let (id, home) = (*id, asks::Home::here());
    Ok(Arc::new(move |invocation: &Invocation| {
        let invocation = invocation.clone();
        let work = move || {
            let given = invoke(&Callback(id), vec![pending(&invocation)]).map_err(|error| if error.to_string().contains("needs PHP") { error.to_string() } else { format!("needs PHP (Process::fake() with a function that throws: {error})") })?;
            match sequence_of(&given) {
                Some(sequence) => Ok(next(&sequence)),
                None => answered(&given, &invocation).map_err(|error| error.to_string()),
            }
        };
        home.run("Process::fake() with a function", work).unwrap_or_else(|why| {
            home.fail(&why);
            process::result().failed_to_start(std::io::ErrorKind::Other)
        })
    }))
}

/// The process as the functions of the test read it: its command is the list of its words, as an application in PHP that
/// doesn't use the shell gives it.
fn pending(invocation: &Invocation) -> Value {
    let words = std::iter::once(invocation.program().to_string_lossy().into_owned()).chain(invocation.arguments().iter().map(|word| word.to_string_lossy().into_owned()));
    object(
        PENDING,
        vec![
            ("command".into(), list_of(words.map(|word| text(&word)))),
            ("the line".into(), text(invocation.command())),
            ("path".into(), text(&invocation.path().to_string_lossy())),
            ("timeout".into(), invocation.timeout().map_or(Null, |timeout| Int(timeout.as_secs() as i64))),
            ("input".into(), invocation.input().map_or(Null, |input| Text(input.to_vec()))),
        ],
    )
}

fn ran() -> Result<Vec<Value>> {
    FAKE.with_borrow(|fake| fake.as_ref().map(|(_, rules)| locked(rules).ran.iter().map(pending).collect())).ok_or_else(|| "Process::assert…() without Process::fake()".into())
}

/// Whether a process is the one that an assertion asks for: by its command, as a text or as its words, or by a function.
fn is_asked(asked: &Value, process: &Value) -> Result<bool> {
    let of = |name: &str| property_of(process, name);
    match asked {
        Callback(_) => {
            let result = object("the result of a process, which only PHP keeps", Vec::new());
            Ok(invoke(asked, vec![process.clone(), result])?.truthy())
        }
        Array(_) => Ok(of("command") == *asked),
        _ => Ok(of("the line") == *asked),
    }
}

pub fn facade(name: &str, args: &[Value]) -> Result<Value> {
    let count = |asked: &Value| ran()?.iter().try_fold(0, |found, process| Ok::<_, Box<dyn std::error::Error>>(found + i64::from(is_asked(asked, process)?)));
    match (name, args) {
        ("fake", [] | [Null]) => {
            let handler = handler(&text(""))?;
            change(|rules| rules.given.push(("*".to_owned(), handler)))?;
        }
        ("fake", [function @ Callback(_)]) => {
            let handler = handler(function)?;
            change(|rules| rules.given.push(("*".to_owned(), handler)))?;
        }
        ("fake", [Array(handlers)]) => {
            change(|_| ())?;
            for (pattern, given) in handlers {
                let pattern = if let Int(_) = pattern { "*".to_owned() } else { string(pattern)? };
                let handler = handler(given)?;
                change(|rules| rules.given.push((pattern, handler)))?;
            }
        }
        ("result", given) if given.len() <= 3 => {
            let of = |at: usize| output(given.get(at).unwrap_or(&Null)).map(Text);
            let code = given.get(2).cloned().unwrap_or(Int(0));
            return Ok(object(RESULT, vec![("output".into(), of(0)?), ("errorOutput".into(), of(1)?), ("exitCode".into(), code)]));
        }
        ("sequence", [] | [Array(_)]) => {
            let left = args.first().map(|given| array_items(given.clone())).unwrap_or_default();
            let left = left.iter().map(|(_, given)| result_of(given)).collect::<Result<_>>()?;
            let index = SEQUENCES.with_borrow_mut(|all| {
                all.push(Arc::new(Mutex::new(Results { left, empty: None })));
                all.len() - 1
            });
            return Ok(object(SEQUENCE, vec![("index".into(), Int(index as i64))]));
        }
        ("preventStrayProcesses", [] | [Bool(true)]) => change(|rules| rules.prevents_strays = true)?,
        ("assertNothingRan", []) => {
            if let Some(process) = ran()?.first() {
                return steps::failed(format!("An unexpected process was invoked: {}", shown(process)));
            }
        }
        ("assertRan", [asked]) => {
            if count(asked)? == 0 {
                return steps::failed(format!("An expected process was not invoked: {}", shown(&list_of(ran()?))));
            }
        }
        ("assertRanTimes", [asked, rest @ ..]) if rest.len() <= 1 => {
            let (wanted, found) = (rest.first().map_or(Ok(1), int_of)?, count(asked)?);
            if wanted != found {
                return steps::failed(format!("An expected process ran {found} times instead of {wanted} times."));
            }
        }
        ("assertNotRan" | "assertDidntRun", [asked]) => {
            if count(asked)? > 0 {
                return steps::failed("An unexpected process was invoked.");
            }
        }
        ("assertRanInOrder", [Array(asked)]) => {
            let ran = ran()?;
            if ran.len() != asked.len() {
                return steps::failed(format!("{} processes were invoked, and not {}.", ran.len(), asked.len()));
            }
            for (index, ((_, asked), process)) in asked.iter().zip(&ran).enumerate() {
                if !is_asked(asked, process)? {
                    return steps::failed(format!("An expected process (#{}) was not invoked.", index + 1));
                }
            }
        }
        _ => return Err(format!("needs PHP (Process::{name}() with these arguments)").into()),
    }
    Ok(Null)
}

/// `Process::sequence()->push($result)->whenEmpty($result)`.
pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some(sequence) = sequence_of(target) else { return Ok(None) };
    let mut results = locked(&sequence);
    match (name, args) {
        ("push", [given]) => results.left.push_back(result_of(given)?),
        ("whenEmpty", [given]) => results.empty = Some(result_of(given)?),
        ("dontFailWhenEmpty", []) => results.empty = Some(process::result()),
        ("isEmpty", []) => return Ok(Some(Bool(results.left.is_empty()))),
        _ => return Err(format!("needs PHP (->{name}() of Process::sequence())").into()),
    }
    Ok(Some(target.clone()))
}
