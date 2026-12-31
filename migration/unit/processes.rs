// `Process::fake()`: the commands that the application in Rust runs, answered by the test and recorded by laravel-rust.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::answers::*;
use laravel::process::{self, FakeHandler, FakeResult, Invocation, ProcessFake};

const RESULT: &str = "Illuminate\\Process\\FakeProcessResult";
const SEQUENCE: &str = "Illuminate\\Process\\FakeProcessSequence";
const PENDING: &str = "Illuminate\\Process\\PendingProcess";

/// The results of a `Process::sequence()` that are left, and the one that it gives without any.
#[derive(Default)]
struct Results {
    left: VecDeque<FakeResult>,
    empty: Option<FakeResult>,
}

type Sequence = Arc<Mutex<Results>>;

thread_local! {
    static FAKE: RefCell<Option<ProcessFake>> = const { RefCell::new(None) };
    static SEQUENCES: RefCell<Vec<Sequence>> = const { RefCell::new(Vec::new()) };
}

/// The commands run again once the case ends.
pub fn end() {
    FAKE.take();
    SEQUENCES.take();
}

fn change(with: impl FnOnce(ProcessFake) -> ProcessFake) {
    let fake = FAKE.take().unwrap_or_else(|| here(process::fake));
    FAKE.set(Some(with(fake)));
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

fn result_of(given: &Value) -> Result<FakeResult> {
    if let Some((class, properties)) = plain_object(given) {
        if class != RESULT {
            return Err(format!("needs PHP ({class} as the result of a process)").into());
        }
        let of = |name: &str| properties.iter().find(|(known, _)| known == name).map_or(&Null, |(_, value)| value);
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
    let mut results = sequence.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let next = results.left.pop_front().or_else(|| results.empty.clone());
    next.unwrap_or_else(|| process::result().failed_to_start(std::io::ErrorKind::Other))
}

fn handler(given: &Value) -> Result<FakeHandler> {
    if let Some(sequence) = sequence_of(given) {
        return Ok(FakeHandler::from(move |_: &Invocation| next(&sequence)));
    }
    // A function of the test runs in the thread of the case, where its PHP is.
    let Callback(id) = given else { return Ok(result_of(given)?.into()) };
    let (id, case, asked) = (*id, std::thread::current().id(), asks::sender());
    Ok(FakeHandler::from(move |invocation: &Invocation| {
        let invocation = invocation.clone();
        let work = move || {
            let given = invoke(&Callback(id), vec![pending(&invocation)]).map_err(|error| if error.to_string().contains("needs PHP") { error.to_string() } else { format!("needs PHP (Process::fake() with a function that throws: {error})") })?;
            match sequence_of(&given) {
                Some(sequence) => Ok(next(&sequence)),
                None => result_of(&given).map_err(|error| error.to_string()),
            }
        };
        let answer = if std::thread::current().id() == case { work() } else { asks::on_case(&asked, "Process::fake() with a function", work) };
        answer.unwrap_or_else(|why| {
            failed_answer(case, &why);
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
    FAKE.with_borrow(|fake| fake.as_ref().map(|fake| fake.ran().iter().map(pending).collect())).ok_or_else(|| "Process::assert…() without Process::fake()".into())
}

/// Whether a process is the one that an assertion asks for: by its command, as a text or as its words, or by a function.
fn is_asked(asked: &Value, process: &Value) -> Result<bool> {
    let of = |name: &str| plain_object(process).and_then(|(_, properties)| properties.into_iter().find(|(known, _)| known == name)).map_or(Null, |(_, value)| value);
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
        ("fake", [] | [Null]) => change(|fake| fake),
        ("fake", [function @ Callback(_)]) => {
            let handler = handler(function)?;
            change(|fake| fake.with("*", handler));
        }
        ("fake", [Array(handlers)]) => {
            change(|fake| fake);
            for (pattern, given) in handlers {
                let pattern = if let Int(_) = pattern { "*".to_owned() } else { string(pattern)? };
                let handler = handler(given)?;
                change(|fake| fake.with(&pattern, handler));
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
        ("preventStrayProcesses", [] | [Bool(true)]) => change(ProcessFake::prevent_stray_processes),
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
    let mut results = sequence.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match (name, args) {
        ("push", [given]) => results.left.push_back(result_of(given)?),
        ("whenEmpty", [given]) => results.empty = Some(result_of(given)?),
        ("dontFailWhenEmpty", []) => results.empty = Some(process::result()),
        ("isEmpty", []) => return Ok(Some(Bool(results.left.is_empty()))),
        _ => return Err(format!("needs PHP (->{name}() of Process::sequence())").into()),
    }
    Ok(Some(target.clone()))
}
