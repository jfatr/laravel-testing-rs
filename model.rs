include!("support/application.rs");
#[laravel_test(only = "php")]
async fn pest_1_frontend_model(app: TestApp) {
    pest_cases_9301d20f4c49::pest_1_frontend_model(app).await.expect("Pest case");
}
mod pest_cases_9301d20f4c49 {
#![forbid(unsafe_code)]
#![allow(dead_code)]

// Data-only transport for standalone Rust tests of trusted PHP application services.
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Callback(usize),
    Object(u64),
    Stream(u64),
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

// Large fixtures often consist of repeated HTML or a short binary header
// followed by padding. A candidate is only valid if every byte matches.
fn periodic(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    if !(65_536..=33_554_432).contains(&bytes.len()) {
        return None;
    }
    for start in [0, 512] {
        let body = &bytes[start..];
        if let Some(i) = body[1..1040].windows(16).position(|w| w == &body[..16]) {
            let period = i + 1;
            if body[period..] == body[..body.len() - period] {
                return Some((&bytes[..start], &body[..period]));
            }
        }
    }
    None
}

fn write_hex(bytes: &[u8], out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.reserve(bytes.len() * 2 + 1);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
}

fn read_hex(data: &str) -> Result<Vec<u8>> {
    if data.len() % 2 != 0 {
        return Err("invalid hex length".into());
    }
    const NIBBLES: [u8; 256] = {
        let mut table = [255; 256];
        let mut i = 0;
        while i < 16 {
            table[b"0123456789abcdef"[i] as usize] = i as u8;
            table[b"0123456789ABCDEF"[i] as usize] = i as u8;
            i += 1;
        }
        table
    };
    let mut bytes = Vec::with_capacity(data.len() / 2);
    for &[a, b] in data.as_bytes().as_chunks::<2>().0 {
        let hi = NIBBLES[a as usize];
        let lo = NIBBLES[b as usize];
        if hi | lo == 255 {
            return Err("invalid hex".into());
        }
        bytes.push((hi << 4) | lo);
    }
    Ok(bytes)
}

fn expand_periodic(data: &str) -> Result<Value> {
    let (size, rest) = data.split_once(':').ok_or("missing size")?;
    let (head, period) = rest.split_once(':').ok_or("missing period")?;
    let len = size.parse::<usize>()?;
    if !(65_536..=33_554_432).contains(&len)
        || size.len() > 8
        || !size.bytes().all(|b| b.is_ascii_digit())
        || head.len() > 1024
        || !(2..=2048).contains(&period.len())
    {
        return Err("invalid periodic string".into());
    }
    let mut bytes = read_hex(head)?;
    let start = bytes.len();
    let pattern = read_hex(period)?;
    bytes.reserve_exact(len - start);
    bytes.extend(pattern);
    while bytes.len() < len {
        let n = (bytes.len() - start).min(len - bytes.len());
        bytes.extend_from_within(start..start + n);
    }
    Ok(Text(bytes))
}

impl Value {
    fn numeric(&self) -> bool {
        match self {
            Int(_) | Float(_) => true,
            Text(bytes) => {
                // PHP accepts decimal exponents and ASCII whitespace, but not
                // the infinities or NaN spellings accepted by Rust's parser.
                let Ok(raw) = std::str::from_utf8(bytes) else {
                    return false;
                };
                let s = raw.trim_matches(|c| matches!(c, ' ' | '\t'..='\r'));
                s.bytes()
                    .all(|c| matches!(c, b'0'..=b'9' | b'.' | b'+' | b'-' | b'e' | b'E'))
                    && s.parse::<f64>().is_ok()
            }
            _ => false,
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Null | Bool(false) | Int(0) => false,
            Float(f) => *f != 0.0,
            Text(t) => !t.is_empty() && t != b"0",
            Array(a) => !a.is_empty(),
            _ => true,
        }
    }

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

    fn concat_bytes(self) -> Result<Vec<u8>> {
        match self {
            Text(bytes) => Ok(bytes),
            Int(n) => Ok(n.to_string().into_bytes()),
            Bool(true) => Ok(vec![b'1']),
            Bool(false) | Null => Ok(Vec::new()),
            _ => Err("unsupported concatenation operand".into()),
        }
    }

    fn binary(self, op: &str, rhs: Value) -> Result<Value> {
        Ok(match (op, self, rhs) {
            ("concat", left, right) => {
                let mut a = left.concat_bytes()?;
                a.extend(right.concat_bytes()?);
                Text(a)
            }
            ("plus", Int(a), Int(b)) => Int(a.checked_add(b).ok_or("integer overflow")?),
            ("minus", Int(a), Int(b)) => Int(a.checked_sub(b).ok_or("integer overflow")?),
            ("plus", a, b) => Float(a.number()? + b.number()?),
            ("minus", a, b) => Float(a.number()? - b.number()?),
            ("same", a, b) => Bool(a == b),
            ("different", a, b) => Bool(a != b),
            _ => return Err("unsupported binary operands".into()),
        })
    }

    // Numeric strings, objects and other coercible offsets need PHP semantics.
    fn plain_offset(&self) -> bool {
        matches!(self, Text(bytes) if bytes.strip_prefix(b"-").unwrap_or(bytes)
            .iter().any(|byte| !byte.is_ascii_digit()))
    }

    fn plain_entry(&self, key: &Value) -> Option<&Value> {
        if let Array(items) = self {
            return items.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v);
        }
        None
    }

    fn nested_isset(&self, outer: &Value, inner: &Value) -> Option<bool> {
        if !matches!(self, Array(_)) || !inner.plain_offset() || !outer.plain_offset() {
            return None;
        }
        match self.plain_entry(outer) {
            None | Some(Null) => Some(false),
            Some(row @ Array(_)) => Some(!matches!(row.plain_entry(inner), None | Some(Null))),
            _ => None,
        }
    }

    // Only descend into native arrays. Any unsupported intermediate value
    // falls back to the original binding without changing the arguments.
    fn set_path(&mut self, keys: &[Value], value: &Value, coalesce: bool) -> bool {
        let Array(items) = self else { return false };
        let Some((key, path)) = keys.split_first() else {
            return false;
        };
        let index = match items.iter().rposition(|(k, _)| k == key) {
            Some(i) => i,
            None => {
                items.push((key.clone(), Null));
                items.len() - 1
            }
        };
        let slot = &mut items[index].1;
        if path.is_empty() {
            if !coalesce || *slot == Null {
                *slot = value.clone();
            }
            return true;
        }
        if *slot == Null {
            *slot = Array(Vec::new());
        }
        slot.set_path(path, value, coalesce)
    }

    fn is_list(&self) -> bool {
        matches!(self, Array(items) if items.iter().enumerate().all(|(i, (k, _))| *k == Int(i as i64)))
    }

    fn push_item(&mut self, item: Value) -> Result<()> {
        let Array(items) = self else {
            return Err("expected list for append".into());
        };
        items.push((Int(items.len() as i64), item));
        Ok(())
    }

    fn put(&mut self, key: Value, value: Value) -> Result<()> {
        let Array(items) = self else {
            return Err("expected array for keyed write".into());
        };
        if let Some((_, current)) = items.iter_mut().find(|(k, _)| k == &key) {
            *current = value;
        } else {
            items.push((key, value));
        }
        Ok(())
    }
    #[track_caller]
    fn get(&self, key: &Value) -> Result<Value> {
        let line = std::panic::Location::caller().line();
        // PHP indexes strings by byte, including negative offsets from the end.
        if let (Text(bytes), Int(offset)) = (self, key) {
            let index = if *offset < 0 {
                bytes.len().checked_sub(offset.unsigned_abs() as usize)
            } else {
                Some(*offset as usize)
            };
            return index
                .and_then(|i| bytes.get(i))
                .map(|&byte| Text(vec![byte]))
                .ok_or_else(|| "string offset out of bounds".into());
        }
        let Array(entries) = self else {
            return Err(format!("expected array at generated line {line}").into());
        };
        // Packed lists have their integer key at the corresponding position.
        // Sparse and reordered PHP arrays still need a key lookup.
        let packed = match key {
            Int(index) => entries.get(*index as usize),
            _ => None,
        };
        if let Some((_, value)) = packed.filter(|(stored, _)| stored == key) {
            return Ok(value.clone());
        }
        entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| format!("missing array key at generated line {line}").into())
    }

    fn encode(&self, out: &mut String) {
        match self {
            Callback(id) => out.push_str(&format!("c{id} ")),
            Stream(id) => out.push_str(&format!("r{id} ")),
            Object(id) => out.push_str(&format!("o{id} ")),
            Null => out.push_str("n "),
            Bool(b) => out.push_str(if *b { "t " } else { "f " }),
            Int(i) => out.push_str(&format!("i{i} ")),
            Float(v) => out.push_str(&format!("d{:016x} ", v.to_bits())),
            Text(bytes) => {
                // Small printable tokens cannot contain protocol delimiters.
                if (1..=512).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_graphic) {
                    if let Ok(raw) = std::str::from_utf8(bytes) {
                        out.push('u');
                        out.push_str(raw);
                        out.push(' ');
                        return;
                    }
                }
                // Stream fixtures often consist of repeated chunks. Check every
                // byte before using the bounded run token, including binary NULs.
                if (1024..=16_777_216).contains(&bytes.len()) {
                    let block = [bytes[0]; 1024];
                    if bytes.chunks(1024).all(|part| part == &block[..part.len()]) {
                        out.push_str(&format!("b{:02x}{} ", bytes[0], bytes.len()));
                        return;
                    }
                }
                if let Some((head, block)) = periodic(bytes) {
                    out.push_str(&format!("p{}:", bytes.len()));
                    write_hex(head, out);
                    out.push(':');
                    write_hex(block, out);
                } else {
                    out.push('s');
                    write_hex(bytes, out);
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

    fn decode<'a>(tokens: &mut impl Iterator<Item = &'a str>, depth: usize) -> Result<Self> {
        if depth > 64 {
            return Err("nested response".into());
        }
        let word = tokens.next().ok_or("incomplete response")?;
        if word.is_empty() || !word.is_ascii() {
            return Err("invalid encoding".into());
        }
        let (tag, data) = word.split_at(1);
        Ok(match tag {
            "r" => Stream(data.parse()?),
            "o" => Object(data.parse()?),
            "n" if data.is_empty() => Null,
            "t" if data.is_empty() => Bool(true),
            "f" if data.is_empty() => Bool(false),
            "i" => Int(data.parse()?),
            "d" => Float(f64::from_bits(u64::from_str_radix(data, 16)?)),
            "b" if data.len() >= 3 => {
                let (hex, size) = data.split_at(2);
                let len = size.parse::<usize>()?;
                if !(1024..=16_777_216).contains(&len) {
                    return Err("invalid byte run".into());
                }
                Text(vec![u8::from_str_radix(hex, 16)?; len])
            }
            "u" if (1..=512).contains(&data.len())
                && data.as_bytes().iter().all(u8::is_ascii_graphic) =>
            {
                Text(data.as_bytes().to_vec())
            }
            "s" => Text(read_hex(data)?),
            "p" => expand_periodic(data)?,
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

    fn has_key(&self, key: &[u8]) -> bool {
        fn lookup<'a>(value: &'a Value, segment: &[u8]) -> Option<&'a Value> {
            let Array(entries) = value else { return None };
            entries.iter().find_map(|(key, item)| match key {
                Text(name) if name == segment => Some(item),
                Int(index) if index.to_string().as_bytes() == segment => Some(item),
                _ => None,
            })
        }
        // Literal keys win over nested paths, including validation errors.
        lookup(self, key).is_some()
            || key
                .split(|byte| *byte == b'.')
                .try_fold(self, lookup)
                .is_some()
    }

    fn number(&self) -> Result<f64> {
        match self {
            Float(n) => Ok(*n),
            Int(n) if n.unsigned_abs() <= (1 << 53) => Ok(*n as f64),
            _ => Err("expected a number exactly representable as f64".into()),
        }
    }

    fn check(&self, method: &str, want: &Value) -> Result<bool> {
        Ok(match (method, self, want) {
            ("subsetEqual", Int(a), Int(b)) => a == b,
            ("subsetEqual", Float(a), Int(b)) if b.unsigned_abs() <= (1 << 53) => *a == *b as f64,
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
            ("toBeNumeric", _, _) => self.numeric(),
            ("toBeFloat", _, _) => matches!(self, Float(_)),
            ("toBeScalar", _, _) => matches!(self, Bool(_) | Int(_) | Float(_) | Text(_)),
            ("toBeObject", _, _) => matches!(self, Object(_) | Callback(_)),
            ("toBeIterable", _, _) => matches!(self, Array(_)),
            ("toBeTruthy", _, _) => self.truthy(),
            ("toBeFalsy", _, _) => !self.truthy(),
            ("toBeInt", _, _) => matches!(self, Int(_)),
            ("toBeArray", _, _) => matches!(self, Array(_)),
            ("toBeBool", _, _) => matches!(self, Bool(_)),
            ("toHaveCount", Array(a), Int(n)) => usize::try_from(*n) == Ok(a.len()),
            ("toContain", Array(a), _) => a.iter().any(|(_, v)| v == want),
            ("toContain", Text(s), Text(t)) => t.is_empty() || s.windows(t.len()).any(|w| w == t),
            ("toStartWith", Text(s), Text(t)) => s.starts_with(t),
            ("toEndWith", Text(s), Text(t)) => s.ends_with(t),
            ("toHaveKey", Array(a), Int(_)) => a.iter().any(|(k, _)| k == want),
            ("toHaveKey", Array(_), Text(key)) => self.has_key(key),
            ("toBeGreaterThan", Int(x), Int(y)) => x > y,
            ("toBeLessThan", Int(x), Int(y)) => x < y,
            ("toBeGreaterThanOrEqual", Int(x), Int(y)) => x >= y,
            ("toBeLessThanOrEqual", Int(x), Int(y)) => x <= y,
            ("toBeGreaterThan", x, y) => x.number()? > y.number()?,
            ("toBeLessThan", x, y) => x.number()? < y.number()?,
            ("toBeGreaterThanOrEqual", x, y) => x.number()? >= y.number()?,
            ("toBeLessThanOrEqual", x, y) => x.number()? <= y.number()?,
            _ => return Err(format!("unsupported operands for {method}").into()),
        })
    }
}

struct ServiceException {
    binding: usize,
    classes: Value,
    message: Value,
    exception: Value,
}

// Keep the full PHP values for exception matching and callbacks, but never
// dump the exception message or object into libtest and batch diagnostics.
impl std::fmt::Debug for ServiceException {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, out)
    }
}

impl std::fmt::Display for ServiceException {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "ServiceException at PHP binding {}", self.binding)?;
        let Array(classes) = &self.classes else {
            return Ok(());
        };
        let Some((Int(0), Text(bytes))) = classes.first() else {
            return Ok(());
        };
        if bytes.len() <= 160
            && !bytes.is_empty()
            && bytes
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'\\'))
        {
            write!(out, " ({})", String::from_utf8_lossy(bytes))?;
        }
        Ok(())
    }
}

impl std::error::Error for ServiceException {}

#[derive(Debug)]
struct Skipped(String);

impl std::fmt::Display for Skipped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "skipped: {}", self.0)
    }
}

impl std::error::Error for Skipped {}

fn skip_case(reason: Value) -> Result<()> {
    let Text(bytes) = reason else {
        return Err("skip reason must be text".into());
    };
    Err(Box::new(Skipped(String::from_utf8(bytes)?)))
}

fn check_no_exception(result: Result<()>, class: Value, message: Option<Value>) -> Result<()> {
    if let Err(error) = result {
        // Transport errors must never satisfy a negated expectation.
        let error = error.downcast::<ServiceException>()?;
        let matches_message = match message {
            None => true,
            Some(expected) => error.message.check("toContain", &expected)?,
        };
        assert!(
            !matches_message || !error.classes.check("toContain", &class)?,
            "unexpected exception type or message"
        );
    }
    Ok(())
}

fn check_exception(result: Result<()>, class: Value, message: Option<Value>) -> Result<()> {
    checked_exception(result, class, message).map(|_| ())
}

fn checked_exception(result: Result<()>, class: Value, message: Option<Value>) -> Result<Value> {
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
    Ok(error.exception)
}

type CallbackFn = std::rc::Rc<dyn Fn(&mut Application, Vec<Value>) -> Result<Value>>;

// Closing a duplicate descriptor alone leaves the read half holding a writer.
// PHP must observe EOF even when Rust is still draining a failed case.
#[cfg(unix)]
struct SocketWriter(std::os::unix::net::UnixStream);

#[cfg(unix)]
impl Write for SocketWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.write(data)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[cfg(unix)]
impl Drop for SocketWriter {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Write);
    }
}

// Only completed, acknowledged sessions may return their transport to the pool.
// Each libtest process serves one suite. Never cache callbacks or object handles.
struct IdleChannel {
    input: Box<dyn Write + Send>,
    reader: BufReader<Box<dyn std::io::Read + Send>>,
    lease: std::fs::File,
}
// Storage::fake clears a disk shared by all PHP workers of this test binary.
static FAKE_DISK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static IDLE: std::sync::Mutex<Vec<IdleChannel>> = std::sync::Mutex::new(Vec::new());

// Application-created exports use PHP's own sys_get_temp_dir(). Only a
// fresh CLI process can give it a case-local root before PHP starts.
struct CaseDirectory(std::path::PathBuf);

