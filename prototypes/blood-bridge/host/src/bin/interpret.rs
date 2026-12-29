//! interpret FOLDER [THREADS]: runs tests that are data. Each JSON file is a list of cases, and each case a list of
//! steps. Nothing is compiled when a test changes.
use bridge_host::{Case, Value};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::Mutex;

type Result<T> = std::result::Result<T, String>;

fn at(value: &Value, key: &str) -> Result<Value> {
    let Value::Array(entries) = value else {
        return Err(format!("no key {key}"));
    };
    let name = Value::Text(key.as_bytes().to_vec());
    entries
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.clone())
        .ok_or_else(|| format!("no key {key}"))
}

struct Running<'a> {
    case: &'a Case,
    variables: HashMap<String, Value>,
}

impl Running<'_> {
    /// A text, a number, or `[variable, key...]`.
    fn argument(&self, json: &Json) -> Result<Value> {
        match json {
            Json::String(text) => Ok(Value::Text(text.as_bytes().to_vec())),
            Json::Number(number) => number
                .as_i64()
                .map(Value::Int)
                .ok_or_else(|| "not an integer".into()),
            Json::Array(path) => {
                let mut names = path.iter().map(|name| name.as_str().unwrap_or_default());
                let first = names.next().unwrap_or_default();
                let start = self
                    .variables
                    .get(first)
                    .cloned()
                    .ok_or_else(|| format!("no variable {first}"))?;
                names.try_fold(start, |value, key| at(&value, key))
            }
            other => Err(format!("an argument of an unknown kind: {other}")),
        }
    }

    fn call(&self, name: &str, args: &Json) -> Result<Value> {
        let mut frame = format!("{name} ");
        for arg in args.as_array().into_iter().flatten() {
            self.argument(arg)?.encode(&mut frame);
        }
        let answer = self.case.request(&frame);
        let failed = answer.strip_prefix("! ");
        let mut words = failed.unwrap_or(&answer).trim_end().split(' ');
        let value = Value::decode(&mut words, 0).map_err(|error| error.to_string())?;
        if failed.is_none() {
            return Ok(value);
        }
        match Value::decode(&mut words, 0) {
            Ok(Value::Text(message)) => {
                Err(format!("{name}: {}", String::from_utf8_lossy(&message)))
            }
            _ => Err(format!("{name} failed")),
        }
    }

    fn step(&mut self, step: &Json) -> Result<()> {
        if step[0] == "==" {
            let name = step[1][0].as_str().unwrap_or_default();
            let actual = if self.variables.contains_key(name) {
                let path: Vec<Json> = std::iter::once(step[1][0].clone())
                    .chain(step[1][1].as_array().into_iter().flatten().cloned())
                    .collect();
                self.argument(&Json::Array(path))?
            } else {
                self.call(name, &step[1][1])?
            };
            let expected = self.argument(&step[2])?;
            return if actual == expected {
                Ok(())
            } else {
                Err(format!("expected {expected:?}, got {actual:?}"))
            };
        }
        let value = self.call(step[1].as_str().unwrap_or_default(), &step[2])?;
        if let Some(name) = step[0].as_str() {
            self.variables.insert(name.to_owned(), value);
        }
        Ok(())
    }
}

fn main() {
    let folder = std::env::args().nth(1).expect("a folder with JSON files");
    let threads = std::env::args()
        .nth(2)
        .map_or(4, |n| n.parse().expect("a number"));
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    files.retain(|path| path.extension().is_some_and(|name| name == "json"));
    files.sort();
    let mut cases = Vec::new();
    for path in &files {
        let all: Vec<Json> =
            serde_json::from_slice(&std::fs::read(path).expect("a file")).expect("JSON");
        cases.extend(all.into_iter().map(|case| {
            (
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                case,
            )
        }));
    }
    let total = cases.len();
    let (queue, failed) = (Mutex::new(cases.into_iter()), Mutex::new(0));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some((file, test)) = queue.lock().expect("the queue").next() else {
                        break;
                    };
                    let case = Case::start();
                    let mut running = Running {
                        case: &case,
                        variables: HashMap::new(),
                    };
                    let steps = test["steps"].as_array().cloned().unwrap_or_default();
                    let outcome = steps.iter().enumerate().try_for_each(|(n, step)| {
                        running
                            .step(step)
                            .map_err(|error| format!("step {}: {error}", n + 1))
                    });
                    case.finish();
                    if let Err(error) = outcome {
                        *failed.lock().expect("the count") += 1;
                        println!(
                            "FAILED {file}: {}: {error}",
                            test["name"].as_str().unwrap_or_default()
                        );
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().expect("the count");
    println!("{} passed, {failed} failed", total - failed);
    std::process::exit(i32::from(failed > 0));
}
