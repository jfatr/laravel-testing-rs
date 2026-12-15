//! Data-only transport for standalone Rust tests of trusted PHP application services.
#![forbid(unsafe_code)]
#![allow(dead_code)] // A generated suite may use only part of the shared runtime.
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Object(u64),
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(Vec<u8>),
    Array(Vec<(Value, Value)>),
}
use Value::*;

fn text(s: &str) -> Value {
    Text(s.as_bytes().to_vec())
}

impl Value {
    fn map_values(self, mut f: impl FnMut(Value) -> Result<Value>) -> Result<Self> {
        let Array(entries) = self else {
            return Err("array_map needs an array".into());
        };
        let mut output = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            output.push((key, f(value)?));
        }
        Ok(Array(output))
    }

    fn binary(self, op: &str, rhs: Value) -> Result<Value> {
        Ok(match (op, self, rhs) {
            ("concat", Text(mut a), Text(b)) => {
                a.extend(b);
                Text(a)
            }
            ("plus", Int(a), Int(b)) => Int(a.checked_add(b).ok_or("integer overflow")?),
            ("minus", Int(a), Int(b)) => Int(a.checked_sub(b).ok_or("integer overflow")?),
            ("same", a, b) => Bool(a == b),
            ("different", a, b) => Bool(a != b),
            _ => return Err("unsupported binary operands".into()),
        })
    }

    fn get(&self, key: &Value) -> Result<Value> {
        let Array(entries) = self else {
            return Err("expected array".into());
        };
        entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| "missing array key".into())
    }

    fn encode(&self, out: &mut String) {
        use std::fmt::Write;
        match self {
            Object(id) => out.push_str(&format!("o{id} ")),
            Null => out.push_str("n "),
            Bool(b) => out.push_str(if *b { "t " } else { "f " }),
            Int(i) => out.push_str(&format!("i{i} ")),
            Float(v) => out.push_str(&format!("d{:016x} ", v.to_bits())),
            Text(bytes) => {
                out.push('s');
                for byte in bytes {
                    let _ = write!(out, "{byte:02x}");
                }
                out.push(' ');
            }
            Array(entries) => {
                out.push_str(&format!("a{} ", entries.len()));
                for (key, value) in entries {
                    key.encode(out);
                    value.encode(out);
                }
            }
        }
    }

    fn decode(tokens: &mut std::str::SplitAsciiWhitespace<'_>, depth: usize) -> Result<Self> {
        if depth > 64 {
            return Err("nested response".into());
        }
        let word = tokens.next().ok_or("incomplete response")?;
        if !word.is_ascii() {
            return Err("invalid encoding".into());
        }
        let (tag, data) = word.split_at(1);
        Ok(match tag {
            "o" => Object(data.parse()?),
            "n" if data.is_empty() => Null,
            "t" if data.is_empty() => Bool(true),
            "f" if data.is_empty() => Bool(false),
            "i" => Int(data.parse()?),
            "d" => Float(f64::from_bits(u64::from_str_radix(data, 16)?)),
            "s" if data.len() % 2 == 0 => Text(
                (0..data.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&data[i..i + 2], 16))
                    .collect::<std::result::Result<_, _>>()?,
            ),
            "a" => {
                let mut entries = Vec::new();
                for _ in 0..data.parse::<usize>()? {
                    entries.push((
                        Self::decode(tokens, depth + 1)?,
                        Self::decode(tokens, depth + 1)?,
                    ));
                }
                Array(entries)
            }
            _ => return Err("bad response type".into()),
        })
    }

    fn check(&self, method: &str, want: &Value) -> Result<bool> {
        Ok(match (method, self, want) {
            ("subsetEqual", Int(a), Int(b)) => a == b,
            // Numeric strings can compare loosely in PHPUnit. Reject ambiguous mismatches.
            ("subsetEqual", Text(a), Text(b)) if a == b => true,
            ("subsetEqual", Text(a), Text(b))
                if a.iter()
                    .chain(b)
                    .any(|c| c.is_ascii_alphabetic() && !matches!(c, b'e' | b'E')) =>
            {
                false
            }
            ("toBeEmpty", Array(entries), _) => entries.is_empty(),
            ("toBeEmpty", Text(bytes), _) => bytes.is_empty() || bytes == b"0",
            ("toBeEmpty", Float(n), _) => *n == 0.0,
            ("toBeEmpty", _, _) => matches!(self, Null | Int(0) | Bool(false)),
            ("toBe", _, _) => self == want,
            ("toBeTrue", _, _) => self == &Bool(true),
            ("toBeFalse", _, _) => self == &Bool(false),
            ("toBeNull", _, _) => self == &Null,
            ("toBeString", _, _) => matches!(self, Text(_)),
            ("toBeInt", _, _) => matches!(self, Int(_)),
            ("toBeArray", _, _) => matches!(self, Array(_)),
            ("toBeBool", _, _) => matches!(self, Bool(_)),
            ("toHaveCount", Array(a), Int(n)) => usize::try_from(*n) == Ok(a.len()),
            ("toContain", Array(a), _) => a.iter().any(|(_, v)| v == want),
            ("toContain", Text(s), Text(t)) => t.is_empty() || s.windows(t.len()).any(|w| w == t),
            ("toStartWith", Text(s), Text(t)) => s.starts_with(t),
            ("toEndWith", Text(s), Text(t)) => s.ends_with(t),
            ("toHaveKey", Array(a), Int(_)) => a.iter().any(|(k, _)| k == want),
            ("toHaveKey", Array(a), Text(key)) if !key.contains(&b'.') && !key.is_empty() => {
                a.iter().any(|(k, _)| k == want)
            }
            ("toBeGreaterThan", Int(x), Int(y)) => x > y,
            ("toBeLessThan", Int(x), Int(y)) => x < y,
            ("toBeGreaterThanOrEqual", Int(x), Int(y)) => x >= y,
            ("toBeLessThanOrEqual", Int(x), Int(y)) => x <= y,
            _ => return Err(format!("unsupported operands for {method}").into()),
        })
    }
}