impl CaseDirectory {
    fn create() -> Result<Self> {
        let root = std::env::temp_dir().canonicalize()?;
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = root.join(format!("unit-{}-{id}", std::process::id()));
        builder.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for CaseDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct Application {
    tokens: std::collections::HashMap<usize, Value>,
    _directory: Option<CaseDirectory>,
    helper_locals: std::collections::HashMap<&'static str, std::rc::Rc<std::cell::RefCell<Value>>>,
    callbacks: Vec<CallbackFn>,
    depth: usize,
    child: Option<Child>,
    persistent: bool,
    input: Option<Box<dyn Write + Send>>,
    reader: BufReader<Box<dyn std::io::Read + Send>>,
    // Drop the lease after closing both ends of the case's transport.
    lease: Option<std::fs::File>,
}

impl Application {
    #[allow(dead_code)]
    fn helper_context(&mut self) -> &mut Self {
        self
    }

    fn isolated() -> Result<Self> {
        if std::env::var_os("UNIT_OCTANE_DIR").is_some() {
            // The benchmark supervisor rotates sys_temp_dir in a fresh child.
            // Never opt into this on a persistent channel or a shared slot.
            if std::env::var("UNIT_FORK_TEMP").as_deref() == Ok("1")
                && std::env::var_os("UNIT_OCTANE_CHANNELS").is_none()
                && std::env::var("UNIT_OCTANE_WORKERS").as_deref() == Ok("1")
            {
                return Self::open(None, "");
            }
            return Err("application temporary files require a fresh PHP CLI process".into());
        }
        Self::cli(Some(CaseDirectory::create()?), None)
    }

    fn start() -> Result<Self> {
        Self::start_with(None)
    }

    pub(crate) fn start_with(bindings: Option<&std::path::Path>) -> Result<Self> {
        Self::open(bindings, "")
    }

    fn start_case(name: &'static str) -> Result<Self> {
        Self::open(None, name)
    }

    fn open(bindings: Option<&std::path::Path>, name: &str) -> Result<Self> {
        #[cfg(unix)]
        if let Some(dir) = std::env::var_os("UNIT_OCTANE_DIR") {
            use std::fs::File;
            let dir = std::path::PathBuf::from(dir);
            let suite: usize = std::env::var("UNIT_OCTANE_SUITE")?.parse()?;
            let workers: usize = std::env::var("UNIT_OCTANE_WORKERS")?.parse()?;
            let reuse = std::env::var_os("UNIT_OCTANE_CHANNELS").is_some();
            let suffix = if !name.is_empty() && std::env::var_os("UNIT_OCTANE_NAMED").is_some() {
                format!(" {name}")
            } else {
                String::new()
            };
            let mut idle = IDLE.lock().map_err(|_| "worker selection failed")?;
            let available = if reuse { idle.pop() } else { None };
            if let Some(mut channel) = available {
                drop(idle);
                writeln!(channel.input, "keep {suite}{suffix}")?;
                return Ok(Self {
                    _directory: None,
                    child: None,
                    persistent: true,
                    input: Some(channel.input),
                    reader: channel.reader,
                    lease: Some(channel.lease),
                    tokens: Default::default(),
                    helper_locals: Default::default(),
                    callbacks: Vec::new(),
                    depth: 0,
                });
            }
            for i in 0..workers {
                let lease = File::open(dir.join(format!("{i}.lock")))?;
                match lease.try_lock() {
                    Ok(()) => (),
                    Err(std::fs::TryLockError::WouldBlock) => continue,
                    Err(std::fs::TryLockError::Error(err)) => return Err(err.into()),
                }
                drop(idle);
                let command = if reuse { "keep" } else { "case" };
                let (input, output): (Box<dyn Write + Send>, Box<dyn std::io::Read + Send>) =
                    if std::env::var_os("UNIT_OCTANE_SOCKETS").is_some() {
                        let mut socket =
                            std::os::unix::net::UnixStream::connect(dir.join(format!("{i}.sock")))?;
                        writeln!(socket, "{command} {suite}{suffix}")?;
                        (
                            Box::new(SocketWriter(socket.try_clone()?)),
                            Box::new(socket),
                        )
                    } else {
                        let mut writer = File::options()
                            .write(true)
                            .open(dir.join(format!("{i}.in")))?;
                        writeln!(writer, "{command} {suite}{suffix}")?;
                        (
                            Box::new(writer),
                            Box::new(File::open(dir.join(format!("{i}.out")))?),
                        )
                    };
                let mut reader = BufReader::new(output);
                // A failed reusable child may have reverted to per-case forks.
                let persistent = if reuse {
                    let mut mode = String::new();
                    reader.read_line(&mut mode)?;
                    match mode.as_str() {
                        "reuse\n" => true,
                        "isolated\n" => false,
                        _ => return Err("missing worker mode".into()),
                    }
                } else {
                    false
                };
                return Ok(Self {
                    _directory: None,
                    child: None,
                    persistent,
                    input: Some(input),
                    reader,
                    lease: Some(lease),
                    tokens: Default::default(),
                    helper_locals: Default::default(),
                    callbacks: Vec::new(),
                    depth: 0,
                });
            }
            return Err("No free Octane slot".into());
        }
        Self::cli(None, bindings)
    }

    fn cli(directory: Option<CaseDirectory>, bindings: Option<&std::path::Path>) -> Result<Self> {
        let bindings = match bindings {
            Some(path) => path.to_owned(),
            None => std::env::current_exe()?.with_file_name("bindings.php"),
        };
        Self::spawn(directory, bindings, Command::new("php"))
    }

    fn spawn(
        directory: Option<CaseDirectory>,
        bindings: std::path::PathBuf,
        mut command: Command,
    ) -> Result<Self> {
        command.env_remove("UNIT_CASE_TEMP");
        if let Some(dir) = &directory {
            command
                .arg("-d")
                .arg(format!("sys_temp_dir={}", dir.0.display()))
                .env("UNIT_CASE_TEMP", &dir.0);
        }
        let mut child = command
            .args(["-d", "display_errors=stderr"])
            .arg(bindings)
            .arg(
                std::env::var_os("UNIT_BOOTSTRAP")
                    .ok_or("set UNIT_BOOTSTRAP to a trusted PHP autoloader")?,
            )
            .env("APP_ENV", "testing")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let reader = BufReader::new(Box::new(child.stdout.take().ok_or("missing output pipe")?)
            as Box<dyn std::io::Read + Send>);
        Ok(Self {
            input: Some(Box::new(child.stdin.take().ok_or("missing input pipe")?)),
            _directory: directory,
            child: Some(child),
            persistent: false,
            lease: None,
            reader,
            tokens: Default::default(),
            helper_locals: Default::default(),
            callbacks: Vec::new(),
            depth: 0,
        })
    }

    fn register(
        &mut self,
        callback: impl Fn(&mut Self, Vec<Value>) -> Result<Value> + 'static,
    ) -> Value {
        let id = self.callbacks.len();
        self.callbacks.push(std::rc::Rc::new(callback));
        Callback(id)
    }

    fn dispatch(&mut self, request: &str) -> Result<Value> {
        if self.depth >= 32 {
            return Err("callback recursion limit".into());
        }
        let mut words = request.trim_end().split(' ');
        let id: usize = words.next().ok_or("missing callback id")?.parse()?;
        let handler = self.callbacks.get(id).ok_or("unknown callback")?.clone();
        let mut args = Vec::new();
        while words.clone().next().is_some() {
            args.push(Value::decode(&mut words, 0)?);
        }
        self.depth += 1;
        let result = handler(self, args);
        self.depth -= 1;
        result
    }

    // Keep common token-loop operations local. PHP handles coercions and overflow.
    fn scalar(&mut self, op: &str, id: usize, args: Vec<Value>) -> Result<Value> {
        // Exact parameter types need no PHP coercion, even in strict mode.
        if matches!(
            (op, args.as_slice()),
            ("string", [Text(_)]) | ("int", [Int(_)]) | ("typed_array", [Array(_)])
        ) {
            return args
                .into_iter()
                .next()
                .ok_or_else(|| "missing scalar argument".into());
        }
        if matches!(op, "put_nested" | "ensure_array") {
            let mut args = args;
            if let Some((root @ Array(_), rest)) = args.split_first_mut() {
                let (keys, value) = if op == "ensure_array" {
                    (&rest[..], &Array(Vec::new()))
                } else {
                    let (value, keys) = rest.split_last().ok_or("missing array value")?;
                    (keys, value)
                };
                if keys.iter().all(Value::plain_offset)
                    && root.set_path(keys, value, op == "ensure_array")
                {
                    return Ok(args.swap_remove(0));
                }
            }
            return self.call(id, args);
        }
        let local = match (op, args.as_slice()) {
            ("lookup", [root, keys @ ..]) if keys.iter().all(Value::plain_offset) => {
                let mut value = root;
                for key in keys {
                    match value {
                        Null => return Ok(Null),
                        Array(_) => {
                            let Some(entry) = value.plain_entry(key) else {
                                return Ok(Null);
                            };
                            value = entry;
                        }
                        _ => return self.call(id, args),
                    }
                }
                Some(value.clone())
            }
            ("isset_nested", [root, inner, outer]) => root.nested_isset(outer, inner).map(Bool),
            ("token", []) => {
                if let Some(value) = self.tokens.get(&id) {
                    return Ok(value.clone());
                }
                let value = self.call(id, args)?;
                self.tokens.insert(id, value.clone());
                return Ok(value);
            }
            ("array", [v]) => Some(Bool(matches!(v, Array(_)))),
            ("contains", [v @ (Int(_) | Text(_)), Array(items), Bool(true)]) => {
                Some(Bool(items.iter().any(|(_, item)| item == v)))
            }
            ("concat", [Text(_) | Int(_), Text(_) | Int(_)]) => {
                let mut operands = args.into_iter();
                let left = operands.next().ok_or("missing left operand")?;
                let right = operands.next().ok_or("missing right operand")?;
                return left.binary("concat", right);
            }
            ("key", [Int(i)]) => Some(Int(*i)),
            ("inc", [Int(i)]) => i.checked_add(1).map(Int),
            ("dec", [Int(i)]) => i.checked_sub(1).map(Int),
            ("add", [Int(a), Int(b)]) => a.checked_add(*b).map(Int),
            ("sub", [Int(a), Int(b)]) => a.checked_sub(*b).map(Int),
            ("bit_and", [Int(a), Int(b)]) => Some(Int(a & b)),
            ("gt", [Int(a), Int(b)]) => Some(Bool(a > b)),
            ("le", [Int(a), Int(b)]) => Some(Bool(a <= b)),
            ("strlen", [Text(value)]) => Some(Int(value.len() as i64)),
            ("starts", [Text(value), Text(prefix)]) => Some(Bool(value.starts_with(prefix))),
            ("ends", [Text(value), Text(suffix)]) => Some(Bool(value.ends_with(suffix))),
            ("is_string", [v]) => Some(Bool(matches!(v, Text(_)))),
            ("strpos", [Text(value), Text(needle)]) if !needle.is_empty() && needle.len() <= 32 => {
                let found = value.windows(needle.len()).position(|part| part == needle);
                Some(found.map_or(Bool(false), |index| Int(index as i64)))
            }
            ("substr", [Text(value), Int(offset)]) if *offset >= 0 => usize::try_from(*offset)
                .ok()
                .map(|start| Text(value.get(start..).unwrap_or_default().to_vec())),
            ("key", [key @ Text(_)]) if key.plain_offset() => Some(key.clone()),
            ("explode", [Text(separator), Text(value)]) if separator.len() == 1 => Some(Array(
                value
                    .split(|byte| *byte == separator[0])
                    .enumerate()
                    .map(|(i, part)| (Int(i as i64), Text(part.to_vec())))
                    .collect(),
            )),
            ("count" | "values", [Array(items)]) => {
                // Duplicate/coercible keys need PHP array normalization.
                let mut last = -1;
                if !items.iter().all(|(key, _)| match key {
                    Int(index) if *index > last => {
                        last = *index;
                        true
                    }
                    _ => false,
                }) {
                    None
                } else if op == "count" {
                    Some(Int(items.len() as i64))
                } else {
                    let mut args = args;
                    if let Array(entries) = &mut args[0] {
                        for (i, (key, _)) in entries.iter_mut().enumerate() {
                            *key = Int(i as i64);
                        }
                    }
                    return Ok(args.swap_remove(0));
                }
            }
            ("lt", [Int(a), Int(b)]) => Some(Bool(a < b)),
            ("ge", [Int(a), Int(b)]) => Some(Bool(a >= b)),
            _ => None,
        };
        if let Some(value) = local {
            return Ok(value);
        }
        self.call(id, args)
    }

    pub(crate) fn call(&mut self, id: usize, args: Vec<Value>) -> Result<Value> {
        let mut input = format!("{id} ");
        for v in args {
            v.encode(&mut input);
        }
        input.push('\n');
        self.input
            .as_mut()
            .ok_or("missing input pipe")?
            .write_all(input.as_bytes())?;
        let mut line = String::new();
        loop {
            line.clear();
            self.reader.read_line(&mut line)?;
            let Some(request) = line.strip_prefix("? ") else {
                break;
            };
            let mut answer = String::from("= ");
            match self.dispatch(request) {
                Ok(value) => value.encode(&mut answer),
                Err(error) => {
                    // PHP callers must be able to catch a nested service exception.
                    // Only transport genuine PHP exceptions, never assertion failures.
                    if let Some(service) = error.downcast_ref::<ServiceException>() {
                        answer = String::from("! ");
                        service.exception.encode(&mut answer);
                    } else {
                        self.input.take();
                        return Err(error);
                    }
                }
            }
            answer.push('\n');
            self.input
                .as_mut()
                .ok_or("missing callback pipe")?
                .write_all(answer.as_bytes())?;
        }
        if let Some(rest) = line.strip_prefix("! ") {
            let mut fields = rest.trim_end().split(' ');
            let classes = Value::decode(&mut fields, 0)?;
            let message = Value::decode(&mut fields, 0)?;
            let exception = Value::decode(&mut fields, 0)?;
            if fields.next().is_some() {
                return Err("invalid exception".into());
            }
            return Err(Box::new(ServiceException {
                binding: id,
                classes,
                message,
                exception,
            }));
        }
        let mut tokens = line.trim_end().split(' ');
        let value = Value::decode(&mut tokens, 0)?;
        if tokens.next().is_some() {
            return Err("trailing data".into());
        }
        Ok(value)
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        if let Some(mut child) = self.child.take() {
            self.input.take();
            if !child.wait()?.success() {
                return Err("service failed".into());
            }
        } else {
            writeln!(
                self.input.as_mut().ok_or("missing worker stream")?,
                "finish"
            )?;
            // Close before the isolated supervisor opens its next FIFO.
            if !self.persistent {
                self.input.take();
            }
            let mut line = String::new();
            self.reader.read_line(&mut line)?;
            if line != "done\n" {
                return Err("Octane task did not finish".into());
            }
            line.clear();
            self.reader.read_line(&mut line)?;
            if self.persistent && line == "ready\n" {
                let channel = IdleChannel {
                    input: self.input.take().ok_or("missing worker stream")?,
                    reader: std::mem::replace(
                        &mut self.reader,
                        BufReader::with_capacity(0, Box::new(std::io::empty())),
                    ),
                    lease: self.lease.take().ok_or("missing worker lease")?,
                };
                IDLE.lock()
                    .map_err(|_| "worker selection failed")?
                    .push(channel);
            } else if line != "ok\n" {
                return Err("Octane task shutdown failed".into());
            } else {
                // ok is the supervisor's last frame after waitpid. Close our reader
                // while holding the lease instead of waiting for a second FIFO EOF.
                self.reader = BufReader::with_capacity(0, Box::new(std::io::empty()));
            }
        }
        Ok(())
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        self.input.take();
        if let Some(child) = self.child.as_mut() {
            let _ = child.wait();
        } else if self.lease.is_some() {
            // Even on a Rust panic, wait for the child's EOF before reusing
            // this pair of FIFOs. Otherwise a late response can cross cases.
            let _ = std::io::copy(&mut self.reader, &mut std::io::sink());
        }
    }
}

fn check_architecture(rows: &Value, rule: &str, target: &str, negative: bool) -> Result<()> {
    let Array(rows) = rows else {
        return Err("invalid architecture facts".into());
    };
    if rows.is_empty() {
        return Err("empty architecture selection".into());
    }
    for (_, row) in rows {
        let name = row.get(&Int(0))?;
        let Text(bytes) = &name else {
            return Err("missing architecture name".into());
        };
        let class = std::str::from_utf8(bytes)?;
        let matches = match rule {
            "toBeClasses" => row.get(&Int(1))? == Bool(true),
            "toBeEnums" => row.get(&Int(2))? == Bool(true),
            "toHaveSuffix" => class.ends_with(target),
            "toExtend" => row.get(&Int(7))?.check("toContain", &text(target))?,
            "toUseTrait" => row.get(&Int(6))?.check("toContain", &text(target))?,
            "toImplement" => row.get(&Int(3))?.check("toContain", &text(target))?,
            "toHaveMethod" => row
                .get(&Int(4))?
                .check("toContain", &text(target.to_ascii_lowercase().as_str()))?,
            "toUse" => {
                let Array(uses) = row.get(&Int(5))? else {
                    return Err("missing dependencies".into());
                };
                let namespace = format!("{target}\\");
                uses.iter().any(|(_,v)| matches!(v, Text(dep) if dep==target.as_bytes() || dep.starts_with(namespace.as_bytes())))
            }
            _ => return Err("unsupported architecture predicate".into()),
        };
        assert_ne!(
            matches, negative,
            "{class}: {rule} {target} (negated={negative})"
        );
    }
    Ok(())
}

fn check_preset(groups: &Value) -> Result<()> {
    fn string(value: &Value) -> Result<&str> {
        let Text(bytes) = value else {
            return Err("expected architecture symbol".into());
        };
        Ok(std::str::from_utf8(bytes)?)
    }
    fn strings(value: &Value) -> Result<Vec<&str>> {
        let Array(values) = value else {
            return Err("expected architecture values".into());
        };
        values.iter().map(|(_, v)| string(v)).collect()
    }
    let Array(rules) = groups else {
        return Err("expected architecture rules".into());
    };
    for (_, group) in rules {
        let name = group.get(&Int(0))?;
        let op = string(&name)?;
        let args = group.get(&Int(1))?;
        let targets = strings(&args)?;
        let negated = group.get(&Int(2))? == Bool(true);
        let Array(rows) = group.get(&Int(3))? else {
            return Err("missing preset rows".into());
        };
        for (symbol, fact) in &rows {
            let class = string(symbol)?;
            let found = match op {
                "toBeTraits" | "toBeClasses" | "toBeEnums" => fact == &Bool(true),
                "toHaveSuffix" => targets.iter().any(|suffix| class.ends_with(suffix)),
                "toHavePublicMethodsBesides" => {
                    strings(fact)?.iter().any(|name| !targets.contains(name))
                }
                "toHaveMethod" => strings(fact)?
                    .iter()
                    .any(|name| targets.iter().any(|m| name.eq_ignore_ascii_case(m))),
                "toUse" => strings(fact)?.iter().any(|dep| {
                    targets.iter().any(|target| {
                        dep == target
                            || dep
                                .strip_prefix(target)
                                .is_some_and(|tail| tail.starts_with('\\'))
                    })
                }),
                "toImplement" | "toExtend" | "toHaveAttribute" => {
                    strings(fact)?.iter().any(|name| targets.contains(name))
                }
                _ => return Err("unknown preset rule".into()),
            };
            assert_ne!(
                found, negated,
                "{class}: {op} {targets:?} (negated={negated})"
            );
        }
    }
    Ok(())
}

fn local_store_unavailable() -> bool {
    use std::io::Read;
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr = SocketAddr::from(([127, 0, 0, 1], 9000));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_secs(1)) else {
        return true;
    };
    let limit = Some(Duration::from_secs(2));
    if stream.set_read_timeout(limit).is_err()
        || stream.set_write_timeout(limit).is_err()
        || stream
            .write_all(b"GET /minio/health/live HTTP/1.0\r\nHost: 127.0.0.1:9000\r\n\r\n")
            .is_err()
    {
        return true;
    }
    let mut prefix = [0; 5];
    stream.read_exact(&mut prefix).is_err() || &prefix != b"HTTP/"
}

// Drop the main future (and release its borrows) before running afterEach.
async fn catch_case(
    future: impl std::future::Future<Output = Result<()>>,
) -> std::thread::Result<Result<()>> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::task::Poll;
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
        Ok(Poll::Pending) => Poll::Pending,
        Ok(Poll::Ready(result)) => Poll::Ready(Ok(result)),
        Err(error) => Poll::Ready(Err(error)),
    }).await
}

impl Application {
    fn browser(directory: CaseDirectory, fixture: &std::path::Path) -> Result<Self> {
        let bindings = directory.0.join("bindings.php");
        let mut command = Command::new("php");
        command.env("LARAVEL_TEST_EFFECTS", fixture.join("effects.jsonl"));
        Self::spawn(Some(directory), bindings, command)
    }
}

fn role_inputs(email: &Value, modules: Value) -> Result<(Option<&str>, Vec<String>)> {
    let email = match email {
        Null => None,
        Text(bytes) => Some(std::str::from_utf8(bytes)?),
        _ => return Err("invalid role email".into()),
    };
    if !modules.is_list() {
        return Err("invalid role module list".into());
    }
    let Array(entries) = modules else { return Err("invalid role modules".into()); };
    let names = entries.into_iter().map(|(_, item)| {
        let Text(bytes) = item else { return Err("invalid role module".into()); };
        Ok(String::from_utf8(bytes)?)
    }).collect::<Result<_>>()?;
    Ok((email, names))
}

fn services(browser: &TestApp) -> Result<Application> {
    let dir = CaseDirectory::create()?;
    std::fs::write(dir.0.join("bindings.php"), "<?php\ndeclare(strict_types=0);\nnamespace PestRustUnit;\nrequire __DIR__.'/strict.php';\nrequire __DIR__.'/adapter.php';\nfunction invokeService(int $id,array $args): mixed {\n    return match ($id) {\n        0 => [...$args[0],$args[1]],\n        1 => browserModules($args[0]),\n        2 => context()->browserRoleModel(...$args),\n        3 => $args[0]->fresh(),\n        4 => $args[0]->name,\n        5 => $args[0]->forceDelete(),\n        default => invokeStrict($id,$args),\n    };\n}\n")?;
    std::fs::write(dir.0.join("strict.php"), "<?php\ndeclare(strict_types=1);\nnamespace PestRustUnit;\nfunction invokeStrict(int $id,array $args): mixed {\n    return match ($id) {\n        default => throw new \\RuntimeException('Unknown service'),\n    };\n}\n")?;
    std::fs::write(dir.0.join("adapter.php"), "<?php\ndeclare(strict_types=1);\n\nnamespace PestRustUnit;\n\n// Optional integration supplied only by the trusted CLI bootstrap. No\n// methods or class names are taken from the browser request.\ninterface BrowserFixtureSync\n{\n    public function beforeService(): void;\n    public function afterService(mixed $result): void;\n}\n\n// Handles are local to one process. Retain objects until the case ends.\nfinal class Registry\n{\n    public static ?BrowserFixtureSync $browserSync = null;\n    public static array $objects = [];\n    public static array $environment = [];\n    public static array $queryCounts = [];\n    public static array $testGlobals = [];\n    public static mixed $context;\n    public static mixed $input = STDIN;\n    public static mixed $output = STDOUT;\n}\n\n// Accept only objects created during the current case. Never resolve a\n// filename, a caller-supplied key or an external OpenSSL configuration.\nfinal class FixtureCertificates\n{\n    private static ?\\WeakMap $owned = null;\n    private static array $exports = [];\n    private static array $publicKeys = [];\n    private static array $certificates = [];\n\n    private static array $pairs = [];\n    private static array $signers = [];\n    private static array $bundles = [];\n\n    public static function build(object $service,mixed $cert,mixed $key,string $password,string $format): mixed\n    {\n        $bundle=$service->certificateBuildAs($cert,$key,$password,$format);\n        if (is_string($bundle) && is_string($cert) && is_string($key) &&\n            isset(self::$certificates[hash('sha256',$cert)],self::$exports[hash('sha256',$key)]))\n            self::$bundles[hash('sha256',$bundle)]=true;\n        return $bundle;\n    }\n\n    public static function fromFake(object $store,string $identifier): array\n    {\n        $class=$store::class;\n        // A local disk fixture can also exercise rejection of a foreign identifier.\n        if ($class===\\App\\Services\\SecureReference\\Adapters\\LocalFilesystemSecretStore::class &&\n            \\app()->environment('testing') && !$store->supportsIdentifier($identifier)) {\n            testDiskPath(\\Illuminate\\Support\\Facades\\Storage::disk('local')->path('.guard'));\n            $store->retrieve($identifier);\n            throw new \\Error('Local fixture unexpectedly accepted a foreign identifier');\n        }\n        if (!str_starts_with($class,'Tests\\\\Support\\\\Fakes\\\\') || !str_ends_with($class,'\\\\FakeSecretStore'))\n            throw new \\Error('Expected the local test store');\n        $fixture=$store->retrieve($identifier);\n        if (isset($fixture['certificate']) && ($fixture['format'] ?? null)==='PKCS12' &&\n            ($bytes=base64_decode($fixture['certificate'],true))!==false)\n            self::$bundles[hash('sha256',$bytes)]=true;\n        return $fixture;\n    }\n\n    private static function options(array $options): array\n    {\n        if (array_diff(array_keys($options),['private_key_type','private_key_bits','curve_name','digest_alg']))\n            throw new \\Error('Unsupported fixture certificate options');\n        return $options;\n    }\n\n    private static function owned(mixed $value, string $type): object\n    {\n        if (!$value instanceof $type || !isset(self::$owned[$value]))\n            throw new \\Error('Expected a certificate fixture from this case');\n        return $value;\n    }\n\n    public static function run(string $operation, array $args): mixed\n    {\n        self::$owned ??= new \\WeakMap;\n        $output = null;\n        switch ($operation) {\n            case 'sodium_crypto_sign_keypair':\n                $pair=sodium_crypto_sign_keypair();\n                self::$pairs[hash('sha256',$pair)]=true;\n                return $pair;\n            case 'sodium_crypto_sign_publickey':\n            case 'sodium_crypto_sign_secretkey':\n                if (!isset(self::$pairs[hash('sha256',$args[0])])) throw new \\Error('Expected a local signing pair');\n                if ($operation==='sodium_crypto_sign_publickey') return sodium_crypto_sign_publickey($args[0]);\n                $key=sodium_crypto_sign_secretkey($args[0]);\n                self::$signers[hash('sha256',$key)]=true;\n                return $key;\n            case 'sodium_crypto_sign_detached':\n                if (!isset(self::$signers[hash('sha256',$args[1])])) throw new \\Error('Expected a local signing fixture');\n                return sodium_crypto_sign_detached($args[0],$args[1]);\n            case 'openssl_pkcs12_read':\n                if (!isset(self::$bundles[hash('sha256',$args[0])])) throw new \\Error('Expected a local test bundle');\n                $ok=openssl_pkcs12_read($args[0],$output,$args[1]);\n                if ($ok) {\n                    self::$certificates[hash('sha256',$output['cert'])]=true;\n                    self::$exports[hash('sha256',$output['pkey'])]=true;\n                }\n                return [$ok,$output];\n            case 'openssl_pkey_new':\n                $value = openssl_pkey_new(self::options($args[0] ?? []));\n                break;\n            case 'openssl_csr_new':\n                $key = self::owned($args[1],\\OpenSSLAsymmetricKey::class);\n                $value = openssl_csr_new($args[0],$key,self::options($args[2] ?? []));\n                break;\n            case 'openssl_csr_sign':\n                $request = self::owned($args[0],\\OpenSSLCertificateSigningRequest::class);\n                $issuer = $args[1]===null ? null : self::owned($args[1],\\OpenSSLCertificate::class);\n                $key = self::owned($args[2],\\OpenSSLAsymmetricKey::class);\n                $value = openssl_csr_sign($request,$issuer,$key,$args[3],self::options($args[4] ?? []),$args[5] ?? 0);\n                break;\n            case 'openssl_pkey_get_private':\n                // Only re-import unencrypted material exported by this case.\n                if (!is_string($args[0]) || !isset(self::$exports[hash('sha256',$args[0])]))\n                    throw new \\Error('Expected an exported case fixture');\n                $value = openssl_pkey_get_private($args[0]);\n                break;\n            case 'openssl_pkey_get_details':\n                $details = openssl_pkey_get_details(self::owned($args[0],\\OpenSSLAsymmetricKey::class));\n                if ($details) self::$publicKeys[hash('sha256',$details['key'])] = true;\n                return $details;\n            case 'openssl_sign':\n                if (!in_array($args[2],[OPENSSL_ALGO_SHA256,OPENSSL_ALGO_SHA1],true))\n                    throw new \\Error('Unsupported test digest');\n                $key=$args[1];\n                if (!is_string($key) || !isset(self::$exports[hash('sha256',$key)]))\n                    $key=self::owned($key,\\OpenSSLAsymmetricKey::class);\n                $ok=openssl_sign($args[0],$output,$key,$args[2]);\n                return [$ok,$output];\n            case 'openssl_verify':\n                if ($args[3]!==OPENSSL_ALGO_SHA256 || !is_string($args[2]) ||\n                    !isset(self::$publicKeys[hash('sha256',$args[2])])) throw new \\Error('Expected a case-local public key');\n                return openssl_verify($args[0],$args[1],$args[2],OPENSSL_ALGO_SHA256);\n            case 'openssl_x509_parse':\n                if (!is_string($args[0]) || !isset(self::$certificates[hash('sha256',$args[0])]))\n                    throw new \\Error('Expected a case-local certificate');\n                return openssl_x509_parse($args[0],$args[1] ?? true);\n            case 'openssl_pkey_export':\n                $ok = openssl_pkey_export(self::owned($args[0],\\OpenSSLAsymmetricKey::class),$output,$args[1] ?? null);\n                if ($ok && !isset($args[1])) self::$exports[hash('sha256',$output)] = true;\n                return [$ok,$output];\n            case 'openssl_x509_export':\n                $ok = openssl_x509_export(self::owned($args[0],\\OpenSSLCertificate::class),$output,$args[1] ?? true);\n                if ($ok) self::$certificates[hash('sha256',$output)] = true;\n                return [$ok,$output];\n            case 'openssl_pkcs12_export':\n                [$cert,$key,$password]=$args;\n                if (!is_string($cert) || !isset(self::$certificates[hash('sha256',$cert)]))\n                    $cert=self::owned($cert,\\OpenSSLCertificate::class);\n                if (!is_string($key) || !isset(self::$exports[hash('sha256',$key)]))\n                    $key=self::owned($key,\\OpenSSLAsymmetricKey::class);\n                $ok=openssl_pkcs12_export($cert,$output,$key,$password);\n                if ($ok) self::$bundles[hash('sha256',$output)]=true;\n                return [$ok,$output];\n            default:\n                throw new \\Error('Unknown certificate fixture operation');\n        }\n        if ($value !== false) self::$owned[$value] = true;\n        return $value;\n    }\n\n    public static function clear(): void\n    {\n        self::$owned = null;\n        self::$pairs = self::$signers = self::$bundles = [];\n        self::$exports = self::$certificates = self::$publicKeys = [];\n    }\n}\n\n// Only loopback fixtures built from this small language are admitted.\n// Rebuild the program from parsed nodes, without comments or source text.\nfinal class FixtureChild\n{\n    private function __construct(private mixed $handle) {}\n\n    private static function program(string $code): string\n    {\n        if (in_array($code,['echo getmypid();','sleep(60);'],true)) return $code;\n        if (strlen($code)>8192) throw new \\LogicException('Oversized fixture');\n        $parser = (new \\PhpParser\\ParserFactory)->createForNewestSupportedVersion();\n        $tree = $parser->parse('<?php '.$code);\n        $visitor = new class extends \\PhpParser\\NodeVisitorAbstract {\n            public int $listeners = 0;\n            public function enterNode(\\PhpParser\\Node $node) {\n                $node->setAttributes([]);\n                if ($node instanceof \\PhpParser\\Node\\Name && $node->isUnqualified()) return null;\n                if ($node instanceof \\PhpParser\\Node\\Expr\\ConstFetch &&\n                    in_array((string)$node->name,['false','PHP_EOL'],true)) return null;\n                if ($node instanceof \\PhpParser\\Node\\Expr\\Variable && is_string($node->name) &&\n                    preg_match('/^[a-z][A-Za-z0-9]*$/D',$node->name) && $node->name!=='this') return null;\n                if ($node instanceof \\PhpParser\\Node\\Expr\\FuncCall && $node->name instanceof \\PhpParser\\Node\\Name) {\n                    $name = (string)$node->name;\n                    $value = $node->args[0]->value ?? null;\n                    if ($name==='stream_socket_server' && count($node->args)===1 &&\n                        $value instanceof \\PhpParser\\Node\\Scalar\\String_ && $value->value==='tcp://127.0.0.1:0' &&\n                        ++$this->listeners===1) return null;\n                    if (in_array($name,['sleep','usleep'],true) && count($node->args)===1 &&\n                        $value instanceof \\PhpParser\\Node\\Scalar\\Int_ && $value->value>=0 &&\n                        $value->value<=($name==='sleep'?10:10000000)) return null;\n                    if ($name==='stream_socket_accept' && count($node->args)===2 &&\n                        $node->args[1]->value instanceof \\PhpParser\\Node\\Scalar\\Int_ &&\n                        $node->args[1]->value->value>=0 && $node->args[1]->value->value<=10) return null;\n                    if (in_array($name,['stream_socket_get_name','explode','trim','strtoupper','substr',\n                        'fwrite','fgets','fclose','array_pad'],true)) return null;\n                }\n                if ($node instanceof \\PhpParser\\Node\\Arg && !$node->byRef && !$node->unpack && !$node->name) return null;\n                if (in_array($node->getType(),['Stmt_Expression','Stmt_Echo','Stmt_If','Stmt_ElseIf','Stmt_Else',\n                    'Stmt_While','Stmt_Break','Stmt_Continue','Expr_Exit','Expr_ErrorSuppress','Expr_Assign',\n                    'Expr_AssignOp_Concat','Expr_BinaryOp_Concat','Expr_BinaryOp_BooleanAnd','Expr_BooleanNot',\n                    'Expr_BinaryOp_Identical','Expr_BinaryOp_NotIdentical','Expr_List','ArrayItem','Expr_ArrayDimFetch',\n                    'Scalar_String','Scalar_Int','Scalar_InterpolatedString','InterpolatedStringPart'],true)) return null;\n                throw new \\LogicException('Unsupported loopback fixture node '.$node->getType());\n            }\n        };\n        $tree = (new \\PhpParser\\NodeTraverser($visitor))->traverse($tree);\n        if ($visitor->listeners!==1) throw new \\LogicException('Expected one loopback listener');\n        return (new \\PhpParser\\PrettyPrinter\\Standard)->prettyPrint($tree);\n    }\n\n    public static function probe(array $indexed,string $path,string $id,string $log,string $duration,mixed $out): self\n    {\n        if (!defined('UNIT_PRIVATE_TEMP') || !\\app()->environment('testing') ||\n            !preg_match('/^[0-9]{1,12}$/D',$id) || !preg_match('/^[1-9][0-9]{0,3}$/D',$duration))\n            throw new \\LogicException('Expected an isolated testing probe');\n        TemporaryFiles::check($log);\n        if (is_resource($out) && get_resource_type($out)==='stream') {\n            $meta=stream_get_meta_data($out);\n            if ($meta['wrapper_type']!=='plainfile' || !str_starts_with($meta['mode'],'a'))\n                throw new \\LogicException('Expected an append-only probe file');\n            TemporaryFiles::check($meta['uri']);\n            $output=$out;\n        } else {\n            TemporaryFiles::check($out);\n            $output=['file',$out,'a'];\n        }\n        $root=realpath(\\base_path());\n        $file=realpath($path);\n        if (!$root || !$file || $file!==$path || !str_starts_with($file,$root.'/tests/Support/') ||\n            basename($file)!=='concurrency_probe.php' ||\n            ($indexed[substr($file,strlen($root)+1)] ?? null)!==hash_file('sha256',$file))\n            throw new \\LogicException('Missing or changed concurrency probe');\n        $ports=[0=>['file','/dev/null','r'],1=>$output,2=>$output];\n        $env=[...getenv(),'CACHE_STORE'=>'redis','APP_ENV'=>'testing'];\n        $handle=proc_open([PHP_BINARY,$file,$id,$log,$duration],$ports,$pipes,null,$env);\n        if (!is_resource($handle)) throw new \\RuntimeException('Cannot start test probe');\n        return new self($handle);\n    }\n\n    public static function start(string $code,bool $output): array\n    {\n        if (!defined('UNIT_PRIVATE_TEMP')) throw new \\LogicException('Expected private process');\n        $none = ['file','/dev/null','w'];\n        $ports = [0=>['file','/dev/null','r'],1=>$output?['pipe','w']:$none,2=>$none];\n        $limits = ['-n','-d','memory_limit=32M','-d','max_execution_time=15','-d','default_socket_timeout=12'];\n        $program = self::program($code);\n        $handle = proc_open([PHP_BINARY,...$limits,'-r',$program],$ports,$pipes,UNIT_PRIVATE_TEMP,[]);\n        if (!is_resource($handle)) throw new \\RuntimeException('Cannot start local fixture');\n        if ($output) stream_set_timeout($pipes[1],15);\n        return [new self($handle),$pipes];\n    }\n\n    public static function checked(self $child): self\n    {\n        if (!is_resource($child->handle)) throw new \\LogicException('Closed fixture process');\n        return $child;\n    }\n\n    public function status(): array { return proc_get_status($this->handle); }\n    public function terminate(): bool { return proc_terminate($this->handle); }\n    public function close(): int { return proc_close($this->handle); }\n    public function __destruct()\n    {\n        if (is_resource($this->handle)) {\n            proc_terminate($this->handle);\n            proc_close($this->handle);\n        }\n    }\n}\n\n// The CLI child inherits the app handles and services the Rust callback\n// over the existing pipe. The holder must never use it until the child exits.\nfunction lockRace(\\Closure $work,\\Illuminate\\Database\\ConnectionInterface $holder,\n    string $session,int $polls,int $delay): bool\n{\n    if (!defined('UNIT_PRIVATE_TEMP') || !function_exists('pcntl_fork') ||\n        !function_exists('posix_kill') || $polls<1 || $delay<1 || $polls*$delay>60_000_000)\n        throw new \\LogicException('Expected an isolated, bounded database race');\n    $pid=pcntl_fork();\n    if ($pid<0) throw new \\RuntimeException('Cannot start database rival');\n    if ($pid===0) {\n        try {\n            $work();\n        } catch (\\Throwable $error) {\n            fwrite(STDERR,\"Database rival failed: \".$error::class.\"\\n\");\n            exit(1);\n        }\n        // Never run the holder's connection shutdown handlers in the rival.\n        posix_kill(getmypid(),SIGKILL);\n        exit(1);\n    }\n    $waited=false;\n    try {\n        for ($i=0;$i<$polls;$i++) {\n            $holder->statement('SELECT pg_stat_clear_snapshot()');\n            $waited=$holder->table('pg_stat_activity')->where('application_name',$session)\n                ->where('wait_event_type','Lock')->exists();\n            if ($waited) break;\n            usleep($delay);\n        }\n        $holder->commit();\n    } catch (\\Throwable $e) {\n        $holder->rollBack();\n        throw $e;\n    } finally {\n        do { $done=pcntl_waitpid($pid,$status); } while ($done<0 && pcntl_get_last_error()===PCNTL_EINTR);\n        if ($done!==$pid || !pcntl_wifsignaled($status) || pcntl_wtermsig($status)!==SIGKILL)\n            throw new \\RuntimeException('Database rival did not complete');\n    }\n    return $waited;\n}\n\nfinal class FixtureStreams\n{\n    private static array $streams = [];\n\n    private static array $protocols = [];\n\n    public static function install(string $protocol,string $class): bool\n    {\n        if (in_array($protocol,stream_get_wrappers(),true) || !class_exists($class,false))\n            throw new \\Error('Expected an unused fixture protocol and local class');\n        if (!stream_wrapper_register($protocol,$class)) return false;\n        self::$protocols[$protocol]=true;\n        return true;\n    }\n\n    public static function remove(string $protocol): bool\n    {\n        if (!isset(self::$protocols[$protocol])) throw new \\Error('Not a fixture protocol');\n        if (!stream_wrapper_unregister($protocol)) return false;\n        unset(self::$protocols[$protocol]);\n        return true;\n    }\n\n    public static function readFixture(string $path)\n    {\n        if (!isset(self::$protocols[explode('://',$path,2)[0]])) throw new \\Error('Not a fixture protocol');\n        return self::register(fopen($path,'rb'));\n    }\n\n    public static function child(string $code,bool $output): array\n    {\n        [$child,$pipes] = FixtureChild::start($code,$output);\n        foreach ($pipes as $pipe) self::register($pipe);\n        return [$child,$pipes];\n    }\n\n    public static function open(string $path, string $mode)\n    {\n        if (!in_array($path,['php://memory','php://temp'],true)) throw new \\Error('Invalid fixture stream');\n        return self::register(fopen($path,$mode));\n    }\n\n    public static function openFile(string $path, string $mode)\n    {\n        TemporaryFiles::check($path);\n        return self::register(fopen($path,$mode));\n    }\n\n    public static function openCsv(string $path)\n    {\n        if (str_contains($path,'://') || !is_file($path) || !stream_is_local($path) ||\n            !str_ends_with(strtolower($path),'.csv')) throw new \\LogicException('Expected local CSV');\n        return self::register(fopen($path,'r'));\n    }\n\n    public static function listener()\n    {\n        return self::register(stream_socket_server('tcp://127.0.0.1:0'));\n    }\n\n    private static function register($stream)\n    {\n        if ($stream !== false) self::$streams[get_resource_id($stream)] = $stream;\n        return $stream;\n    }\n\n    public static function get(int $id)\n    {\n        return self::$streams[$id] ?? throw new \\Error('Unknown fixture stream');\n    }\n\n    // A Laravel export may hand a read-only scratch file to a storage\n    // mock. Its owner closes it. Expose it only while the callback runs.\n    public static function borrow($stream): ?int\n    {\n        if (!is_resource($stream) || get_resource_type($stream)!=='stream') return null;\n        $id=get_resource_id($stream);\n        if (isset(self::$streams[$id])) return null;\n        $storage=getenv('UNIT_STORAGE');\n        $meta=stream_get_meta_data($stream);\n        if (!$storage || realpath($storage)!==$storage || ($meta['wrapper_type'] ?? '')!=='plainfile' ||\n            !in_array($meta['mode'],['r','rb'],true) || !isset($meta['uri'])) return null;\n        $path=realpath($meta['uri']);\n        if (!$path || !str_starts_with($path,$storage.'/app/') || !is_file($path)) return null;\n        $stat=fstat($stream);\n        if (!$stat || $stat['dev']!==stat($path)['dev'] || $stat['ino']!==fileinode($path)) return null;\n        self::register($stream);\n        return $id;\n    }\n\n    public static function release(int $id): void\n    {\n        unset(self::$streams[$id]);\n    }\n\n    public static function check($stream)\n    {\n        if (!is_resource($stream) || self::get(get_resource_id($stream)) !== $stream)\n            throw new \\Error('Expected an open fixture stream');\n        return $stream;\n    }\n\n    public static function clear(): void\n    {\n        foreach (self::$streams as $stream) if (is_resource($stream)) fclose($stream);\n        self::$streams = [];\n        foreach (array_keys(self::$protocols) as $protocol) self::remove($protocol);\n    }\n}\n\nfunction eachCollection(\\Illuminate\\Support\\Enumerable $items, \\Closure $callback): \\Illuminate\\Support\\Enumerable\n{\n    return $items->each($callback);\n}\n\nfunction filesystemAdapter(\\Illuminate\\Filesystem\\FilesystemAdapter $disk): \\Illuminate\\Filesystem\\FilesystemAdapter\n{\n    return $disk;\n}\n\n// Accept only a renamed, scalar private timestamp in a job created here.\n// The rest of the serialized bytes, including the class, must match exactly.\nfinal class FixtureJobs\n{\n    public static array $originals=[];\n\n    public static function remember(object $job): string\n    {\n        $wire=serialize($job);\n        if ($job instanceof \\Illuminate\\Contracts\\Queue\\ShouldQueue) self::$originals[$wire]=$job::class;\n        return $wire;\n    }\n\n    public static function restore(string $wire,string $class): object\n    {\n        if ((self::$originals[$wire] ?? null)!==$class) throw new \\LogicException('Unrecorded queue payload');\n        return unserialize($wire,['allowed_classes'=>[$class,\\Carbon\\Carbon::class,\\Illuminate\\Support\\Carbon::class,\n            \\Carbon\\CarbonImmutable::class,\\DateTime::class,\\DateTimeImmutable::class]]);\n    }\n\n    public static function revision(string $wire): object\n    {\n        foreach (self::$originals as $original=>$class) {\n            $pattern='~s:(\\d+):\"\\x00'.preg_quote($class,'~').'\\x00([A-Za-z_]\\w*At)\";s:(\\d+):\"([0-9T: .+-]+)\";~';\n            if (preg_match_all($pattern,$original,$a)!==1 || preg_match_all($pattern,$wire,$b)!==1 ||\n                $a[2][0]===$b[2][0] || (int)$b[1][0]!==strlen($class)+2+strlen($b[2][0]) ||\n                (int)$b[3][0]!==strlen($b[4][0]) ||\n                preg_replace($pattern,'#',$wire)!==preg_replace($pattern,'#',$original)) continue;\n            $result=unserialize($wire,['allowed_classes'=>[$class]]);\n            if ($result instanceof $class) return $result;\n        }\n        throw new \\Error('Expected a local queued job with one revised timestamp');\n    }\n}\n\nfunction queueJob(object $job): object\n{\n    if (!in_array(\\Illuminate\\Queue\\InteractsWithQueue::class,class_uses_recursive($job),true))\n        throw new \\Error('Expected a Laravel queue job');\n    return $job;\n}\n\n// The protocol writes directly to its stream. Never drain an application\n// buffer or allow a GD encoder to write image bytes into the protocol.\nfinal class FixtureBuffer\n{\n    private static array $levels = [];\n\n    public static function start(): bool\n    {\n        if (!ob_start()) return false;\n        self::$levels[] = ob_get_level();\n        return true;\n    }\n\n    private static function check(): void\n    {\n        if (!self::$levels || end(self::$levels)!==ob_get_level()) throw new \\Error('Expected a fixture buffer');\n    }\n\n    public static function output(\\Closure $encoder, \\GdImage $image, mixed ...$options): bool\n    {\n        self::check();\n        return $encoder($image,...$options);\n    }\n\n    public static function take(): string|false\n    {\n        self::check();\n        array_pop(self::$levels);\n        return ob_get_clean();\n    }\n\n    public static function finish(): void\n    {\n        if (!self::$levels) return;\n        try {\n            while (self::$levels) self::take();\n        } finally {\n            self::$levels = [];\n        }\n        throw new \\Error('Unclosed fixture buffer');\n    }\n}\n\nfunction applicationSearch(string $pattern,bool $relative,bool $basic): ?string\n{\n    $root = realpath(\\app_path());\n    if (!$root || !is_dir($root) || $root!==realpath(\\base_path('app')) ||\n        str_contains($pattern,\"\\0\") || strlen($pattern)>8192) throw new \\LogicException('Expected application source scan');\n    $command = ['/usr/bin/grep',$basic ? '-rln' : '-rlE','--include=*.php','-e',$pattern,'--',$relative?'app/':$root];\n    $process = proc_open($command,[0=>['file','/dev/null','r'],1=>['pipe','w'],2=>['file','/dev/null','w']],\n        $pipes,dirname($root));\n    if (!is_resource($process)) throw new \\RuntimeException('Cannot start source scan');\n    try {\n        $matches = stream_get_contents($pipes[1]);\n    } finally {\n        fclose($pipes[1]);\n        $status = proc_close($process);\n    }\n    if ($matches===false || !in_array($status,[0,1],true)) throw new \\RuntimeException('Source scan failed');\n    return $matches==='' ? null : $matches;\n}\n\nfunction applicationUrl(string $class,string $name): string\n{\n    if (!str_starts_with($class,'App\\\\') || !str_ends_with($name,'_URL'))\n        throw new \\LogicException('Expected application URL constant');\n    $constant = new \\ReflectionClassConstant($class,$name);\n    if (!$constant->isPublic() || !is_string($url=$constant->getValue()))\n        throw new \\LogicException('Expected public URL');\n    return $url;\n}\n\nfunction invokeEnumMethod(string $class,string $name): mixed\n{\n    if (!str_starts_with($class,'App\\\\') || !enum_exists($class))\n        throw new \\LogicException('Expected an application enum');\n    $method = new \\ReflectionMethod($class,$name);\n    if (!$method->isStatic() || !$method->isPublic() || $method->getNumberOfRequiredParameters() ||\n        $method->getDeclaringClass()->getName()!==$class) throw new \\LogicException('Expected a public static enum method');\n    return $class::$name();\n}\n\nfunction enumCaseNamed(string $class,string $name): \\UnitEnum\n{\n    foreach ($class::cases() as $case) if ($case->name===$name) return $case;\n    throw new \\Error('Unknown enum case '.$class.'::'.$name);\n}\n\nfunction requireMessage(string $message): string\n{\n    return $message;\n}\n\nfunction containsValue(mixed $subject, mixed $needle): bool\n{\n    if (is_string($subject)) return str_contains($subject,(string)$needle);\n    if ($subject instanceof \\SplObjectStorage) {\n        return is_object($needle) && $subject->offsetExists($needle);\n    }\n    if (!is_iterable($subject)) throw new \\Error('Expected iterable for toContain');\n    foreach ($subject as $value) {\n        if ($value === $needle) return true;\n    }\n    return false;\n}\n\nfunction keyEquals(mixed $subject, string|int $key, mixed $expected): bool\n{\n    $current = keySubject($subject);\n    // A literal dotted key takes precedence over a nested path.\n    $path = array_key_exists($key,$current) ? [$key] : explode('.',(string)$key);\n    foreach ($path as $part) {\n        if (!is_array($current) || !array_key_exists($part,$current)) return false;\n        $current = $current[$part];\n    }\n    return (new \\PHPUnit\\Framework\\Constraint\\IsEqual($expected))->evaluate($current,'',true);\n}\n\nfunction keySubject(mixed $value): array\n{\n    return is_object($value) && method_exists($value,'toArray') ? $value->toArray() : (array)$value;\n}\n\n// Register once per dispatcher, including in reusable workers. Keep active\n// counters only until the current case finishes, even when it aborts.\nfunction watchQueries(mixed $expected, ?string $connection): void\n{\n    if (!is_int($expected)) throw new \\TypeError('Expected an integer query count');\n    $db = \\Illuminate\\Container\\Container::getInstance()->make('db')->connection($connection);\n    $events = $db->getEventDispatcher() ?? throw new \\LogicException('Database events unavailable');\n    static $registered;\n    $registered ??= new \\WeakMap();\n    if (!isset($registered[$events])) {\n        $id = spl_object_id($events);\n        $db->listen(static function (\\Illuminate\\Database\\Events\\QueryExecuted $event) use ($id): void {\n            foreach (Registry::$queryCounts as $counter) {\n                if ($counter->dispatcher === $id && (!$counter->filter || $counter->db === $event->connection)) {\n                    $counter->actual++;\n                }\n            }\n        });\n        $registered[$events] = true;\n    }\n    Registry::$queryCounts[] = (object)[\n        'expected'=>$expected, 'actual'=>0, 'db'=>$db,\n        'dispatcher'=>spl_object_id($events), 'filter'=>$connection!==null,\n    ];\n}\n\nfunction databaseQuery(string|\\Illuminate\\Database\\Eloquent\\Model $table, ?string $connection): \\Illuminate\\Database\\Query\\Builder\n{\n    if (is_string($table) && is_subclass_of($table,\\Illuminate\\Database\\Eloquent\\Model::class)) $table = new $table();\n    if (is_object($table)) {\n        $connection = $connection ?: $table->getConnectionName();\n        $table = $table->getTable();\n    }\n    $db = \\Illuminate\\Container\\Container::getInstance()->make('db');\n    return $db->connection($connection ?: $db->getDefaultConnection())->table($table);\n}\n\nfunction databaseHas($table, array $data, ?string $connection): bool\n{\n    if ($data && array_is_list($data)) throw new \\RuntimeException('Expected one row of column values');\n    if ($table instanceof \\Illuminate\\Database\\Eloquent\\Model) {\n        $data = [$table->getKeyName()=>$table->getKey(),...$data];\n    }\n    return databaseQuery($table,$connection)->where($data)->exists();\n}\n\n// Both assertions require an existing row. A missing row is not a live row.\nfunction databaseSoftState(string|\\Illuminate\\Database\\Eloquent\\Model $table, array $data,\n    ?string $connection, string $column, bool $deleted): bool\n{\n    if ($data && array_is_list($data)) throw new \\RuntimeException('Expected one row of column values');\n    if ($table instanceof \\Illuminate\\Database\\Eloquent\\Model) {\n        if (in_array(\\Illuminate\\Database\\Eloquent\\SoftDeletes::class,class_uses_recursive($table),true)) {\n            $data[$table->getKeyName()] = $table->getKey();\n            $connection = $table->getConnectionName();\n            $column = $table->getDeletedAtColumn();\n        }\n    } elseif (is_subclass_of($table,\\Illuminate\\Database\\Eloquent\\Model::class)) {\n        $table = new $table();\n        $column = $table->getDeletedAtColumn() ?: $column;\n    }\n    $query = databaseQuery($table,$connection)->where($data);\n    return ($deleted ? $query->whereNotNull($column) : $query->whereNull($column))->exists();\n}\n\nfunction queryParams(string $query): array\n{\n    parse_str($query,$params);\n    return $params;\n}\n\nfunction offsetValue(\\ArrayAccess|\\SimpleXMLElement $object, mixed $key): mixed\n{\n    return $object[$key];\n}\n\nfunction browserModules(array $values): array\n{\n    if (!array_is_list($values)) throw new \\InvalidArgumentException('Expected browser module list');\n    return array_map(static function ($value): string {\n        if ($value instanceof \\BackedEnum) return (string)$value->value;\n        if (is_string($value)) return $value;\n        throw new \\InvalidArgumentException('Expected browser module name or backed enum');\n    },$values);\n}\n\nfunction context(): object\n{\n    if (!is_object(Registry::$context)) throw new \\RuntimeException('Bootstrap must return a test context');\n    return Registry::$context;\n}\n\nfunction requireTraitMethod(string $type, string $name, string $hash, int $line): void\n{\n    $method = new \\ReflectionMethod(context(),$name);\n    $source = new \\ReflectionMethod($type,$name);\n    $file = $source->getFileName();\n    if (!$file || $file!==$method->getFileName() || $source->getStartLine()!==$method->getStartLine() ||\n        $source->getStartLine()!==$line || hash_file('sha256',$file)!==$hash) {\n        throw new \\Error('Test trait method changed: '.$name);\n    }\n}\n\nfunction requireContext(string $type): void\n{\n    $instance = context();\n    if ($instance instanceof $type) return;\n    if (function_exists('class_uses_recursive') && in_array($type, class_uses_recursive($instance),true)) return;\n    throw new \\RuntimeException(\"Missing test context requirement: $type\");\n}\n\n// Pest binds its test body to the test case. Reproduce this scope only\n// for a static, zero-argument fixture from an explicitly required trait.\nfunction traitFixture(string $name, array $requirements): mixed\n{\n    $instance = context();\n    if (!method_exists($instance,$name)) throw new \\Error('Missing trait fixture');\n    $method = new \\ReflectionMethod($instance,$name);\n    if (!$method->isStatic() || $method->isPrivate() || $method->getNumberOfRequiredParameters())\n        throw new \\Error('Unsupported trait fixture signature');\n    foreach ($requirements as $type) {\n        if (!trait_exists($type) || !method_exists($type,$name)) continue;\n        $source = new \\ReflectionMethod($type,$name);\n        if (!$source->isStatic() || $source->isPrivate() || $source->isAbstract() ||\n            !$source->getFileName() || $method->getFileName()!==$source->getFileName() ||\n            $method->getStartLine()!==$source->getStartLine()) continue;\n        return (function () use ($name) { return static::$name(); })->call($instance);\n    }\n    throw new \\Error('Expected a method from a declared test trait');\n}\n\nfunction browserFooterAmount(mixed $raw, string $format): ?float\n{\n    if ($raw===null || $raw==='') return null;\n    $value=preg_replace('/[^\\d.,-]/','',(string)$raw) ?? '';\n    if ($format==='spanish') return (float)str_replace(['.',','],['','.'],$value);\n    if ($format!=='mixed') throw new \\LogicException('Unknown footer format');\n    $comma=strrpos($value,',');\n    $point=strrpos($value,'.');\n    if ($comma!==false && $point!==false) {\n        $value=str_replace($comma>$point ? '.' : ',','',$value);\n        return (float)str_replace(',','.',$value);\n    }\n    $position=$comma!==false ? $comma : $point;\n    if ($position===false) return (float)$value;\n    $replacement=strlen($value)-$position===3 ? '.' : '';\n    return (float)str_replace($value[$position],$replacement,$value);\n}\n\nfunction browserCellCounts(array $cells, int $width, array $indices): array\n{\n    if (count($cells)<$width) throw new \\RuntimeException(\"Expected at least $width table cells\");\n    return array_map(static fn(int $index): int => (int)$cells[$index],$indices);\n}\n\nfunction browserNumber(string $raw, string $mode): int|float\n{\n    if ($mode==='integer') return (int)$raw;\n    if ($mode==='digits') {\n        $digits=preg_replace('/[^\\d-]/u','',$raw) ?? '';\n        if ($digits==='') throw new \\RuntimeException('Expected a signed integer in the displayed text');\n        return (int)$digits;\n    }\n    if ($mode==='total') {\n        if (preg_match('/de\\s+([\\d.]+)/u',$raw,$matches)!==1) throw new \\RuntimeException('Missing pagination total');\n        return (int)str_replace('.','',$matches[1]);\n    }\n    if ($mode!=='amount') throw new \\LogicException('Unknown browser number format');\n    $number=preg_replace('/[^\\d,.-]/u','',$raw) ?? '';\n    $number=str_replace(['.',','],['','.'],$number);\n    if ($number==='' || !is_numeric($number)) throw new \\RuntimeException('Invalid localized amount');\n    return (float)$number;\n}\n\nfunction browserNotificationFile(): string\n{\n    $path=getenv('LARAVEL_TEST_EFFECTS');\n    if (!$path || !app()->environment('testing')) throw new \\Error('Expected isolated browser notifications');\n    return dirname($path).'/notifications.jsonl';\n}\n\nfunction browserNotifications(): void\n{\n    \\Illuminate\\Support\\Facades\\Notification::fake();\n    if (file_put_contents(browserNotificationFile(),'',LOCK_EX)===false) throw new \\Error('Cannot prepare notifications');\n}\n\nfunction browserAssertSentTo(object $recipient, string $notification): void\n{\n    $fake=notificationFake(\\Illuminate\\Support\\Facades\\Notification::getFacadeRoot());\n    if ($fake->sent($recipient,$notification)->isNotEmpty()) return;\n    $expected=[$recipient::class,(string)$recipient->getKey(),$notification];\n    $file=fopen(browserNotificationFile(),'rb');\n    if (!$file) throw new \\Error('Cannot read notifications');\n    try {\n        if (!flock($file,LOCK_SH)) throw new \\Error('Cannot lock notifications');\n        while (($line=fgets($file))!==false) {\n            if (json_decode($line,true,flags:JSON_THROW_ON_ERROR)===$expected) return;\n        }\n    } finally {\n        fclose($file);\n    }\n    throw new \\AssertionError(\"Expected $notification for \".$recipient::class);\n}\n\nfunction browserHttpResponses(array $responses): void\n{\n    $path=getenv('LARAVEL_TEST_EFFECTS');\n    if (!$path || !app()->environment('testing')) throw new \\Error('Expected isolated browser HTTP fixtures');\n    $plan=json_encode($responses,JSON_THROW_ON_ERROR | JSON_PRESERVE_ZERO_FRACTION);\n    if (file_put_contents(dirname($path).'/http-responses.json',$plan,LOCK_EX)!==strlen($plan)) {\n        throw new \\Error('Cannot write browser HTTP responses');\n    }\n    \\Illuminate\\Support\\Facades\\Http::preventStrayRequests();\n    \\Illuminate\\Support\\Facades\\Http::fake(array_map(\n        static fn (array $reply)=>\\Illuminate\\Support\\Facades\\Http::response(...$reply),$responses));\n}\n\n// Define the same constant Pennant resolver in both Laravel applications.\n// Never transfer closures or executable PHP between processes.\nfunction browserFeature(string $feature, bool $enabled): void\n{\n    $path=getenv('LARAVEL_TEST_EFFECTS');\n    if (!$path || !app()->environment('testing')) throw new \\Error('Expected an isolated browser feature');\n    \\Laravel\\Pennant\\Feature::define($feature,static fn (): bool => $enabled);\n    $line=json_encode([$feature,$enabled],JSON_THROW_ON_ERROR).\"\\n\";\n    if (file_put_contents(dirname($path).'/features.jsonl',$line,FILE_APPEND|LOCK_EX)!==strlen($line)) {\n        throw new \\Error('Cannot write browser feature');\n    }\n}\n\n// Use the same isolated root as TestingBridge across requests and the CLI.\nfunction browserDisk(string $disk): void\n{\n    $path = getenv('LARAVEL_TEST_EFFECTS');\n    if (!$path || !preg_match('/^[A-Za-z0-9_-]+$/D',$disk)) throw new \\Error('Invalid browser disk');\n    \\Illuminate\\Support\\Facades\\Storage::set($disk, \\Illuminate\\Support\\Facades\\Storage::build([\n        'driver'=>'local','root'=>dirname($path).'/disks/'.$disk,\n    ]));\n}\n\nfunction notificationFake(\\Illuminate\\Support\\Testing\\Fakes\\NotificationFake $fake): \\Illuminate\\Support\\Testing\\Fakes\\NotificationFake\n{\n    return $fake;\n}\n\nfunction mockTarget(\\Mockery\\LegacyMockInterface $mock): \\Mockery\\LegacyMockInterface\n{\n    return $mock;\n}\n\nfunction expectsTarget(\\Mockery\\MockInterface|\\LaravelJsonApi\\Testing\\TestBuilder $target): object\n{\n    return $target;\n}\n\nfunction asClosure(\\Closure|array|\\Illuminate\\Database\\Seeder $value): \\Closure\n{\n    if ($value instanceof \\Closure) return $value;\n    if ($value instanceof \\Illuminate\\Database\\Seeder) return \\Closure::fromCallable($value);\n    // Laravel config files commonly use [ApplicationClass::class, 'method'].\n    if (!array_is_list($value) || count($value)!==2 || !is_string($value[0]) ||\n        !str_starts_with($value[0],'App\\\\') || !is_string($value[1]) || !is_callable($value)) {\n        throw new \\Error('Expected an application callable');\n    }\n    return \\Closure::fromCallable($value);\n}\n\nfunction jsonApiType(\\LaravelJsonApi\\Testing\\TestBuilder $builder, string $resource): object\n{\n    return $builder->expects($resource);\n}\n\nfunction pendingCommand(\\Illuminate\\Testing\\PendingCommand $command): \\Illuminate\\Testing\\PendingCommand\n{\n    return $command;\n}\n\nfunction apiResponse(\\LaravelJsonApi\\Testing\\TestResponse $response): \\LaravelJsonApi\\Testing\\TestResponse\n{\n    return $response;\n}\n\nfunction scopeClass(mixed $class): string\n{\n    if (!is_string($class) || !str_starts_with($class,'App\\\\') ||\n        !is_subclass_of($class,\\Illuminate\\Database\\Eloquent\\Scope::class))\n        throw new \\Error('Expected an application model scope');\n    return $class;\n}\n\nfunction payloadOption(object $payload, string $method, mixed $value): object\n{\n    if ($payload instanceof \\Spatie\\LaravelData\\Contracts\\IncludeableData && is_string($value)) {\n        if ($method==='include') return $payload->include($value);\n        if ($method==='exclude') return $payload->exclude($value);\n    }\n    if (!str_starts_with($payload::class,'Tests\\\\Support\\\\Payloads\\\\') ||\n        !preg_match('/^with[A-Z][a-zA-Z0-9_]*$/D',$method) || !method_exists($payload,$method))\n        throw new \\Error('Unknown test payload option');\n    $option = new \\ReflectionMethod($payload,$method);\n    if (!$option->isPublic() || $option->isStatic() || $option->getNumberOfParameters()!==1 ||\n        $option->getParameters()[0]->isPassedByReference()) throw new \\Error('Invalid test payload option');\n    $result = $payload->$method($value);\n    if (!$result instanceof $payload) throw new \\Error('Expected a payload builder');\n    return $result;\n}\n\n// Catalogue contracts call label(), code() and other non-boolean enum methods.\nfunction enumCaseMethod(\\UnitEnum $case, string $name): mixed\n{\n    if (!method_exists($case,$name) || str_starts_with($name,'__')) throw new \\Error('Unknown enum method');\n    $method = new \\ReflectionMethod($case,$name);\n    if (!$method->isPublic() || $method->isStatic() || $method->getNumberOfRequiredParameters())\n        throw new \\Error('Expected a public enum instance method without required arguments');\n    return $case->$name();\n}\n\nfunction enumPredicate(\\UnitEnum $case, string $name): bool\n{\n    if (!method_exists($case,$name) || str_starts_with($name,'__')) throw new \\Error('Unknown enum predicate');\n    $method = new \\ReflectionMethod($case,$name);\n    if (!$method->isPublic() || $method->isStatic() || $method->getNumberOfRequiredParameters() ||\n        (string)$method->getReturnType()!=='bool') throw new \\Error('Expected an enum predicate');\n    return $case->$name();\n}\n\nfunction modelClass(mixed $class): string\n{\n    if (!is_string($class) || !is_subclass_of($class,\\Illuminate\\Database\\Eloquent\\Model::class))\n        throw new \\Error('Expected an Eloquent model class');\n    return $class;\n}\n\nfunction factoryState(\\Illuminate\\Database\\Eloquent\\Factories\\Factory $factory, string $state): object\n{\n    $base = \\Illuminate\\Database\\Eloquent\\Factories\\Factory::class;\n    if (!method_exists($factory,$state) || method_exists($base,$state) ||\n        preg_match('/^(?:__|assert|expect|should|mock)/i',$state)) {\n        throw new \\Error('Unknown factory state');\n    }\n    $method = new \\ReflectionMethod($factory,$state);\n    if (!$method->isPublic() || $method->isStatic() || $method->getNumberOfRequiredParameters()) {\n        throw new \\Error('Invalid factory state');\n    }\n    $result = $factory->$state();\n    if (!$result instanceof $base) throw new \\Error('Expected a factory state');\n    return $result;\n}\n\nfunction phpSourcePaths(\\RecursiveIteratorIterator $files,array $excluded): array\n{\n    $paths=[];\n    foreach ($files as $file) {\n        if (!$file->isFile() || $file->getExtension()!=='php') continue;\n        $path=$file->getPathname();\n        foreach ($excluded as $part) if (str_contains($path,$part)) continue 2;\n        $paths[]=$path;\n    }\n    return $paths;\n}\n\nfunction matchingPhpPaths(array $roots,array $matches,string $pattern,?string $underPrefix): array\n{\n    // Keep PHP array overwrite and iteration order even for overlapping roots.\n    $sources=[];\n    foreach ($roots as $root) {\n        $files=new \\RecursiveIteratorIterator(new \\RecursiveDirectoryIterator(\\base_path($root),\\FilesystemIterator::SKIP_DOTS));\n        foreach ($files as $file) {\n            if ($file->getExtension()==='php') {\n                $sources[str_replace(\\base_path().'/', '', $file->getPathname())]=(string)file_get_contents($file->getPathname());\n            }\n        }\n    }\n    foreach ($sources as $path=>$contents) {\n        if (($underPrefix===null || str_starts_with($path,$underPrefix)) && preg_match($pattern,$contents)===1) {\n            $matches[]=$path;\n        }\n    }\n    return $matches;\n}\n\nfunction filesWithExtension(iterable $files, string $extension): \\Generator\n{\n    foreach ($files as $file) {\n        if ($file->isDir() || $file->getExtension() !== $extension) continue;\n        yield $file;\n    }\n}\n\nfunction matchingSources(array $paths, array $literals): \\Generator\n{\n    foreach ($paths as $path) {\n        $source=readLocalFile($path);\n        if ($source===false) throw new \\RuntimeException('Cannot read source');\n        foreach ($literals as $literal) {\n            if (str_contains($source,$literal)) {\n                yield $path=>$source;\n                break;\n            }\n        }\n    }\n}\n\nfunction tokenCandidates(iterable $files, string $literal): \\Generator\n{\n    foreach ($files as $path=>$source) {\n        if (!is_string($source) || str_contains($source,$literal)) yield $path=>$source;\n    }\n}\n\n// Project the token text in the process that owns the PHP tokenizer.\nfunction uncommentedTokens(string $source): string\n{\n    $result='';\n    foreach (token_get_all($source) as $token) {\n        if (is_array($token) && in_array($token[0],[T_COMMENT,T_DOC_COMMENT],true)) continue;\n        $result.=is_array($token) ? $token[1] : $token;\n    }\n    return $result;\n}\n\nfunction pixelCoordinates(\\GdImage $image, int $size, int $threshold): array\n{\n    $xs = $ys = [];\n    $x = null;\n    for ($y=0; $y<$size; ++$y) {\n        for ($x=0; $x<$size; ++$x) {\n            if ((imagecolorsforindex($image,imagecolorat($image,$x,$y))['red'] ?? 255)<$threshold) {\n                $xs[]=$x;\n                $ys[]=$y;\n            }\n        }\n    }\n    return [$xs,$ys,$x,$y];\n}\n\nfunction nextMatchingPixel(\\GdImage $image, int $column, int $y, int $limit, int $mask, int $threshold): int\n{\n    while ($y < $limit && (imagecolorat($image,$column,$y) & $mask) > $threshold) ++$y;\n    return $y;\n}\n\n// Give each task a fresh temporary directory even\n// when several binaries use the same prefix at the same time.\nfinal class TemporaryFiles\n{\n    private static ?string $directory = null;\n\n    // Some exporters use a fixed /tmp root even when sys_temp_dir is\n    // private. Only allow an empty directory at a name minted in this case.\n    private static array $issued = [];\n    private static array $owned = [];\n\n    public static function freshUuid(): \\Ramsey\\Uuid\\UuidInterface\n    {\n        $uuid = \\Ramsey\\Uuid\\Uuid::uuid7();\n        self::$issued['/tmp/'.$uuid.'.csv'] = true;\n        return $uuid;\n    }\n\n    private static function releaseDirectory(string $path): bool\n    {\n        clearstatcache(true,$path);\n        $stat = @lstat($path);\n        if (!$stat || ($stat['mode'] & 0170000)!==0040000 ||\n            [$stat['dev'],$stat['ino']]!==self::$owned[$path]) {\n            throw new \\Error('Temporary directory changed');\n        }\n        if (!rmdir($path)) throw new \\Error('Expected an empty temporary directory');\n        unset(self::$owned[$path]);\n        return true;\n    }\n\n    public static function directory(): string\n    {\n        if (defined('UNIT_PRIVATE_TEMP')) return self::$directory = UNIT_PRIVATE_TEMP;\n        if (self::$directory === null) {\n            $root = realpath(sys_get_temp_dir());\n            if ($root === false) throw new \\Error('Missing temporary directory');\n            $dir = $root.'/unit-'.bin2hex(random_bytes(16));\n            if (!mkdir($dir,0700)) throw new \\Error('Cannot create temporary directory');\n            self::$directory = $dir;\n            static $registered = false;\n            if (!$registered) {\n                register_shutdown_function(self::clear(...));\n                $registered = true;\n            }\n        }\n        return self::$directory;\n    }\n\n    private static ?string $cwd = null;\n\n    public static function changeDirectory(string $path): bool\n    {\n        if (self::$cwd!==null && $path===self::$cwd) {\n            $ok=chdir($path);\n            if ($ok) self::$cwd=null;\n            return $ok;\n        }\n        if (self::$cwd!==null || !str_starts_with($path,self::directory().'/') ||\n            realpath($path)!==$path || !is_dir($path)) throw new \\LogicException('Expected private working directory');\n        $previous=getcwd();\n        if ($previous===false || !chdir($path)) return false;\n        self::$cwd=$previous;\n        return true;\n    }\n\n    private static ?string $originalBase = null;\n\n    public static function resourceRoot(array $inputs): void\n    {\n        if (!defined('UNIT_PRIVATE_TEMP') || self::$originalBase!==null || !\\app()->environment('testing'))\n            throw new \\Error('Expected an isolated resource fixture');\n        $base=self::directory().'/application';\n        if (file_exists($base) || is_link($base) || !mkdir($base,0700))\n            throw new \\Error('Cannot prepare private resources');\n        foreach ($inputs as $relative) {\n            if (!preg_match('~^(?:[a-zA-Z0-9_-]+/)*[a-zA-Z0-9_-]+(?:[.][a-zA-Z0-9_-]+)+$~D',$relative))\n                throw new \\Error('Expected a relative resource file');\n            $source=\\resource_path($relative);\n            $dest=$base.'/resources/'.$relative;\n            if (!is_file($source) || realpath($source)!==$source ||\n                (!is_dir(dirname($dest)) && !mkdir(dirname($dest),0700,true)) || !copy($source,$dest))\n                throw new \\Error('Cannot stage fixture resource');\n        }\n        self::$originalBase=\\app()->basePath();\n        \\app()->setBasePath($base);\n    }\n\n    public static function fixtureRoot(string $dir): void\n    {\n        if (!defined('UNIT_PRIVATE_TEMP') || self::$originalBase!==null ||\n            !preg_match('~^tests/Support/Fixtures/[a-zA-Z0-9_-]+/$~D',$dir))\n            throw new \\Error('Expected an isolated fixture directory');\n        $base = self::directory().'/application';\n        if (file_exists($base) || is_link($base) || !mkdir($base.'/'.$dir,0700,true))\n            throw new \\Error('Cannot prepare temporary application root');\n        self::$originalBase = \\app()->basePath();\n        \\app()->setBasePath($base);\n        if (\\base_path()!==$base) throw new \\Error('Cannot redirect fixture output');\n    }\n\n    public static function create(string $prefix): string\n    {\n        $path = tempnam(self::directory(),$prefix);\n        if ($path === false || dirname($path) !== self::$directory) throw new \\Error('Cannot create temporary file');\n        return $path;\n    }\n\n    public static function clear(): void\n    {\n        self::$issued = [];\n        foreach (array_keys(self::$owned) as $path) self::releaseDirectory($path);\n        if (self::$cwd!==null) self::changeDirectory(self::$cwd);\n        if (self::$originalBase!==null) {\n            \\app()->setBasePath(self::$originalBase);\n            self::$originalBase = null;\n        }\n        self::$links = [];\n        $dir = self::$directory;\n        self::$directory = null;\n        if (defined('UNIT_PRIVATE_TEMP') && $dir===UNIT_PRIVATE_TEMP) return; // Rust owns this root.\n        if ($dir === null || is_link($dir) || !is_dir($dir)) return;\n        $entries = new \\RecursiveDirectoryIterator($dir, \\FilesystemIterator::SKIP_DOTS);\n        foreach (new \\RecursiveIteratorIterator($entries, \\RecursiveIteratorIterator::CHILD_FIRST) as $entry) {\n            if ($entry->isLink() || !$entry->isDir()) unlink($entry->getPathname());\n            else rmdir($entry->getPathname());\n        }\n        rmdir($dir);\n    }\n\n    public static function check(string $path): void\n    {\n        $dir = self::$directory;\n        $parent = dirname($path);\n        // The canonical parent check below rejects links and path traversal.\n        if (defined('UNIT_PRIVATE_TEMP')) $dir = UNIT_PRIVATE_TEMP;\n        if ($dir === null || str_contains($path,\"\\0\") || !str_starts_with($path,$dir.'/') ||\n            $path !== $parent.'/'.basename($path) || realpath($parent) !== $parent ||\n            is_link($dir) || is_link($path) || in_array(basename($path),['.','..'],true) ||\n            (file_exists($path) && (!is_file($path) || stat($path)['nlink'] !== 1))) {\n            throw new \\Error('Expected a case-local temporary file');\n        }\n    }\n\n    public static function makeDirectory(string $path, int $mode = 0777, bool $recursive = false): bool\n    {\n        if (isset(self::$issued[$path]) && !$recursive && $mode===0777) {\n            unset(self::$issued[$path]);\n            if (!@mkdir($path,0700)) throw new \\Error('Expected a fresh directory name');\n            $stat = lstat($path);\n            if (!$stat || is_link($path)) throw new \\Error('Invalid temporary directory');\n            self::$owned[$path] = [$stat['dev'],$stat['ino']];\n            return true;\n        }\n        $dir = defined('UNIT_PRIVATE_TEMP') ? UNIT_PRIVATE_TEMP : self::$directory;\n        if ($dir === null || !str_starts_with($path,$dir.'/') || str_contains($path,\"\\0\") ||\n            is_link($dir)) throw new \\Error('Expected a case-local directory');\n        $parent = $dir;\n        foreach (explode('/',substr($path,strlen($dir)+1)) as $part) {\n            $parent .= '/'.$part;\n            if ($part==='' || $part==='.' || $part==='..' || is_link($parent))\n                throw new \\Error('Expected a case-local directory');\n        }\n        return mkdir($path,$mode,$recursive);\n    }\n\n    public static function removeDirectory(string $path, bool $quiet): bool\n    {\n        if (isset(self::$owned[$path])) return self::releaseDirectory($path);\n        $dir = defined('UNIT_PRIVATE_TEMP') ? UNIT_PRIVATE_TEMP : self::$directory;\n        if ($dir === null || !str_starts_with($path,$dir.'/') || str_contains($path,\"\\0\") ||\n            realpath($path) !== $path || !is_dir($path)) throw new \\Error('Expected a case-local directory');\n        return $quiet ? @rmdir($path) : rmdir($path);\n    }\n\n    public static function image(\\Closure $encoder, \\GdImage $image, string $path, ...$options): bool\n    {\n        self::check($path);\n        return $encoder($image,$path,...$options);\n    }\n\n    public static function pdf(string $operation,string $source,?string $output=null): mixed\n    {\n        self::check($source);\n        if (!is_file($source)) throw new \\Error('Missing PDF fixture');\n        if ($output!==null) self::check($output);\n        $pdf = new \\mikehaertl\\pdftk\\Pdf($source);\n        return match ($operation) {\n            'getData'=>$pdf->getData(),\n            'getDataFields'=>$pdf->getDataFields(),\n            'saveAs'=>$pdf->compress(false)->saveAs($output),\n        };\n    }\n\n    public static function write(string $path, string $data): int|false\n    {\n        self::check($path);\n        return file_put_contents($path,$data);\n    }\n\n    public static function permissions(string $path,int $mode): bool\n    {\n        self::check($path);\n        if (!defined('UNIT_PRIVATE_TEMP') || !is_file($path) || !in_array($mode,[0600,0700],true))\n            throw new \\Error('Expected an isolated fixture');\n        return chmod($path,$mode);\n    }\n\n    public static function copyLocal(string $from, string $to): bool\n    {\n        self::check($to);\n        if (!stream_is_local($from) || str_contains($from,'://') || !is_file($from)) throw new \\Error('Expected a local source');\n        return copy($from,$to);\n    }\n\n    public static function touch(string $path): bool\n    {\n        self::check($path);\n        return touch($path);\n    }\n\n    private static array $links = [];\n\n    public static function readPng(string $path): \\GdImage|false\n    {\n        self::check($path);\n        return imagecreatefrompng($path);\n    }\n\n    public static function renderPage(int $page,string $output,string $input): void\n    {\n        self::check($input);\n        self::check($output);\n        if ($page<1 || $input===$output || str_contains($output,'%') ||\n            file_get_contents($input,false,null,0,5)!=='%PDF-') throw new \\LogicException('Expected local PDF');\n        $process = new \\Symfony\\Component\\Process\\Process(['gs','-q','-dNOPAUSE','-dBATCH','-dSAFER',\n            '-sDEVICE=pnggray','-r72','-dFirstPage='.$page,'-dLastPage='.$page,'-sOutputFile='.$output,$input]);\n        $process->mustRun();\n    }\n\n    public static function linkDirectory(string $target,string $path): bool\n    {\n        self::check($path);\n        if (!defined('UNIT_PRIVATE_TEMP') || dirname($target)!==UNIT_PRIVATE_TEMP ||\n            realpath($target)!==$target || !is_dir($target)) throw new \\LogicException('Expected private link target');\n        if (!symlink($target,$path)) return false;\n        self::$links[$path] = $target;\n        return true;\n    }\n\n    public static function dateDirectory(string $path,int $time): bool\n    {\n        if (defined('UNIT_PRIVATE_TEMP') && dirname($path)===UNIT_PRIVATE_TEMP &&\n            realpath($path)===$path && is_dir($path)) return touch($path,$time);\n        $target = self::$links[$path] ?? null;\n        if (!$target || !is_link($path) || realpath($path)!==$target || !is_dir($target))\n            throw new \\LogicException('Expected owned directory link');\n        return touch($target,$time);\n    }\n\n    public static function remove(string $path, bool $quiet): bool\n    {\n        if ($quiet && isset(self::$issued[$path])) {\n            // @unlink of a missing output returns false. Never unlink an existing entry here.\n            if (@lstat($path)!==false) throw new \\Error('Temporary name already exists');\n            return false;\n        }\n        if (isset(self::$links[$path]) && is_link($path) && realpath(dirname($path))===dirname($path)) {\n            unset(self::$links[$path]);\n            return unlink($path);\n        }\n        self::check($path);\n        return $quiet ? @unlink($path) : unlink($path);\n    }\n}\n\nfunction loadOperation(string $file,bool $base): mixed\n{\n    if (!\\app()->environment('testing')) throw new \\LogicException('Operation fixtures require a testing application');\n    if (!preg_match('~^operations/[a-zA-Z0-9_-]+[.]php$~D',$file)) throw new \\LogicException('Invalid operation name');\n    $path=$base ? base_path('database/'.$file) : database_path($file);\n    if (!is_file($path) || is_link($path) || realpath(dirname($path))!==realpath(database_path('operations')))\n        throw new \\LogicException('Invalid operation path');\n    return (static fn($path)=>require $path)($path);\n}\n\nfunction loadMigration(string $file,bool $base=false): mixed\n{\n    if (!\\app()->environment('testing')) throw new \\LogicException('Migration fixtures require a testing application');\n    $path = $base ? base_path('database/'.$file) : database_path($file);\n    if (!preg_match('~^migrations/(?:tenant/|central/)?[0-9]{4}_[a-zA-Z0-9_]+[.]php$~D',$file) || is_link($path) ||\n        realpath(dirname($path))!==realpath(database_path('migrations')).substr(dirname($file),10)) throw new \\LogicException('Invalid migration path');\n    return require $path;\n}\n\nfunction testDiskPath(string $file): string\n{\n    $root = realpath(storage_path('framework/testing/disks'));\n    $parent = realpath(dirname($file));\n    if (!$root || !$parent || !str_starts_with($parent.'/', $root.'/') ||\n        in_array(basename($file),['.','..'],true) || is_link($file)) throw new \\LogicException('Expected test disk path');\n    return $file;\n}\n\nfunction removeFakeDiskFile(string $file): bool\n{\n    $file = testDiskPath($file);\n    if (!is_file($file) || realpath($file)!==$file || stat($file)['nlink']!==1)\n        throw new \\LogicException('Expected regular file on testing disk');\n    return unlink($file);\n}\n\nfunction removeTestingLink(string $file): bool\n{\n    testDiskPath(dirname($file).'/.guard');\n    if (!is_link($file)) throw new \\LogicException('Expected test symlink');\n    return unlink($file);\n}\n\nfunction decodeBrowserBlob(string $encoded): string\n{\n    $bytes=base64_decode($encoded,true);\n    if ($bytes===false) throw new \\RuntimeException('Invalid recorded browser file');\n    return $bytes;\n}\n\nfunction localSha256(string $path): string|false\n{\n    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \\Error('Expected a local file');\n    return hash_file('sha256',$path);\n}\n\nfunction localFileDigest(string $path): string|false\n{\n    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \\Error('Expected a local file');\n    return md5_file($path);\n}\n\nfunction optionalLocalFile(string $path): string|false\n{\n    if ($path==='' || str_contains($path,'://') || !stream_is_local($path)) throw new \\Error('Expected local path');\n    return is_file($path) ? @file_get_contents($path) : false;\n}\n\nfunction readLocalFile(string $path,int $offset = 0,?int $length = null): string|false\n{\n    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \\Error('Expected a local file');\n    return file_get_contents($path,false,null,$offset,$length);\n}\n\nfunction instanceMatches(mixed $value, mixed $type): bool\n{\n    if (!is_string($type) || (!class_exists($type) && !interface_exists($type))) {\n        throw new \\Error('Expected a known class or interface');\n    }\n    return $value instanceof $type;\n}\n\nfunction localPathState(mixed $path, bool $directory, string $access): array\n{\n    if (!is_string($path) || str_contains($path,'://') || str_contains($path,\"\\0\")) {\n        throw new \\Error('Expected a local path string');\n    }\n    $exists = $directory ? is_dir($path) : file_exists($path);\n    return [$exists, $exists && match ($access) {\n        'read'=>is_readable($path),\n        'write'=>is_writable($path),\n        ''=>true,\n    }];\n}\n\nfunction regexMatches(mixed $value, mixed $pattern): bool\n{\n    if (!is_string($value) || !is_string($pattern)) throw new \\Error('Expected strings for toMatch');\n    $result = preg_match($pattern,$value);\n    if ($result===false) throw new \\Error('Invalid regular expression');\n    return $result===1;\n}\n\nfunction mcpResponse(\\Laravel\\Mcp\\Server\\Testing\\TestResponse $response): object\n{\n    return $response;\n}\n\nfunction textResponse(\\Laravel\\Mcp\\Server\\Testing\\TestResponse|\\Illuminate\\Testing\\TestResponse $response): object\n{\n    return $response;\n}\n\nfunction responseOk(mixed $response): bool\n{\n    if ($response instanceof \\Laravel\\Mcp\\Server\\Testing\\TestResponse) {\n        return $response->assertOk() === $response;\n    }\n    return responseStatus($response) === 200;\n}\n\nfunction mcpList(\\Laravel\\Mcp\\Server\\Testing\\TestListResponse $response): object\n{\n    return $response;\n}\n\nfunction mailable(\\Illuminate\\Mail\\Mailable $mail): \\Illuminate\\Mail\\Mailable\n{\n    return $mail;\n}\n\nfunction httpResponse(\\Illuminate\\Testing\\TestResponse $response): \\Illuminate\\Testing\\TestResponse\n{\n    return $response;\n}\n\nfunction checkedCounter(object $fake, string $hash, \\Closure $read): \\Closure\n{\n    $file = (new \\ReflectionClass($fake))->getFileName();\n    if (!$file || hash_file('sha256',$file)!==$hash) throw new \\Error('Counter source changed');\n    return $read->bindTo($fake,$fake);\n}\n\n// Keep PHP's Unicode, ctype and filter semantics. Invalid input must not\n// become a successful negative assertion.\nfunction formatPredicate(string $method, mixed $value): bool\n{\n    if (in_array($method,['toBeUuid','toBeUlid','toBeIpAddress','toBeMacAddress',\n        'toBeHostname','toBeDomain','toBeBase64','toBeHexadecimal'],true) && !is_string($value)) {\n        throw new \\TypeError(\"$method expects a string\");\n    }\n    $text = (string)$value;\n    return match ($method) {\n        'toBeDigits'=>ctype_digit($text),\n        'toBeAlpha'=>ctype_alpha($text),\n        'toBeAlphaNumeric'=>ctype_alnum($text),\n        'toBeLowercase'=>ctype_lower($text),\n        'toBeUppercase'=>ctype_upper($text),\n        'toBeSnakeCase'=>preg_match('~^[\\p{Ll}_]+$~u',$text)===1,\n        'toBeKebabCase'=>preg_match('~^[\\p{Ll}-]+$~u',$text)===1,\n        'toBeCamelCase'=>preg_match('~^\\p{Ll}[\\p{Ll}\\p{Lu}]+$~u',$text)===1,\n        'toBeStudlyCase'=>preg_match('~^\\p{Lu}+\\p{Ll}[\\p{Ll}\\p{Lu}]+$~u',$text)===1,\n        'toBeUuid'=>preg_match('~^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$~iD',$text)===1,\n        'toBeUlid'=>preg_match('~^[0123456789ABCDEFGHJKMNPQRSTVWXYZ]{26}$~',$text)===1,\n        'toBeEmail'=>(bool)filter_var($text,FILTER_VALIDATE_EMAIL),\n        'toBeUrl'=>(bool)filter_var($text,FILTER_VALIDATE_URL),\n        'toBeIpAddress'=>(bool)filter_var($text,FILTER_VALIDATE_IP),\n        'toBeMacAddress'=>(bool)filter_var($text,FILTER_VALIDATE_MAC),\n        'toBeHostname'=>(bool)filter_var($text,FILTER_VALIDATE_DOMAIN,FILTER_FLAG_HOSTNAME),\n        'toBeDomain'=>str_contains($text,'.') && filter_var($text,FILTER_VALIDATE_DOMAIN,FILTER_FLAG_HOSTNAME)!==false,\n        'toBeSlug'=>!empty(trim((string)preg_replace('~[^0-9A-Za-z]+~','-',$text),'-')),\n        'toBeHexadecimal'=>ctype_xdigit($text),\n        'toBeBase64'=>($bytes = base64_decode($text,true))!==false && base64_encode($bytes)===$text,\n    };\n}\n\nfinal class PredicateMismatch extends \\Exception {}\n\nfunction checkKeyFormat(iterable $values, string $format, \\Closure $check, int $depth = 0): void\n{\n    if ($depth>512) throw new \\RuntimeException('Key nesting exceeds 512 levels');\n    foreach ($values as $key=>$item) {\n        if (is_string($key)) $check(formatPredicate($format,$key));\n        if (is_array($item)) checkKeyFormat($item,$format,$check,$depth+1);\n    }\n}\n\n// Return the number of constraints actually evaluated, including the first\n// failure on a negated compound check. Rust makes the pass/fail decision.\nfunction valuePredicate(string $method, mixed $value, mixed ...$args): array\n{\n    $assert = \\PHPUnit\\Framework\\Assert::class;\n    if ($method==='toContainOnlyInstancesOf' && !is_iterable($value)) throw new \\TypeError('Expected iterable');\n    if ($method==='toHaveSameSize' && !is_countable($value) && !is_iterable($value)) throw new \\TypeError('Expected countable or iterable');\n    if (($method==='toHaveLength' && $value instanceof \\Generator) ||\n        ($method==='toHaveSameSize' && ($value instanceof \\Generator || $args[0] instanceof \\Generator))) {\n        throw new \\TypeError('Cannot count generators');\n    }\n    $count = 0;\n    $check = static function (bool $ok, int $weight = 1) use (&$count): void {\n        $count += $weight;\n        if (!$ok) throw new PredicateMismatch();\n    };\n    $evaluate = static function (\\PHPUnit\\Framework\\Constraint\\Constraint $constraint, mixed $actual) use ($check): void {\n        $check($constraint->evaluate($actual,'',true),count($constraint));\n    };\n    try {\n        switch ($method) {\n            case 'toHaveSnakeCaseKeys':\n            case 'toHaveKebabCaseKeys':\n            case 'toHaveCamelCaseKeys':\n            case 'toHaveStudlyCaseKeys':\n                checkKeyFormat($value,'toBe'.substr($method,6,-4),$check);\n                break;\n            case 'toBeList': $evaluate(new \\PHPUnit\\Framework\\Constraint\\IsList(),$value); break;\n            case 'toBeCallable': $check(is_callable($value)); break;\n            case 'toBeResource': $check(is_resource($value)); break;\n            case 'toBeInfinite': $evaluate($assert::isInfinite(),$value); break;\n            case 'toBeNan': $evaluate($assert::isNan(),$value); break;\n            case 'toBeJson':\n                $check(is_string($value));\n                $evaluate($assert::isJson(),$value);\n                break;\n            case 'toBeBetween':\n                foreach ($args as $bound) {\n                    if (!is_int($bound) && !is_float($bound) && !$bound instanceof \\DateTimeInterface) {\n                        throw new \\TypeError('Expected numeric or date bounds');\n                    }\n                }\n                $evaluate($assert::greaterThanOrEqual($args[0]),$value);\n                $evaluate($assert::lessThanOrEqual($args[1]),$value);\n                break;\n            case 'toHaveLength':\n                if (!is_int($args[0])) throw new \\TypeError('Expected integer length');\n                if (is_string($value)) $check($args[0]===mb_strlen($value));\n                elseif (is_iterable($value)) $evaluate(new \\PHPUnit\\Framework\\Constraint\\Count($args[0]),$value);\n                elseif (is_object($value)) $evaluate(new \\PHPUnit\\Framework\\Constraint\\Count($args[0]),method_exists($value,'toArray') ? $value->toArray() : (array)$value);\n                else throw new \\BadMethodCallException('Expected a string, iterable or object');\n                break;\n            case 'toHaveSameSize': $evaluate(new \\PHPUnit\\Framework\\Constraint\\SameSize($args[0]),$value); break;\n            case 'toContainOnlyInstancesOf': $evaluate(\\PHPUnit\\Framework\\Constraint\\TraversableContainsOnly::forClassOrInterface($args[0]),$value); break;\n            case 'toMatchConstraint': $evaluate($args[0],$value); break;\n            case 'toContainEqual':\n                if (!is_iterable($value)) throw new \\TypeError('Expected iterable');\n                foreach ($args as $item) $evaluate(new \\PHPUnit\\Framework\\Constraint\\TraversableContainsEqual($item),$value);\n                break;\n            case 'toHaveProperty':\n            case 'toHaveProperties':\n            case 'toMatchObject':\n                if ($method==='toHaveProperty') {\n                    $properties = [0=>$args[0]];\n                } elseif ($method==='toMatchObject') {\n                    if (!is_object($args[0]) && !is_array($args[0])) throw new \\TypeError('Expected object or array');\n                    $properties = (array)$args[0];\n                } else {\n                    if (!is_iterable($args[0])) throw new \\TypeError('Expected iterable');\n                    $properties = $args[0];\n                }\n                foreach ($properties as $key=>$expected) {\n                    $compare = $method==='toMatchObject' || !is_int($key);\n                    $name = $compare ? $key : $expected;\n                    if ($method!=='toMatchObject') $check(is_object($value));\n                    $check(property_exists($value,$name));\n                    if ($compare) $evaluate($assert::equalTo($expected),$value->$name);\n                    elseif ($method==='toHaveProperty' && count($args)===2) $evaluate($assert::equalTo($args[1]),$value->$name);\n                }\n                break;\n            default: throw new \\LogicException('Unknown expectation');\n        }\n        $matched = true;\n    } catch (PredicateMismatch) {\n        $matched = false;\n    }\n    return [$matched,$count];\n}\n\nfunction responseStatus(mixed $response): int\n{\n    if (!$response instanceof \\Illuminate\\Testing\\TestResponse) throw new \\RuntimeException('Expected a Laravel test response');\n    return $response->getStatusCode();\n}\n\nfunction responseJson(mixed $response, ?string $key): mixed\n{\n    responseStatus($response);\n    return $response->json($key);\n}\n\n// Compare in bounded chunks so a failed candidate never copies the entire fixture.\nfunction periodicString(string $value): ?string\n{\n    $size = strlen($value);\n    foreach ([0,512] as $start) {\n        $probe = substr($value,$start,1040);\n        $width = strpos($probe,substr($probe,0,16),1);\n        if ($width===false) continue;\n        $block = substr($probe,0,$width);\n        $chunk = str_repeat($block,intdiv(65536,$width));\n        for ($offset=$start;$offset<$size;$offset+=strlen($chunk)) {\n            $length = min(strlen($chunk),$size-$offset);\n            if (substr_compare($value,$chunk,$offset,$length)!==0) continue 2;\n        }\n        return \"p$size:\".bin2hex(substr($value,0,$start)).':'.bin2hex($block).' ';\n    }\n    return null;\n}\n\nfunction token(array $words, int &$index, int $depth = 0): mixed\n{\n    if ($depth > 64 || !isset($words[$index])) throw new \\RuntimeException('Invalid input');\n    $word = $words[$index++];\n    $data = substr($word,1);\n    if ($word[0] === 'u') {\n        if (!preg_match('/^[!-~]{1,512}$/D',$data)) throw new \\RuntimeException('Invalid printable string');\n        return $data;\n    }\n    if ($word[0] === 'b') {\n        if (!preg_match('/^([a-f0-9]{2})([0-9]{4,8})$/D',$data,$run) || $run[2]<1024 || $run[2]>16777216) {\n            throw new \\RuntimeException('Invalid byte run');\n        }\n        return str_repeat(hex2bin($run[1]),(int)$run[2]);\n    }\n    if ($word[0] === 'p') {\n        if (!preg_match('/^([0-9]{5,8}):([a-f0-9]{0,1024}):([a-f0-9]{2,2048})$/D',$data,$m) ||\n            $m[1]<65536 || $m[1]>33554432 || strlen($m[2])%2 || strlen($m[3])%2) {\n            throw new \\RuntimeException('Invalid periodic string');\n        }\n        $head = hex2bin($m[2]);\n        $block = hex2bin($m[3]);\n        return $head.str_pad('',(int)$m[1]-strlen($head),$block);\n    }\n    if ($word[0] === 'a') {\n        $items = [];\n        for ($i=0; $i<(int)$data; ++$i) {\n            $key = token($words,$index,$depth+1);\n            $items[$key] = token($words,$index,$depth+1);\n        }\n        return $items;\n    }\n    return match ($word[0]) {\n        'c'=>callback((int)$data),\n        'r'=>FixtureStreams::get((int)$data),\n        'o'=>FixtureEnvironment::resolve(Registry::$objects[(int)$data] ?? throw new \\RuntimeException('Unknown handle')),\n        'n'=>null, 't'=>true, 'f'=>false, 'i'=>(int)$data,\n        'd'=>unpack('E',hex2bin($data))[1], 's'=>hex2bin($data),\n        default=>throw new \\RuntimeException('Unknown type'),\n    };\n}\n\nfunction encode(mixed $value, int $depth = 0): string\n{\n    if ($depth > 64) throw new \\RuntimeException('Nested result');\n    if (is_string($value) && strlen($value)<=512 && preg_match('/^[!-~]+$/D',$value)) {\n        return 'u'.$value.' ';\n    }\n    if (is_string($value) && ($size=strlen($value))>=1024 && $size<=16777216 && strspn($value,$value[0])===$size) {\n        return 'b'.bin2hex($value[0]).$size.' ';\n    }\n    if (is_string($value) && strlen($value)>=65536 && strlen($value)<=33554432) {\n        $compact = periodicString($value);\n        if ($compact!==null) return $compact;\n    }\n    if (is_resource($value)) {\n        return 'r'.get_resource_id(FixtureStreams::check($value)).' ';\n    }\n    if (is_object($value)) {\n        $id = spl_object_id($value);\n        Registry::$objects[$id] = $value;\n        return \"o$id \";\n    }\n    if (is_array($value)) {\n        $out = 'a'.count($value).' ';\n        foreach ($value as $key=>$v) $out .= encode($key,$depth+1).encode($v,$depth+1);\n        return $out;\n    }\n    return match (true) {\n        $value === null=>'n ', $value === true=>'t ', $value === false=>'f ',\n        is_int($value)=>\"i$value \", is_float($value)=>'d'.bin2hex(pack('E',$value)).' ',\n        is_string($value)=>'s'.bin2hex($value).' ',\n        default=>throw new \\RuntimeException('Unsupported service result'),\n    };\n}\n\n// Pull one entry at a time so the loop body runs before the next yield.\n// A pair preserves duplicate keys and distinguishes null elements from exhaustion.\nfunction iteration(\\Traversable $source): \\Closure\n{\n    $pairs = (static function () use ($source) {\n        foreach ($source as $key=>$value) yield [$key,$value];\n    })();\n    return static function () use ($pairs): ?array {\n        static $started = false;\n        if ($started) $pairs->next();\n        $started = true;\n        return $pairs->current();\n    };\n}\n\nfunction reply(string $data): void\n{\n    $data .= \"\\n\";\n    for ($i = 0; $i < strlen($data); $i += $written) {\n        $written = fwrite(Registry::$output,substr($data,$i));\n        if (!$written) throw new \\Error('Rust client disconnected');\n    }\n}\n\n// Service callbacks may themselves call another service before returning.\nfunction callback(int $id): \\Closure\n{\n    return static function (...$arguments) use ($id) {\n        $borrowed=[];\n        try {\n            foreach ($arguments as $argument) {\n                if (is_resource($argument) && ($key=FixtureStreams::borrow($argument))!==null) $borrowed[]=$key;\n            }\n            $request = \"? $id \";\n            foreach ($arguments as $argument) $request .= encode($argument);\n            reply($request);\n            while (($line = fgets(Registry::$input)) !== false) {\n                if (str_starts_with($line,'! ')) {\n                    $words = explode(' ',trim($line));\n                    $i = 1;\n                    $exception = token($words,$i);\n                    if (!$exception instanceof \\Exception || $i !== count($words)) throw new \\Error('Invalid callback exception');\n                    throw $exception;\n                }\n                if (str_starts_with($line,'= ')) {\n                    $words = explode(' ',trim($line));\n                    $i = 1;\n                    return token($words,$i);\n                }\n                dispatch($line);\n            }\n            throw new \\Error('Rust callback disconnected');\n        } finally {\n            foreach ($borrowed as $key) FixtureStreams::release($key);\n        }\n    };\n}\n\nfunction dispatch(string $line): void\n{\n    $words = explode(' ',trim($line));\n    $args = [];\n    $index = 1;\n    while ($index < count($words)) $args[] = token($words,$index);\n    try {\n        Registry::$browserSync?->beforeService();\n        $result = invokeService((int)$words[0],$args);\n        Registry::$browserSync?->afterService($result);\n    } catch (\\Exception|\\ValueError|\\UnhandledMatchError|\\TypeError $e) {\n        // Only application TypeErrors belong to the test. A bad transport\n        // argument in the generated binding must still fail the run.\n        if ($e instanceof \\TypeError && in_array($e->getFile(),[__DIR__.'/strict.php',__DIR__.'/bindings.php'],true)) throw $e;\n        if ($e->getFile() === __FILE__ || $e instanceof \\PHPUnit\\Framework\\AssertionFailedError) throw $e;\n        reply(\"! \".encode([$e::class,...array_values(class_parents($e)),...array_values(class_implements($e))]).encode($e->getMessage()).encode($e));\n        return;\n    }\n    reply(encode($result));\n}\n\n// Keep superglobal snapshots inside the worker. Only opaque handles cross the bridge.\nfinal class FixtureEnvironment\n{\n    private static ?\\WeakMap $options=null;\n\n    public static function option(string $name,string $setting): mixed\n    {\n        $value=\\env($name,\\config($setting));\n        if (empty($value)) return $value;\n        $key=new \\stdClass;\n        self::$options ??= new \\WeakMap;\n        self::$options[$key]=$value;\n        return $key;\n    }\n\n    public static function resolve(object $key): mixed\n    {\n        return self::$options[$key] ?? $key;\n    }\n\n    private static ?object $application = null;\n\n    // Change only the container label on an already booted testing app.\n    // Never switch configuration, connections or the process environment.\n    public static function applicationLabel(string $label): void\n    {\n        $app = \\app();\n        if (!defined('UNIT_PRIVATE_TEMP') || !in_array($label,['testing','staging','production'],true) ||\n            (self::$application===null ? $app['env']!=='testing' : self::$application!==$app)) {\n            throw new \\LogicException('Expected an isolated testing application');\n        }\n        self::$application = $app;\n        $app['env'] = $label;\n    }\n\n    private static ?\\WeakMap $snapshots = null;\n    private static array $original = [];\n    private static array $executables = [];\n    private static int $handlers = 0;\n    private static ?string $timezone = null;\n    private static ?string $numericLocale = null;\n\n    public static function timezone(string $zone): bool\n    {\n        if (!defined('UNIT_PRIVATE_TEMP')) throw new \\LogicException('Expected an isolated timezone');\n        self::$timezone ??= date_default_timezone_get();\n        return date_default_timezone_set($zone);\n    }\n\n    public static function numericLocale(string ...$names): string|false\n    {\n        if (!defined('UNIT_PRIVATE_TEMP')) throw new \\LogicException('Expected an isolated locale');\n        if (self::$numericLocale===null) {\n            $saved = setlocale(LC_NUMERIC,'0');\n            if ($saved===false) throw new \\LogicException('Missing numeric locale');\n            self::$numericLocale = $saved;\n        }\n        return setlocale(LC_NUMERIC,...$names);\n    }\n\n    public static function trap(\\Closure $handler,int $levels=E_DEPRECATED): void\n    {\n        set_error_handler($handler,$levels);\n        ++self::$handlers;\n    }\n\n    public static function restoreHandler(): bool\n    {\n        if (!self::$handlers) throw new \\LogicException('Unpaired error handler');\n        --self::$handlers;\n        return restore_error_handler();\n    }\n\n    public static function executable(string $path): bool\n    {\n        TemporaryFiles::check($path);\n        $source = readLocalFile($path);\n        // Only a fixture printing a literal, optionally failing. No substitution or external commands.\n        if (!preg_match(\"~\\\\A#!/bin/sh\\\\n(?:echo|printf) '[^'\\\\r\\\\n]*'(?: >&2)?(?:; exit [01])?\\\\n\\\\z~D\",$source)) {\n            throw new \\LogicException('Expected a local output fixture');\n        }\n        self::$executables[$path] = $source;\n        return chmod($path,0755);\n    }\n\n    public static function probe(array $command): \\Symfony\\Component\\Process\\Process\n    {\n        if (!defined('UNIT_PRIVATE_TEMP') || !array_is_list($command) || count($command)<3 ||\n            $command[0]!=='/usr/bin/env' || $command[1]!=='-i' || end($command)!=='/usr/bin/env')\n            throw new \\LogicException('Expected an empty starting environment');\n        foreach (array_slice($command,2,-1) as $entry) {\n            if (!is_string($entry) || !preg_match('/^[A-Z][A-Z_0-9]*=[^\\x00\\r\\n]*$/D',$entry) ||\n                !in_array(explode('=',$entry,2)[0],['HOME','USER','PATH','TEST_PROBE',\n                    'ANTHROPIC_AUTH_TOKEN','ANTHROPIC_API_KEY','CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC',\n                    'CLAUDE_CODE_MAX_RETRIES','CLAUDE_CONFIG_DIR','DISABLE_AUTOUPDATER','DISABLE_ERROR_REPORTING',\n                    'DISABLE_TELEMETRY'],true))\n                throw new \\LogicException('Invalid environment fixture');\n        }\n        return new \\Symfony\\Component\\Process\\Process($command);\n    }\n\n    public static function process(array $command): \\Symfony\\Component\\Process\\Process\n    {\n        if (!preg_match('/^[a-zA-Z0-9_-]+$/D',$command[0]) || !isset(Registry::$environment['PATH'])) {\n            throw new \\LogicException('Expected an isolated executable search path');\n        }\n        $path = getenv('PATH').'/'.$command[0];\n        TemporaryFiles::check($path);\n        if (file_exists($path) && (self::$executables[$path] ?? null)!==readLocalFile($path)) {\n            throw new \\LogicException('Unregistered fixture executable');\n        }\n        $command[0] = $path;\n        return new \\Symfony\\Component\\Process\\Process($command);\n    }\n\n    public static function key(string $name): string\n    {\n        if (!preg_match('/^[A-Z][A-Z0-9_]*$/D',$name) || preg_match('/TOKEN|SECRET|PASSWORD|PRIVATE|CREDENTIAL|KEY/',$name)) {\n            throw new \\LogicException('Expected a test variable');\n        }\n        return $name;\n    }\n\n    // Keep host values inside the adapter. A test can temporarily install a\n    // literal fake, then restore the original without exporting it to Rust.\n    public static function reserve(string $name): false\n    {\n        if (!array_key_exists($name,Registry::$environment)) Registry::$environment[$name]=getenv($name,true);\n        return false;\n    }\n\n    public static function read(string $name): string|false\n    {\n        return getenv(self::key($name));\n    }\n\n    public static function put(string $setting): bool\n    {\n        if (array_key_exists($setting,Registry::$environment) &&\n            (preg_match('/^[A-Z0-9_]+_TEST_SECRET$/D',$setting) || in_array($setting,['CODEX_HOME','ALL_PROXY'],true))) {\n            $saved=Registry::$environment[$setting];\n            return putenv($saved===false ? $setting : $setting.'='.$saved);\n        }\n        $name = self::key(explode('=',$setting,2)[0]);\n        if ($name==='PATH' && !isset(Registry::$environment[$name])) {\n            TemporaryFiles::check(substr($setting,5).'/.check');\n        }\n        return setTestEnvironment($setting);\n    }\n\n    public static function snapshot(string $name): object\n    {\n        $handle = new \\stdClass;\n        self::$snapshots ??= new \\WeakMap;\n        self::$snapshots[$handle] = [$name,$GLOBALS[$name]];\n        return $handle;\n    }\n\n    public static function restore(string $name, object $snapshot): void\n    {\n        if ((self::$snapshots[$snapshot][0] ?? null)!==$name) throw new \\LogicException('Mismatched environment snapshot');\n        $GLOBALS[$name] = self::$snapshots[$snapshot][1];\n    }\n\n    // A literal fixture may simulate a credential. Never expose the previous\n    // value to Rust or change the process environment.\n    public static function literalFixture(string $bag, string $name, ?string $value): void\n    {\n        if (!preg_match('/^[A-Z][A-Z0-9_]*$/D',$name)) throw new \\LogicException('Invalid fixture name');\n        if (!in_array($bag,['_ENV','_SERVER'],true)) throw new \\LogicException('Invalid fixture bag');\n        self::$original[$bag] ??= $GLOBALS[$bag];\n        if ($value===null) unset($GLOBALS[$bag][$name]);\n        else $GLOBALS[$bag][$name] = $value;\n    }\n\n    public static function set(string $bag, string $key, string|int|null $value): void\n    {\n        self::$original[$bag] ??= $GLOBALS[$bag];\n        self::key($key);\n        if ($value===null) unset($GLOBALS[$bag][$key]);\n        else $GLOBALS[$bag][$key] = $value;\n    }\n\n    public static function clear(): void\n    {\n        if (self::$application!==null) {\n            self::$application['env'] = 'testing';\n            self::$application = null;\n        }\n        if (self::$timezone!==null) date_default_timezone_set(self::$timezone);\n        if (self::$numericLocale!==null) setlocale(LC_NUMERIC,self::$numericLocale);\n        self::$timezone = self::$numericLocale = null;\n        while (self::$handlers) self::restoreHandler();\n        foreach (self::$original as $name=>$values) $GLOBALS[$name] = $values;\n        self::$options = self::$snapshots = null;\n        self::$original = self::$executables = [];\n    }\n}\n\n// A reused worker must restore even a variable explicitly removed by a test.\nfunction setTestEnvironment(string $setting): bool\n{\n    $name = explode('=', $setting, 2)[0];\n    Registry::$environment[$name] ??= getenv($name, true);\n    return putenv($setting);\n}\n\nfunction runSession(array $streams, mixed $context, bool $octane): void\n{\n    [Registry::$input, Registry::$output] = $streams;\n    Registry::$context = $context;\n    try {\n        while (($line = fgets(Registry::$input)) !== false) {\n            if ($octane && $line === \"finish\\n\") break;\n            dispatch($line);\n        }\n        if ($octane && $line === false) throw new \\Error('Incomplete Octane task');\n        foreach (Registry::$queryCounts as $counter) {\n            if ($counter->expected !== $counter->actual) {\n                throw new \\RuntimeException(\"Expected {$counter->expected} database queries, observed {$counter->actual}\");\n            }\n        }\n        if (class_exists(\\Mockery::class,false)) {\n            if (getenv('UNIT_REPORT_MOCKERY')==='1' && ($container = \\Mockery::getContainer())) {\n                fwrite(STDERR,'Mockery expectations: '.$container->mockery_getExpectationCount().PHP_EOL);\n            }\n            \\Mockery::close();\n        }\n    } finally {\n        foreach (Registry::$environment as $name=>$value) {\n            putenv($value===false ? $name : \"$name=$value\");\n        }\n        if (class_exists(ManualFactories::class,false)) ManualFactories::rollback();\n        FixtureEnvironment::clear();\n        Registry::$environment = [];\n        Registry::$queryCounts = [];\n        Registry::$testGlobals = [];\n        Registry::$browserSync = null;\n        Registry::$objects = [];\n        Registry::$context = null;\n        Registry::$input = Registry::$output = null;\n        FixtureCertificates::clear();\n        FixtureJobs::$originals=[];\n        if (class_exists(BrowserPage::class,false)) BrowserPage::closeAll();\n        FixtureStreams::clear();\n        TemporaryFiles::clear();\n        FixtureBuffer::finish();\n    }\n}\n\nif (!isset($octaneStream)) {\n    $root = getenv('UNIT_CASE_TEMP');\n    if ($root && $root===sys_get_temp_dir() && preg_match('/^unit-[0-9]+-[0-9]+$/D',basename($root)) &&\n        realpath($root)===$root && !is_link($root)) define('UNIT_PRIVATE_TEMP',$root);\n    runSession([STDIN,STDOUT],require $argv[1],false);\n} elseif (!isset($reuseSession)) {\n    // Older launchers run the adapter as part of the first include.\n    runSession($octaneStream,$octaneContext,true);\n}\n\nfunction fixtureRow(string $class, string $method, string $hash, string $key, int $size): array\n{\n    if (!str_starts_with($class,'Tests\\\\Support\\\\Payloads\\\\')) throw new \\LogicException('Expected an indexed fixture');\n    $provider = new \\ReflectionMethod($class,$method);\n    $file = $provider->getFileName();\n    if (!$file || !$provider->isPublic() || !$provider->isStatic() || $provider->getNumberOfParameters() ||\n        $provider->getDeclaringClass()->getName()!==$class || hash_file('sha256',$file)!==$hash)\n        throw new \\LogicException('Fixture provider changed after discovery');\n    $rows = $provider->invoke(null);\n    $row = $rows[$key] ?? null;\n    if (!is_array($row) || !array_is_list($row) || count($row)!==$size)\n        throw new \\LogicException('Unexpected fixture row shape');\n    return $row;\n}\n\nfunction verifiedFake(object $object, string $class, string $hash): object\n{\n    $file = (new \\ReflectionClass($object))->getFileName();\n    if ($object::class!==$class || !$file || hash_file('sha256',$file)!==$hash)\n        throw new \\LogicException('Unexpected test double or changed assertion source');\n    return $object;\n}\n\nfunction fakeField(object $object, string $field): mixed\n{\n    $property = new \\ReflectionProperty($object,$field);\n    if ($property->isStatic() || $property->getDeclaringClass()->getName()!==$object::class)\n        throw new \\LogicException('Expected an instance field on the test double');\n    return $property->getValue($object);\n}\n\nfunction recordHistory(\\Closure $append): callable\n{\n    $entries = new class($append) extends \\ArrayObject {\n        public function __construct(private \\Closure $append) { parent::__construct(); }\n        public function offsetSet(mixed $key, mixed $value): void\n        {\n            if ($key!==null) throw new \\LogicException('Expected an appended transaction');\n            ($this->append)($value);\n        }\n    };\n    return \\GuzzleHttp\\Middleware::history($entries);\n}\n\nfunction pdfToolStatus(string $tool): int\n{\n    $path = getenv('PATH');\n    if ($path===false) throw new \\Error('Missing PATH for the PDF tool probe');\n    foreach (explode(PATH_SEPARATOR,$path) as $dir) {\n        $binary = ($dir==='' ? '.' : $dir).'/'.$tool;\n        if (is_file($binary) && is_executable($binary)) return 0;\n    }\n    return 1;\n}\n\nfunction boundApplicationCall(string $scope,object $subject,string $method,array $args): mixed\n{\n    if (!$subject instanceof $scope || !str_starts_with($scope,'App\\\\') ||\n        preg_match('/^(assert|expect|mock|should|__|test)/i',$method))\n        throw new \\LogicException('Expected an application operation');\n    $ref=new \\ReflectionMethod($scope,$method);\n    if ($ref->isStatic() || !str_starts_with($ref->getDeclaringClass()->getName(),'App\\\\'))\n        throw new \\LogicException('Expected an application instance method');\n    return \\Closure::bind(fn()=>$this->{$method}(...$args),$subject,$scope)();\n}\n\nfunction applicationPredicate(object $service, string $method): \\Closure\n{\n    $ref = new \\ReflectionMethod($service,$method);\n    if (!$ref->isPublic() || $ref->isStatic() || (string)$ref->getReturnType()!=='bool' ||\n        !str_starts_with($ref->getDeclaringClass()->getName(),'App\\\\'))\n        throw new \\Error('Expected an application predicate');\n    return $ref->getClosure($service);\n}\n\nfunction makeFormRequest(string $class,string $uri,string $method): \\Illuminate\\Foundation\\Http\\FormRequest\n{\n    if (!is_subclass_of($class,\\Illuminate\\Foundation\\Http\\FormRequest::class))\n        throw new \\LogicException('Expected an application form request');\n    return $class::create($uri,$method);\n}\n\nfunction fixtureStaticMethod(object|string $target,string $method): \\Closure\n{\n    $class=new \\ReflectionClass($target);\n    $ref=$class->getMethod($method);\n    if (!$ref->isPublic() || !$ref->isStatic() ||\n        !($class->isAnonymous() || str_starts_with($class->getName(),'Database\\\\Seeders\\\\')))\n        throw new \\LogicException('Expected a static fixture method');\n    return $ref->getClosure();\n}\n\nfunction applicationGuard(object $service, string $method,string $returnType='void'): \\Closure\n{\n    $ref = new \\ReflectionMethod($service,$method);\n    if (!$ref->isPublic() || $ref->isStatic() || (string)$ref->getReturnType()!==$returnType ||\n        !str_starts_with($ref->getDeclaringClass()->getName(),'App\\\\'))\n        throw new \\Error('Expected an application precondition');\n    return $ref->getClosure($service);\n}\n\nfunction localImagePath(string $path): string\n{\n    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \\Error('Expected a local image');\n    return $path;\n}\n\nfunction applicationFunction(string $name, string $hash,string $scope=''): \\Closure\n{\n    if ($scope!=='' && function_exists($scope.'\\\\'.$name)) throw new \\LogicException('Shadowed application function');\n    $function = new \\ReflectionFunction($name);\n    $path = $function->getFileName();\n    if (!$path || hash_file('sha256',$path)!==$hash) throw new \\LogicException('Application function changed: '.$name);\n    return $function->getClosure();\n}\n\nfunction stringOffset(mixed $key): string\n{\n    if (!is_string($key) || !is_string(array_key_first([$key=>true])))\n        throw new \\Error('Expected a non-integer string key for unset');\n    return $key;\n}\n\nfunction fakeMethod(object $object, string $method): \\Closure\n{\n    $ref = new \\ReflectionMethod($object,$method);\n    if ($ref->isStatic() || $ref->getDeclaringClass()->getName()!==$object::class)\n        throw new \\LogicException('Expected an instance method on the test double');\n    return $ref->getClosure($object);\n}\n\n// Read data from application resources without executing the PHP file.\nfunction literalResourceDefaults(string $relative): array\n{\n    if (!preg_match('~^[A-Za-z0-9_-]+/[A-Za-z0-9_-]+\\.defaults\\.php$~D',$relative))\n        throw new \\LogicException('Expected resource defaults');\n    $root = realpath(\\resource_path());\n    if (!$root || realpath($root.'/'.$relative)!==$root.'/'.$relative)\n        throw new \\LogicException('Expected local resource');\n    $parser = (new \\PhpParser\\ParserFactory)->createForNewestSupportedVersion();\n    $body = $parser->parse(readLocalFile($root.'/'.$relative));\n    if (($body[0] ?? null) instanceof \\PhpParser\\Node\\Stmt\\Declare_ && !$body[0]->stmts &&\n        count($body[0]->declares)===1 && (string)$body[0]->declares[0]->key==='strict_types') array_shift($body);\n    if (count($body)!==1 || !$body[0] instanceof \\PhpParser\\Node\\Stmt\\Return_ ||\n        !$body[0]->expr instanceof \\PhpParser\\Node\\Expr\\Array_) throw new \\LogicException('Expected literal defaults');\n    $result = [];\n    foreach ($body[0]->expr->items as $item) {\n        if (!$item || $item->byRef || $item->unpack || !$item->key instanceof \\PhpParser\\Node\\Scalar\\String_ ||\n            !$item->value instanceof \\PhpParser\\Node\\Scalar\\String_) throw new \\LogicException('Expected string defaults');\n        $result[$item->key->value] = $item->value->value;\n    }\n    return $result;\n}\n\n// Read a frozen count map as data only. Do not execute a PHP include.\nfunction literalBaseline(string $path): array\n{\n    $root = realpath(\\base_path('tests/Support/Arch/Baselines'));\n    $file = realpath($path);\n    if (!$root || !$file || !str_starts_with($file,$root.'/') || !str_ends_with($file,'.php'))\n        throw new \\LogicException('Expected a local test baseline');\n    $parser = (new \\PhpParser\\ParserFactory)->createForNewestSupportedVersion();\n    $body = $parser->parse(readLocalFile($file));\n    if (count($body)!==1 || !$body[0] instanceof \\PhpParser\\Node\\Stmt\\Return_ ||\n        !$body[0]->expr instanceof \\PhpParser\\Node\\Expr\\Array_)\n        throw new \\LogicException('Expected a literal return array');\n    $result = [];\n    foreach ($body[0]->expr->items as $item) {\n        if (!$item || $item->byRef || $item->unpack || !$item->key instanceof \\PhpParser\\Node\\Scalar\\String_ ||\n            !$item->value instanceof \\PhpParser\\Node\\Scalar\\Int_)\n            throw new \\LogicException('Expected literal baseline counts');\n        $result[$item->key->value] = $item->value->value;\n    }\n    return $result;\n}\n\nfunction readLocalLines(string $path,int $flags = 0): array|false\n{\n    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path) ||\n        ($flags & ~(FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES))) throw new \\Error('Expected local text file');\n    return file($path,$flags);\n}\n\nfunction schemaClass(mixed $class): string\n{\n    if (is_object($class)) $class = $class::class;\n    if (!is_string($class) || !is_subclass_of($class,\\LaravelJsonApi\\Contracts\\Schema\\Schema::class))\n        throw new \\Error('Expected a JSON:API schema class');\n    return $class;\n}\n\n// Read symbols and references from the application at execution time.\n// This uses the underlying architecture parser, never the Pest plugin.\nfunction applicationDependencies(string $class): array\n{\n    if (!preg_match('/^App(?:\\\\\\\\[A-Za-z_][A-Za-z_0-9]*)+$/D',$class))\n        throw new \\RuntimeException('Expected application class');\n    return architectureFacts([[$class],[],false,null,['toUse'],false]);\n}\n\nfunction architectureFacts(array $filters,array ...$extra): array\n{\n    [$targets,$ignore,$classes,$parent,$methods,$enums] = $filters;\n    $ignore=array_merge($ignore,...$extra);\n    $uses = in_array('toUse',$methods,true);\n    $interfaces = in_array('toImplement',$methods,true);\n    $methodNames = in_array('toHaveMethod',$methods,true);\n    if ($uses) \\PHPUnit\\Architecture\\Services\\ServiceContainer::init();\n    $root = realpath(\\app_path());\n    if (!$root) throw new \\RuntimeException('Application directory not found');\n    $rows = [];\n    foreach ($targets as $target) {\n        $path = $root.'/'.str_replace('\\\\','/',substr($target,4));\n        if (is_dir($path)) {\n            $files = new \\RecursiveIteratorIterator(new \\RecursiveDirectoryIterator($path,\\FilesystemIterator::SKIP_DOTS));\n        } elseif (is_file($path.'.php')) {\n            $files = [new \\SplFileInfo($path.'.php')];\n        } else throw new \\RuntimeException(\"Missing architecture target $target\");\n        foreach ($files as $file) {\n            if (!$file->isFile() || $file->isLink() || $file->getExtension()!=='php') continue;\n            $name = 'App\\\\'.str_replace('/','\\\\',substr($file->getPathname(),strlen($root)+1,-4));\n            foreach ($ignore as $prefix) if (str_starts_with($name,$prefix)) continue 2;\n            $reflection = new \\ReflectionClass($name);\n            if ($reflection->getName()!==$name || realpath($reflection->getFileName())!==$file->getRealPath())\n                throw new \\RuntimeException(\"Architecture symbol does not match $name\");\n            $class = !$reflection->isTrait() && !$reflection->isInterface() && !$reflection->isEnum();\n            if (($enums && !$reflection->isEnum()) || ($classes && !$class) || ($parent && !$reflection->isSubclassOf($parent))) continue;\n            $dependencies = [];\n            if ($uses) {\n                $description = \\PHPUnit\\Architecture\\Elements\\ObjectDescription::make($file->getPathname());\n                if (!$description || $description->name!==$name) throw new \\RuntimeException(\"Cannot inspect $name\");\n                $dependencies = array_values(array_unique(iterator_to_array($description->uses)));\n            }\n            $traits=[];\n            if (in_array('toUseTrait',$methods,true)) {\n                for ($type=$reflection;$type;$type=$type->getParentClass()) {\n                    foreach ($type->getTraits() as $trait) {\n                        $traits[]=$trait->getName();\n                        array_push($traits,...$trait->getTraitNames());\n                    }\n                }\n            }\n            $rows[] = [$name,$class,$reflection->isEnum(),$interfaces ? $reflection->getInterfaceNames() : [],\n                $methodNames ? array_map(static fn($m)=>strtolower($m->name),$reflection->getMethods()) : [],$dependencies,$traits,\n                in_array('toExtend',$methods,true) ? [$name,...array_values(class_parents($name)),...$reflection->getInterfaceNames()] : []];\n        }\n    }\n    return $rows;\n}\n\n// Return the projected facts for each rule. Keep comparisons and\n// assertion failures in Rust, including namespace dependency checks.\nfunction presetFacts(array $rules): array\n{\n    $root = realpath(\\app_path());\n    if (!$root || !is_dir($root)) throw new \\LogicException('Expected application root');\n    \\PHPUnit\\Architecture\\Services\\ServiceContainer::init();\n    $groups = [];\n    foreach ($rules as $id=>[$scope,$ignore,$classes,$op,$expected,$negative]) {\n        $groups[$id] = [$op,$expected,$negative,[]];\n    }\n    $matches = static function(string $name,array $prefixes): bool {\n        foreach ($prefixes as $prefix) {\n            if ($prefix===$name || str_starts_with($name,$prefix.'\\\\')) return true;\n        }\n        return false;\n    };\n    $files = new \\RecursiveIteratorIterator(new \\RecursiveDirectoryIterator($root,\\FilesystemIterator::SKIP_DOTS));\n    $seen = 0;\n    foreach ($files as $file) {\n        if (!$file->isFile() || $file->isLink() || $file->getExtension()!=='php') continue;\n        $path = $file->getPathname();\n        $name = 'App\\\\'.str_replace('/','\\\\',substr($path,strlen($root)+1,-4));\n        $applicable = [];\n        foreach ($rules as $id=>[$scope,$ignore]) {\n            if ($matches($name,$scope) && !$matches($name,$ignore)) $applicable[] = $id;\n        }\n        if (!$applicable) continue;\n        $description = \\PHPUnit\\Architecture\\Elements\\ObjectDescription::make($path);\n        if (!$description) continue;\n        $name = $description->name;\n        $ref = $description->reflectionClass ?? null;\n        $class = $ref && !$ref->isTrait() && !$ref->isEnum() && !$ref->isInterface();\n        $uses = null;\n        ++$seen;\n        foreach ($applicable as $id) {\n            [$scope,$ignore,$classes,$op] = $rules[$id];\n            if (!$matches($name,$scope) || $matches($name,$ignore) || ($classes && !$class)) continue;\n            if ($op==='toUse') {\n                if ($uses===null) {\n                    $uses = iterator_to_array($description->uses);\n                    $finder = new \\PhpParser\\NodeFinder;\n                    foreach ($finder->find($description->stmts,static fn($node)=>in_array($node->getType(),\n                        ['Expr_Clone','Expr_Empty','Expr_Eval','Expr_Exit','Expr_Isset','Expr_Print'],true)) as $node) {\n                        $uses[] = $node instanceof \\PhpParser\\Node\\Expr\\Exit_ ?\n                            ($node->getAttribute('kind')===\\PhpParser\\Node\\Expr\\Exit_::KIND_DIE ? 'die':'exit') :\n                            strtolower(substr($node->getType(),5));\n                    }\n                    $uses = array_values(array_unique($uses));\n                }\n                $result = $uses;\n            } elseif (!$ref) continue;\n            else $result = match ($op) {\n                'toBeTraits'=>$ref->isTrait(),\n                'toBeEnums'=>$ref->isEnum(),\n                'toBeClasses'=>$class,\n                'toHaveSuffix'=>$name,\n                'toImplement'=>$ref->getInterfaceNames(),\n                'toExtend'=>array_values(class_parents($name)),\n                'toHaveMethod'=>array_map(static fn($m)=>$m->name,$ref->getMethods()),\n                'toHaveAttribute'=>array_map(static fn($a)=>$a->getName(),$ref->getAttributes()),\n                'toHavePublicMethodsBesides'=>declaredPublicMethods($ref),\n                default=>throw new \\LogicException('Unknown preset operation'),\n            };\n            $groups[$id][3][$name] = $result;\n        }\n    }\n    if (!$seen) throw new \\LogicException('Empty application source tree');\n    return $groups;\n}\n\nfunction declaredPublicMethods(\\ReflectionClass $ref): array\n{\n    $names = [];\n    foreach ($ref->getTraits() as $trait) {\n        foreach ($trait->getMethods(\\ReflectionMethod::IS_PUBLIC) as $method) $names[$method->name] = true;\n    }\n    $out = [];\n    foreach ($ref->getMethods(\\ReflectionMethod::IS_PUBLIC) as $method) {\n        if ($method->getDeclaringClass()->name===$ref->name && !isset($names[$method->name])) $out[] = $method->name;\n    }\n    return $out;\n}\n")?;
    Application::browser(dir, browser.fixture_directory()?)
}