#[derive(Debug)]
struct ServiceException {
    classes: Value,
    message: Value,
}

impl std::fmt::Display for ServiceException {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("unexpected exception from PHP service")
    }
}

impl std::error::Error for ServiceException {}

fn check_exception(result: Result<()>, class: Value, message: Option<Value>) -> Result<()> {
    let error = result
        .err()
        .ok_or("service did not throw")?
        .downcast::<ServiceException>()?;
    assert!(
        error.classes.check("toContain", &class)?,
        "wrong exception type"
    );
    if let Some(expected) = message {
        assert!(
            error.message.check("toContain", &expected)?,
            "wrong exception message"
        );
    }
    Ok(())
}

struct Application {
    child: Child,
    reader: BufReader<ChildStdout>,
}

impl Application {
    fn start() -> Result<Self> {
        let mut child = Command::new("php")
            .arg(std::env::current_exe()?.with_file_name("bindings.php"))
            .arg(
                std::env::var_os("UNIT_BOOTSTRAP")
                    .ok_or("set UNIT_BOOTSTRAP to a trusted PHP autoloader")?,
            )
            .env("APP_ENV", "testing")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let reader = BufReader::new(child.stdout.take().ok_or("missing output pipe")?);
        Ok(Self { child, reader })
    }

    fn call(&mut self, id: usize, args: Vec<Value>) -> Result<Value> {
        let mut input = format!("{id} ");
        for v in args {
            v.encode(&mut input);
        }
        writeln!(
            self.child.stdin.as_mut().ok_or("missing input pipe")?,
            "{input}"
        )?;
        let mut line = String::new();
        self.reader.read_line(&mut line)?;
        if let Some(rest) = line.strip_prefix("! ") {
            let mut fields = rest.split_ascii_whitespace();
            let classes = Value::decode(&mut fields, 0)?;
            let message = Value::decode(&mut fields, 0)?;
            if fields.next().is_some() {
                return Err("invalid exception".into());
            }
            return Err(Box::new(ServiceException { classes, message }));
        }
        let mut tokens = line.split_ascii_whitespace();
        let value = Value::decode(&mut tokens, 0)?;
        if tokens.next().is_some() {
            return Err("trailing data".into());
        }
        Ok(value)
    }

    fn finish(mut self) -> Result<()> {
        self.child.stdin.take();
        if !self.child.wait()?.success() {
            return Err("service failed".into());
        }
        Ok(())
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        self.child.stdin.take();
        // EOF lets the adapter run PHP shutdown handlers even on failed assertions.
        let _ = self.child.wait();
    }
}