#[allow(unused_imports)]
use super::*;
pub(super) async fn pest_1_frontend_model(browser: TestApp) -> Result<()> {
    let _ = &browser;
    let mut app = services(&browser)?;
    let _checks = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let _setup_checks = _checks.get();
    let page = browser.visit_frontend("/api/auth/csrf").await;
    let _pest_desktop = browser.pest_desktop(&page).await?;
    let _local_3 = Array(vec![(Int(0), text("reports"))]);
    let _local_4 = text("owner@example.test");
    mod browser_roles { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/browser_roles.rs")); }
    let _result_0 = app.call(0, vec![_local_3.clone(), text("exports")])?;
    let role_email = _local_4.clone();
    let role_modules = _result_0;
    let _result_1 = app.call(1, vec![role_modules.clone()])?;
    let (email, modules) = role_inputs(&role_email, _result_1)?;
    let module_refs: Vec<&str> = modules.iter().map(String::as_str).collect();
    browser_roles::sign_in(&browser, &page, "browsingAsCompanyUser", email, &module_refs).await.expect("browser role sign-in");
    let _result_2 = app.call(2, vec![text("browsingAsCompanyUser"), role_email, role_modules])?;
    let _result_3 = app.call(3, vec![_result_2.clone()])?;
    let _result_4 = app.call(4, vec![_result_3])?;
    let actual_0 = _result_4;
    _checks.set(_checks.get() + 1);
    assert!(actual_0.check("toBe", &text("owner@example.test"))?, "toBe at PHP line 7");
    let _result_5 = app.call(5, vec![_result_2.clone()])?;
    browser.goto_frontend(&page, "/api/auth/csrf").await;
    if _checks.get() == _setup_checks { return Err("test body executed no checks".into()); }
    if std::env::var_os("UNIT_REPORT_CHECKS").is_some() { eprintln!("case_0: {} checks", _checks.get()); }
    app.finish()
}
}
