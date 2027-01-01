// Data-only transport for standalone Rust tests of trusted PHP application services.
pub use std::io::{BufRead, BufReader, Write};
pub use std::process::{Child, Command, Stdio};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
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
pub use Value::*;

pub type ConnectionFailures = std::sync::Arc<std::sync::Mutex<Vec<Option<Vec<u8>>>>>;

thread_local! {
    /// The connections of the application in Rust that the test's Http::fake() failed in this case, each with what it
    /// said of it. The application may ask on any thread.
    pub static CONNECTION_FAILURES: std::cell::RefCell<ConnectionFailures> = std::cell::RefCell::default();
}

pub fn connection_failures() -> ConnectionFailures {
    CONNECTION_FAILURES.with_borrow(Clone::clone)
}

/// The text of an error of the application in Rust with the reason that the test gave to the failed connection, in the
/// place of the one that laravel-rust's fake has for all of them.
fn connection_failure(text: &[u8]) -> Result<Option<Vec<u8>>> {
    const FAKED: &[u8] = b"the connection failed (faked)";
    let Some(at) = text.windows(FAKED.len()).position(|part| part == FAKED) else {
        return Ok(None);
    };
    let failures = connection_failures();
    let failures = failures
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if failures
        .iter()
        .any(|reason| Some(reason) != failures.first())
    {
        return Err("needs PHP (which of the failed connections an error is of)".into());
    }
    let reason = failures.first().and_then(|reason| reason.as_ref());
    Ok(reason.map(|reason| [&text[..at], reason.as_slice(), &text[at + FAKED.len()..]].concat()))
}

pub fn text(s: &str) -> Value {
    Text(s.as_bytes().to_vec())
}

/// PHP's `(string)` of a float: the `precision` ini (14 significant digits, `%.14G`), as
/// `1.5`, `1`, `0.3`, `1.0E-5`, `1.0E+20`, `-0`.
pub fn php_float(number: f64) -> String {
    if number.is_nan() {
        return "NAN".into();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "INF".into()
        } else {
            "-INF".into()
        };
    }
    if number == 0.0 {
        return if number.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let formatted = format!("{number:.13e}");
    let (mantissa, exponent) = formatted.split_once('e').unwrap_or((&formatted, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    if !(-4..14).contains(&exponent) {
        let rest = if digits.len() > 1 { &digits[1..] } else { "0" };
        let sign_e = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{}.{rest}E{sign_e}{}", &digits[..1], exponent.abs());
    }
    if exponent < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-exponent - 1) as usize));
    }
    let whole = exponent as usize + 1;
    if digits.len() <= whole {
        format!("{sign}{digits}{}", "0".repeat(whole - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..whole], &digits[whole..])
    }
}

/// `Foo::class`: PHP resolves the name without loading the class.
pub fn class_name(name: &str) -> Value {
    text(name)
}

/// `(static fn(TYPE $v) => $v)(ARGUMENT)`: how a translation checks a parameter's type.
/// The type and the code of the argument.
pub fn typed_parameter(code: &str) -> Option<(&str, &str)> {
    let (ty, rest) = code
        .strip_prefix("(static fn(")?
        .split_once(" $v) => $v)(")?;
    Some((ty, rest.strip_suffix(')')?))
}

/// What a parameter of this type receives for a value whose own type the declaration names,
/// with no class to check and nothing to coerce: the same value. An integer for a float
/// widens, as in strict mode. None leaves the check to PHP.
pub fn typed_value(ty: &str, value: &Value) -> Option<Value> {
    let (nullable, ty) = match ty.strip_prefix('?') {
        Some(rest) => (true, rest),
        None => (false, ty),
    };
    if ty.is_empty() || !ty.bytes().all(|b| b == b'|' || b.is_ascii_alphabetic()) {
        return None;
    }
    let has = |name: &str| ty.split('|').any(|part| part.eq_ignore_ascii_case(name));
    let fits = match value {
        Null => nullable || has("null") || has("mixed"),
        Bool(b) => has("bool") || has("mixed") || has(if *b { "true" } else { "false" }),
        Int(_) => has("int") || has("mixed"),
        Float(_) => has("float") || has("mixed"),
        Text(_) => has("string") || has("mixed"),
        Array(_) => has("array") || has("iterable") || has("mixed"),
        Object(_) => has("object") || has("mixed"),
        Callback(_) | Stream(_) => false,
    };
    if fits {
        return Some(value.clone());
    }
    match value {
        // Exact up to 2^53, where PHP and Rust round alike anyway.
        Int(i) if has("float") && i.unsigned_abs() <= 1 << 53 => Some(Float(*i as f64)),
        _ => None,
    }
}

/// `Name::CONSTANT` or an enum case: the same value for the whole process.
pub fn class_constant(code: &str) -> bool {
    let identifier = |s: &str| {
        let mut bytes = s.bytes();
        bytes
            .next()
            .is_some_and(|b| b == b'_' || b.is_ascii_alphabetic() || b >= 0x80)
            && bytes.all(|b| b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80)
    };
    let Some((class, name)) = code.split_once("::") else {
        return false;
    };
    let class = class.strip_prefix('\\').unwrap_or(class);
    class.split('\\').all(identifier)
        && identifier(name)
        && !name.eq_ignore_ascii_case("class")
        && !["self", "static", "parent"]
            .iter()
            .any(|special| class.eq_ignore_ascii_case(special))
}

/// The longest text that travels as its repeated part: a wrong size in a frame must not take all the memory.
const MOST_REPEATED: usize = 256 << 20;

// Large fixtures often consist of repeated HTML or a short binary header
// followed by padding. A candidate is only valid if every byte matches.
pub fn periodic(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    if !(65_536..=MOST_REPEATED).contains(&bytes.len()) {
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

pub fn write_hex(bytes: &[u8], out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.reserve(bytes.len() * 2 + 1);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
}

pub fn read_hex(data: &str) -> Result<Vec<u8>> {
    if !data.len().is_multiple_of(2) {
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

pub fn expand_periodic(data: &str) -> Result<Value> {
    let (size, rest) = data.split_once(':').ok_or("missing size")?;
    let (head, period) = rest.split_once(':').ok_or("missing period")?;
    let len = size.parse::<usize>()?;
    if !(65_536..=MOST_REPEATED).contains(&len)
        || size.len() > 9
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
    pub fn numeric(&self) -> bool {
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

    /// Whether a PHP object, stream or Rust callback is part of the value. Their handles
    /// only hold for one case.
    pub fn has_handles(&self) -> bool {
        match self {
            Callback(_) | Object(_) | Stream(_) => true,
            Array(entries) => entries
                .iter()
                .any(|(key, value)| key.has_handles() || value.has_handles()),
            _ => false,
        }
    }

    /// Whether it is this object, or an array that has it.
    pub fn has_object(&self, object: &Value) -> bool {
        match self {
            Object(_) => self == object,
            Array(entries) => entries.iter().any(|(_, value)| value.has_object(object)),
            _ => false,
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Null | Bool(false) | Int(0) => false,
            Float(f) => *f != 0.0,
            Text(t) => !t.is_empty() && t != b"0",
            Array(a) => !a.is_empty(),
            _ => true,
        }
    }

    pub fn map_values(self, mut f: impl FnMut(Value) -> Result<Value>) -> Result<Self> {
        let Array(entries) = self else {
            return Err("array_map needs an array".into());
        };
        let mut output = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            output.push((key, f(value)?));
        }
        Ok(Array(output))
    }

    pub fn concat_bytes(self) -> Result<Vec<u8>> {
        match self {
            Text(bytes) => Ok(bytes),
            Int(n) => Ok(n.to_string().into_bytes()),
            Float(n) => Ok(php_float(n).into_bytes()),
            Bool(true) => Ok(vec![b'1']),
            Bool(false) | Null => Ok(Vec::new()),
            _ => Err("unsupported concatenation operand".into()),
        }
    }

    pub fn binary(self, op: &str, rhs: Value) -> Result<Value> {
        Ok(match (op, self, rhs) {
            ("concat", left, right) => {
                let mut a = left.concat_bytes()?;
                a.extend(right.concat_bytes()?);
                Text(a)
            }
            ("plus", Int(a), Int(b)) => Int(a.checked_add(b).ok_or("integer overflow")?),
            ("minus", Int(a), Int(b)) => Int(a.checked_sub(b).ok_or("integer overflow")?),
            // PHP keeps the left value of a repeated key.
            ("plus", Array(mut left), Array(right)) => {
                for (key, item) in right {
                    if !left.iter().any(|(found, _)| *found == key) {
                        left.push((key, item));
                    }
                }
                Array(left)
            }
            ("plus", a, b) => Float(a.number()? + b.number()?),
            ("minus", a, b) => Float(a.number()? - b.number()?),
            ("same", a, b) => Bool(a == b),
            ("different", a, b) => Bool(a != b),
            _ => return Err("unsupported binary operands".into()),
        })
    }

    // Numeric strings, objects and other coercible offsets need PHP semantics.
    // PHP stores these offsets as they are. Numeric strings, floats and booleans become other keys.
    pub fn plain_offset(&self) -> bool {
        matches!(self, Int(_))
            || matches!(self, Text(bytes) if bytes.strip_prefix(b"-").unwrap_or(bytes)
            .iter().any(|byte| !byte.is_ascii_digit()))
    }

    pub fn plain_entry(&self, key: &Value) -> Option<&Value> {
        if let Array(items) = self {
            return items.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v);
        }
        None
    }

    // Read an array that stays in its Rust local. None means that PHP has to decide.
    pub fn peek(&self, op: &str, keys: &[Value]) -> Option<Value> {
        let mut value = self;
        for key in keys {
            if !key.plain_offset() {
                return None;
            }
            match value {
                Array(_) => value = value.plain_entry(key).unwrap_or(&Null),
                Null => {}
                _ => return None,
            }
        }
        match (op, value) {
            ("lookup", Null) if !matches!(self, Array(_) | Null) => None,
            ("lookup", _) => Some(value.clone()),
            ("isset", _) => Some(Bool(*value != Null)),
            ("count", Array(items)) if value.is_list() => Some(Int(items.len() as i64)),
            _ => None,
        }
    }

    pub fn nested_isset(&self, outer: &Value, inner: &Value) -> Option<bool> {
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
    pub fn set_path(&mut self, keys: &[Value], value: &Value, coalesce: bool) -> bool {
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

    // Keys as PHP stores them: integers and non-numeric strings, each once.
    fn plain_keys(&self) -> bool {
        let Array(items) = self else { return false };
        let mut seen = std::collections::HashSet::new();
        items.iter().all(|(key, _)| {
            key.plain_offset()
                && seen.insert(match key {
                    Int(i) => (true, i.to_le_bytes().to_vec()),
                    Text(bytes) => (false, bytes.clone()),
                    _ => return false,
                })
        })
    }

    // PHP 8's == for the pairs whose answer does not depend on numeric strings or floats.
    fn loose_equals(&self, other: &Value) -> Option<bool> {
        // Bytes that a numeric string can hold: a string with any other byte is not numeric.
        let words = |bytes: &[u8]| {
            bytes.iter().any(|b| !matches!(b, b'0'..=b'9' | b'.' | b'+' | b'-' | b'e' | b'E' | b' ' | b'\t'..=b'\r'))
        };
        match (self, other) {
            (Bool(b), other @ (Null | Bool(_) | Int(_) | Text(_) | Array(_)))
            | (other @ (Null | Int(_) | Text(_) | Array(_)), Bool(b)) => Some(*b == other.truthy()),
            (Text(a), Text(b)) if words(a) || words(b) => Some(a == b),
            (Int(a), Int(b)) => Some(a == b),
            (Int(_), Text(text)) | (Text(text), Int(_)) if words(text) => Some(false),
            (Null, Null) => Some(true),
            (Null, Text(text)) | (Text(text), Null) => Some(text.is_empty()),
            (Null, Int(n)) | (Int(n), Null) => Some(*n == 0),
            (Null, Array(items)) | (Array(items), Null) => Some(items.is_empty()),
            (Array(_), Int(_) | Text(_)) | (Int(_) | Text(_), Array(_)) => Some(false),
            _ => None,
        }
    }

    // [...$a, $b]: s spreads its operand, v appends it.
    fn spread(kinds: &str, args: &[Value]) -> Option<Value> {
        if kinds.len() != args.len() {
            return None;
        }
        let mut out: Vec<(Value, Value)> = Vec::new();
        let mut next = 0;
        for (kind, arg) in kinds.bytes().zip(args) {
            if kind == b'v' {
                out.push((Int(next), arg.clone()));
                next += 1;
                continue;
            }
            // A Traversable or a coercible key goes to PHP.
            if !arg.plain_keys() {
                return None;
            }
            let Array(items) = arg else { return None };
            for (key, item) in items {
                if let Int(_) = key {
                    out.push((Int(next), item.clone()));
                    next += 1;
                } else if let Some(slot) = out.iter_mut().find(|(k, _)| k == key) {
                    slot.1 = item.clone();
                } else {
                    out.push((key.clone(), item.clone()));
                }
            }
        }
        Some(Array(out))
    }

    pub fn is_list(&self) -> bool {
        matches!(self, Array(items) if items.iter().enumerate().all(|(i, (k, _))| *k == Int(i as i64)))
    }

    pub fn push_item(&mut self, item: Value) -> Result<()> {
        let Array(items) = self else {
            return Err("expected list for append".into());
        };
        items.push((Int(items.len() as i64), item));
        Ok(())
    }

    pub fn put(&mut self, key: Value, value: Value) -> Result<()> {
        let Array(items) = self else {
            return Err(format!("expected array for keyed write, not {self:?}").into());
        };
        if let Some((_, current)) = items.iter_mut().find(|(k, _)| k == &key) {
            *current = value;
        } else {
            items.push((key, value));
        }
        Ok(())
    }
    #[track_caller]
    pub fn get(&self, key: &Value) -> Result<Value> {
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

    pub fn encode(&self, out: &mut String) {
        // Writing to a String cannot fail.
        use std::fmt::Write as _;
        match self {
            Callback(id) => {
                let _ = write!(out, "c{id} ");
            }
            Stream(id) => {
                let _ = write!(out, "r{id} ");
            }
            Object(id) => {
                let _ = write!(out, "o{id} ");
            }
            Null => out.push_str("n "),
            Bool(b) => out.push_str(if *b { "t " } else { "f " }),
            Int(i) => {
                let _ = write!(out, "i{i} ");
            }
            Float(v) => {
                let _ = write!(out, "d{:016x} ", v.to_bits());
            }
            Text(bytes) => {
                // Small printable tokens cannot contain protocol delimiters.
                let token =
                    (1..=512).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_graphic);
                if let Some(Ok(raw)) = token.then(|| std::str::from_utf8(bytes)) {
                    out.push('u');
                    out.push_str(raw);
                    out.push(' ');
                    return;
                }
                // Stream fixtures often consist of repeated chunks. Check every
                // byte before using the bounded run token, including binary NULs.
                if (1024..=MOST_REPEATED).contains(&bytes.len()) {
                    let block = [bytes[0]; 1024];
                    if bytes.chunks(1024).all(|part| part == &block[..part.len()]) {
                        let _ = write!(out, "b{:02x}{} ", bytes[0], bytes.len());
                        return;
                    }
                }
                if let Some((head, block)) = periodic(bytes) {
                    let _ = write!(out, "p{}:", bytes.len());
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
                let _ = write!(out, "a{} ", entries.len());
                for (key, value) in entries {
                    key.encode(out);
                    value.encode(out);
                }
            }
        }
    }

    pub fn decode<'a>(tokens: &mut impl Iterator<Item = &'a str>, depth: usize) -> Result<Self> {
        if depth > 64 {
            return Err("nested response".into());
        }
        let word = tokens.next().ok_or("incomplete response")?;
        if word.is_empty() || !word.is_ascii() {
            return Err(format!(
                "invalid encoding near {:?}",
                word.chars().take(40).collect::<String>()
            )
            .into());
        }
        let (tag, data) = word.split_at(1);
        Ok(match tag {
            "r" => Stream(data.parse()?),
            "o" => Object(data.parse()?),
            "h" => {
                let id = data.parse()?;
                Response::remember(id, Self::decode(tokens, depth + 1)?)?;
                Object(id)
            }
            "k" => {
                let id = data.parse()?;
                let mut next = || Self::decode(tokens, depth + 1);
                let token = SourceToken {
                    id: next()?,
                    text: next()?,
                    line: next()?,
                    pos: next()?,
                    ignorable: next()?,
                };
                SOURCE_TOKENS.with_borrow_mut(|all| all.insert(id, token));
                Object(id)
            }
            "n" if data.is_empty() => Null,
            "t" if data.is_empty() => Bool(true),
            "f" if data.is_empty() => Bool(false),
            "i" => Int(data.parse()?),
            "d" => Float(f64::from_bits(u64::from_str_radix(data, 16)?)),
            "b" if data.len() >= 3 => {
                let (hex, size) = data.split_at(2);
                let len = size.parse::<usize>()?;
                if !(1024..=MOST_REPEATED).contains(&len) {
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
            _ => {
                return Err(format!(
                    "bad response type {:?}",
                    word.chars().take(40).collect::<String>()
                )
                .into());
            }
        })
    }

    pub fn has_key(&self, key: &[u8]) -> bool {
        self.at_key(key).is_some()
    }

    /// What `Arr::get()` finds: the entry of that key, or the one that its parts lead to.
    pub fn at_key(&self, key: &[u8]) -> Option<&Self> {
        fn lookup<'a>(value: &'a Value, segment: &[u8]) -> Option<&'a Value> {
            let Array(entries) = value else { return None };
            entries.iter().find_map(|(key, item)| match key {
                Text(name) if name == segment => Some(item),
                Int(index) if index.to_string().as_bytes() == segment => Some(item),
                _ => None,
            })
        }
        // Literal keys win over nested paths, including validation errors.
        lookup(self, key).or_else(|| key.split(|byte| *byte == b'.').try_fold(self, lookup))
    }

    pub fn number(&self) -> Result<f64> {
        match self {
            Float(n) => Ok(*n),
            Int(n) if n.unsigned_abs() <= (1 << 53) => Ok(*n as f64),
            _ => Err("expected a number exactly representable as f64".into()),
        }
    }

    pub fn check(&self, method: &str, want: &Value) -> Result<bool> {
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
            ("toContain", Text(s), Text(t)) => {
                let holds = |s: &[u8]| s.windows(t.len()).any(|w| w == t);
                t.is_empty() || holds(s) || connection_failure(s)?.is_some_and(|s| holds(&s))
            }
            // PHPUnit throws, so `not` fails as well.
            ("toStartWith" | "toEndWith", Text(_), Text(t)) if t.is_empty() => {
                return Err(format!("{method} needs a text that is not empty").into());
            }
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

/// What a test can assert on a response without asking PHP again.
#[allow(dead_code)]
pub struct Response {
    pub status: i64,
    pub headers: Vec<(Vec<u8>, Vec<u8>)>,
    // None for a streamed or binary response.
    pub body: Option<Vec<u8>>,
    pub json: std::cell::OnceCell<Option<Value>>,
}

impl Response {
    pub fn remember(id: u64, parts: Value) -> Result<()> {
        let Array(parts) = parts else {
            return Err("invalid response".into());
        };
        let mut parts = parts.into_iter().map(|(_, part)| part);
        let (Some(Int(status)), Some(Array(headers)), Some(body)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return Err("invalid response".into());
        };
        let mut lines = Vec::with_capacity(headers.len());
        for (name, value) in headers {
            lines.push((name.concat_bytes()?, value.concat_bytes()?));
        }
        let body = if let Text(bytes) = body {
            Some(bytes)
        } else {
            None
        };
        let response = Self {
            status,
            headers: lines,
            body,
            json: Default::default(),
        };
        RESPONSES.with_borrow_mut(|all| all.insert(id, std::rc::Rc::new(response)));
        Ok(())
    }
}

/// A PhpToken. Tests that read source code ask for these many times.
pub struct SourceToken {
    pub id: Value,
    pub text: Value,
    pub line: Value,
    pub pos: Value,
    pub ignorable: Value,
}

impl SourceToken {
    // None when PHP must answer: another object, or an argument PHP would reject.
    pub fn read(op: &str, args: &[Value]) -> Option<Value> {
        let Some(Object(object)) = args.first() else {
            return None;
        };
        SOURCE_TOKENS.with_borrow(|all| {
            let token = all.get(object)?;
            match (op, &args[1..]) {
                ("token_id", []) => Some(token.id.clone()),
                ("token_text", []) => Some(token.text.clone()),
                ("token_line", []) => Some(token.line.clone()),
                ("token_pos", []) => Some(token.pos.clone()),
                ("token_ignorable", []) => Some(token.ignorable.clone()),
                ("token_is", [kind]) => token.is(kind).map(Bool),
                _ => None,
            }
        })
    }

    pub fn is(&self, kind: &Value) -> Option<bool> {
        match kind {
            Int(_) => Some(self.id == *kind),
            Text(_) => Some(self.text == *kind),
            Array(kinds) => {
                for (_, kind) in kinds {
                    if !matches!(kind, Int(_) | Text(_)) {
                        return None;
                    }
                    if self.is(kind)? {
                        return Some(true);
                    }
                }
                Some(false)
            }
            _ => None,
        }
    }
}

pub struct ServiceException {
    // None for the teardown request, which has no generated binding.
    pub binding: Option<usize>,
    pub code: Option<&'static str>,
    pub classes: Value,
    pub message: Value,
    pub exception: Value,
}

// The part of a string that trim(), ltrim() or rtrim() keeps.
fn trim_bytes<'a>(op: &str, value: &'a [u8], set: &[u8]) -> &'a [u8] {
    let mut start = 0;
    let mut end = value.len();
    if op != "rtrim" {
        while start < end && set.contains(&value[start]) {
            start += 1;
        }
    }
    if op != "ltrim" {
        while end > start && set.contains(&value[end - 1]) {
            end -= 1;
        }
    }
    &value[start..end]
}

fn list_pair(first: Value, second: Value) -> Value {
    Array(vec![(Int(0), first), (Int(1), second)])
}

// Name the PHP that threw, so that a failure reads without the generated files.
pub fn located(
    mut error: Box<dyn std::error::Error>,
    id: usize,
    code: &'static str,
) -> Box<dyn std::error::Error> {
    let code = code.split('\0').next().unwrap_or(code);
    if let Some(service) = error
        .downcast_mut::<ServiceException>()
        .filter(|service| service.binding == Some(id))
    {
        service.code = Some(code);
    }
    error
}

// --- Steps of a translated test --------------------------------------------

// The id of a snippet: its file in the batch, and a hash of the code and its
// argument names. `cargo laravel-test suite` computes the same one.
#[allow(dead_code)]
pub const fn php_id(scope: usize, strict: bool, code: &str) -> usize {
    let bytes = code.as_bytes();
    let mut hash: u64 = if strict {
        0x9ae1_6a3b_2f90_404f
    } else {
        0xcbf2_9ce4_8422_2325
    };
    let mut i = 0;
    while i < bytes.len() {
        hash = (hash ^ bytes[i] as u64).wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    (scope << 48) | (hash & 0xffff_ffff_ffff) as usize
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        text(value)
    }
}
impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Bool(value)
    }
}
impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Int(value)
    }
}
impl From<&Value> for Value {
    fn from(value: &Value) -> Self {
        value.clone()
    }
}

/// `php!(app, "$user->update($data)", user, data = array!["name" => "X"])`
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php {
    ($app:expr, $code:literal; $args:expr) => {{
        let id = php_id(PHP_FILE, false, $code);
        $app.php(id, $code, $args)
    }};
    ($app:expr, $code:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $app.php_ref(php_id(PHP_FILE, false, concat!($code $(, "\0", stringify!($name))*)), concat!($code $(, "\0", stringify!($name))*), &[$(php_ref!($name $(= $value)?)),*])
    };
}
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_strict {
    ($app:expr, $code:literal; $args:expr) => {{
        let id = php_id(PHP_FILE, true, $code);
        $app.php(id, $code, $args)
    }};
    ($app:expr, $code:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $app.php_ref(php_id(PHP_FILE, true, concat!($code $(, "\0", stringify!($name))*)), concat!($code $(, "\0", stringify!($name))*), &[$(php_ref!($name $(= $value)?)),*])
    };
}
/// Like php!, but Rust answers when it can do `$op` with these arguments itself.
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! scalar {
    ($app:expr, $op:literal, $code:literal; $args:expr) => {{
        let id = php_id(PHP_FILE, false, $code);
        $app.php_scalar($op, id, $code, $args)
    }};
    ($app:expr, $op:literal, $code:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $app.php_scalar_ref($op, php_id(PHP_FILE, false, concat!($code $(, "\0", stringify!($name))*)), concat!($code $(, "\0", stringify!($name))*), &[$(php_ref!($name $(= $value)?)),*])
    };
}
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! scalar_strict {
    ($app:expr, $op:literal, $code:literal; $args:expr) => {{
        let id = php_id(PHP_FILE, true, $code);
        $app.php_scalar($op, id, $code, $args)
    }};
    ($app:expr, $op:literal, $code:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $app.php_scalar_ref($op, php_id(PHP_FILE, true, concat!($code $(, "\0", stringify!($name))*)), concat!($code $(, "\0", stringify!($name))*), &[$(php_ref!($name $(= $value)?)),*])
    };
}
// An argument of the macros above, by reference: a slice of them type-checks and compiles to
// less than a vec! of clones at each of the many steps of a batch.
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_ref {
    ($name:ident) => {
        &$name
    };
    ($name:ident = $value:expr) => {
        &Value::from($value)
    };
}
/// A PHP string with values in place of each {}: text!(app, "/users/{}", &id)?
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! text {
    ($app:expr, $format:literal $(, $value:expr)* $(,)?) => {{
        let values = vec![$(Value::from($value)),*];
        $app.format_text($format, values)
    }};
}
/// An enum of the application, with PHP's case names:
/// `php_enum! { pub enum Status: &'static str = App::Enums::Status { ACTIVE = "active" } }`
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_enum {
    (pub enum $name:ident = $($part:ident)::+ { $($case:ident),* $(,)? }) => {
        php_enum! { pub enum $name { $($case),* } }
        php_enum! { @class $name $($part)::+ }
    };
    (pub enum $name:ident: $type:ty = $($part:ident)::+ { $($case:ident = $value:expr),* $(,)? }) => {
        php_enum! { pub enum $name: $type { $($case = $value),* } }
        php_enum! { @class $name $($part)::+ }
    };
    // The case itself, which PHP has as an object.
    (@class $name:ident $($part:ident)::+) => {
        impl From<$name> for $crate::Constant {
            fn from(case: $name) -> Self {
                $crate::Constant { class: stringify!($($part)::+), name: case.name() }
            }
        }
        impl From<$name> for $crate::Php {
            fn from(case: $name) -> Self {
                $crate::Constant::from(case).into()
            }
        }
        impl From<$name> for $crate::Value {
            #[track_caller]
            fn from(case: $name) -> Self {
                $crate::Constant::from(case).into()
            }
        }
        impl $crate::Subject for $name {
            fn as_php(&self) -> $crate::Php {
                (*self).into()
            }
        }
    };
    (pub enum $name:ident { $($case:ident),* $(,)? }) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($case),* }
        impl $name {
            pub const CASES: &'static [Self] = &[$(Self::$case),*];
            pub fn name(self) -> &'static str {
                match self { $(Self::$case => stringify!($case)),* }
            }
        }
    };
    (pub enum $name:ident: $type:ty { $($case:ident = $value:expr),* $(,)? }) => {
        php_enum! { pub enum $name { $($case),* } }
        impl $name {
            pub fn value(self) -> $type {
                match self { $(Self::$case => $value),* }
            }
        }
    };
}
// The suite build reads these: imports and functions of the generated PHP.
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_use {
    ($($name:tt)*) => {};
}
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_items {
    ($code:literal) => {};
}
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! php_items_strict {
    ($code:literal) => {};
}
/// A PHP array with keys.
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! array {
    ($($key:expr => $value:expr),* $(,)?) => {
        Array(vec![$((Value::from($key), Value::from($value))),*])
    };
}
// Keep the iterator and its closure in the runtime. Expanding them in every
// list gives rustc a different closure to check and compile at each call.
pub fn make_list(values: Vec<Value>) -> Value {
    Array(
        values
            .into_iter()
            .enumerate()
            .map(|(i, v)| (Int(i as i64), v))
            .collect(),
    )
}

/// A PHP list.
#[allow(unused_macros)]
#[cfg_attr(unit_runtime, macro_export)]
macro_rules! list {
    ($($value:expr),* $(,)?) => {
        $crate::make_list(vec![$(Value::from($value)),*])
    };
}

// Keep the full PHP values for exception matching and callbacks, but never
// dump the exception message or object into libtest and batch diagnostics.
impl std::fmt::Debug for ServiceException {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, out)
    }
}

// Keep the native matcher's line and optional description without printing
// arbitrary exception messages.
fn native_assertion_detail(message: &Value) -> Option<String> {
    let Text(bytes) = message else { return None };
    let detail = std::str::from_utf8(bytes).ok()?.lines().next()?;
    let (matcher, rest) = detail.split_once(" at PHP line ")?;
    let name = matcher.strip_prefix("not ").unwrap_or(matcher);
    let line = rest.split_whitespace().next()?;
    (name.starts_with("to")
        && name.bytes().all(|c| c.is_ascii_alphanumeric())
        && line.bytes().all(|c| c.is_ascii_digit()))
    .then(|| format!(" - {detail}"))
}

impl std::fmt::Display for ServiceException {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.binding {
            Some(_) if self.code.is_some() => write!(
                out,
                "ServiceException at `{}`",
                self.code.unwrap_or_default()
            )?,
            Some(id) => write!(out, "ServiceException at PHP binding {id}")?,
            None if cfg!(rust_backend) => write!(out, "The test threw")?,
            None => write!(out, "ServiceException at PHP teardown")?,
        }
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
            if bytes == b"PHPUnit\\Framework\\ExpectationFailedException" {
                write!(
                    out,
                    "{}",
                    native_assertion_detail(&self.message).unwrap_or_default()
                )?;
            }
            write!(out, " ({})", String::from_utf8_lossy(bytes))?;
        }
        let says = SAYS_MESSAGES.get() || cfg!(rust_data);
        if let Some(message) = first_line(&self.message).filter(|_| says) {
            write!(out, ": {message}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ServiceException {}

impl ServiceException {
    fn class_place(&self, class: &str) -> Option<usize> {
        let Array(classes) = &self.classes else {
            return None;
        };
        classes
            .iter()
            .position(|(_, name)| matches!(name, Text(name) if name == class.as_bytes()))
    }

    fn is_of_class(&self, class: &str) -> bool {
        self.class_place(class).is_some()
    }

    /// Whether PHPUnit compares this exception with the class that the test expects, as
    /// `ExceptionExpectation::shouldBeVerifiedFor()` says. One of PHPUnit, such as a failed
    /// assertion or a skip, only answers to a class of PHPUnit.
    fn answers_to_class(&self, expected: &Value) -> bool {
        // The class comes first, then its parents from the nearest one, then its interfaces.
        let Some(own) = self.class_place("PHPUnit\\Framework\\Exception") else {
            return true;
        };
        let Text(expected) = expected else {
            return true;
        };
        let expected = String::from_utf8_lossy(expected);
        match self.class_place(&expected) {
            Some(at) => at <= own,
            None => expected.starts_with("PHPUnit\\Framework\\"),
        }
    }
}

// Only the developer's suite report opts into application data. Display and Debug
// are also used by libtest and by the standalone batch driver.
pub fn suite_failure(error: &(dyn std::error::Error + 'static)) -> String {
    let summary = error.to_string();
    let Some(service) = error.downcast_ref::<ServiceException>() else {
        return summary;
    };
    // The message of an assertion is the test's own, and what it compared follows it.
    match &service.message {
        Text(message) if service.is_of_class("PHPUnit\\Framework\\AssertionFailedError") => {
            let message: String = String::from_utf8_lossy(message)
                .chars()
                .filter(|c| *c == '\n' || !c.is_control())
                .take(2000)
                .collect();
            return format!("{summary}: {}", message.trim());
        }
        _ => {}
    }
    match first_line(&service.message) {
        Some(short) => format!("{summary}: {short}"),
        None => summary,
    }
}

thread_local! {
    // Whether an exception of PHP says its message: in a browser case that serves the project's own application, as
    // `suite` does, and not in a program that says nothing of the application's data.
    pub static SAYS_MESSAGES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn first_line(message: &Value) -> Option<String> {
    let Text(bytes) = message else {
        return None;
    };
    let message = String::from_utf8_lossy(bytes);
    let line = message
        .split(['\r', '\n', '\u{85}', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .find(|s| !s.is_empty())?;
    let mut chars = line.chars().filter(|c| !c.is_control());
    let mut short: String = chars.by_ref().take(300).collect();
    if chars.next().is_some() {
        short.pop();
        short.push('…');
    }
    (!short.is_empty()).then_some(short)
}

#[derive(Debug)]
pub struct Skipped(String);

impl std::fmt::Display for Skipped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "skipped: {}", self.0)
    }
}

impl std::error::Error for Skipped {}

// The suite build writes a step's `?` as `.or_raise()`: an early return costs the type and
// borrow checker more than a call, in every step of every test. A raised error unwinds to
// the nearest `catching` (a PHP catch, an exception expectation, a PHP callback) or to the
// batch runner, which reports it as the returned error it was before. The error stays in
// this thread; the unwind carries its number. resume_unwind skips the panic hook.
pub struct Raised(u64);

thread_local! {
    static RAISED: std::cell::RefCell<Vec<(u64, Box<dyn std::error::Error>)>> = const { std::cell::RefCell::new(Vec::new()) };
    static NEXT_RAISED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    // A throws() mismatch belongs to the step that raised the PHP exception.
    pub static THROWN_AT: std::cell::Cell<Option<&'static std::panic::Location<'static>>> = const { std::cell::Cell::new(None) };
    /// Why an exception that a test expects doesn't show, when the application answers with one instead of throwing it.
    pub static UNSHOWN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    // Where the case raised its last error or failed its assertion, for the batch runner's report.
    pub static PLACE: std::cell::Cell<Option<&'static std::panic::Location<'static>>> = const { std::cell::Cell::new(None) };
}

impl Raised {
    fn take(&self) -> Box<dyn std::error::Error> {
        RAISED
            .with_borrow_mut(|raised| {
                raised
                    .iter()
                    .position(|(id, _)| *id == self.0)
                    .map(|at| raised.swap_remove(at).1)
            })
            .unwrap_or_else(|| "a raised error was lost".into())
    }
}

// An unwind that a cleanup replaced with its own error drops the first one here.
impl Drop for Raised {
    fn drop(&mut self) {
        let id = self.0;
        let _ = RAISED.try_with(|raised| raised.borrow_mut().retain(|(other, _)| *other != id));
    }
}

#[cold]
#[inline(never)]
#[track_caller]
pub fn raise(error: Box<dyn std::error::Error>) -> ! {
    raise_from_place(error, Some(std::panic::Location::caller()))
}

fn raise_from_place(
    error: Box<dyn std::error::Error>,
    place: Option<&'static std::panic::Location<'static>>,
) -> ! {
    PLACE.set(place);
    let id = NEXT_RAISED.get();
    NEXT_RAISED.set(id + 1);
    RAISED.with_borrow_mut(|raised| raised.push((id, error)));
    std::panic::resume_unwind(Box::new(Raised(id)))
}

pub trait OrRaise<T> {
    #[track_caller]
    fn or_raise(self) -> T;
}

impl<T, E: Into<Box<dyn std::error::Error>>> OrRaise<T> for std::result::Result<T, E> {
    #[inline]
    #[track_caller]
    fn or_raise(self) -> T {
        match self {
            Ok(value) => value,
            Err(error) => raise(error.into()),
        }
    }
}

/// The error of a raised unwind, or the payload of any other panic.
pub fn raised(
    payload: Box<dyn std::any::Any + Send>,
) -> std::result::Result<Box<dyn std::error::Error>, Box<dyn std::any::Any + Send>> {
    payload.downcast::<Raised>().map(|raised| raised.take())
}

fn catch_raised(body: &mut dyn FnMut()) -> Result<()> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
        Ok(()) => Ok(()),
        Err(payload) => match raised(payload) {
            Ok(error) => {
                PLACE.set(None);
                Err(error)
            }
            Err(panic) => std::panic::resume_unwind(panic),
        },
    }
}

thread_local! {
    static CATCH_PHP_ASSERTIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn with_php_exceptions<T>(body: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            CATCH_PHP_ASSERTIONS.set(self.0);
        }
    }

    let _restore = Restore(CATCH_PHP_ASSERTIONS.replace(true));
    body()
}

/// Run a body whose error someone inspects, returning a raised error as before. Rust
/// assertion failures keep unwinding.
pub fn catching<T>(body: impl FnOnce() -> Result<T>) -> Result<T> {
    let mut body = Some(body);
    let mut result = None;
    with_php_exceptions(|| catch_raised(&mut || result = body.take().map(|body| body())))?;
    result.unwrap_or_else(|| Err("a caught body did not run".into()))
}

pub fn skip_case(reason: Value) -> Result<()> {
    let Text(bytes) = reason else {
        return Err("skip reason must be text".into());
    };
    let skipped = Skipped(String::from_utf8(bytes)?);
    // The test can still catch this. Keep its application until the end of the case tells.
    SKIPPED.set(Application::current().ok());
    Err(Box::new(skipped))
}

/// The end of a test that PHP ran whole: null, why it was skipped, or a list with why it failed. PHPUnit has
/// ended the test by then, so its process goes on with the next one, as in Pest.
#[allow(dead_code)]
pub fn whole_case(app: Application, result: Value) -> Result<()> {
    if result.is_list() {
        app.finish()?;
        let Text(reason) = result.get(&Int(0))? else {
            return Err("the reason of a failure must be text".into());
        };
        return Err(String::from_utf8_lossy(&reason).into());
    }
    if result.truthy() {
        skip_case(result)?;
    }
    app.finish()
}

thread_local! {
    static SKIPPED: std::cell::RefCell<Option<Application>> = const { std::cell::RefCell::new(None) };
}

/// Keep the first failure across the file's body, PHP hooks and translated cleanup.
/// A skip in any of them must never conceal a failure in another.
#[allow(dead_code)]
pub fn finish_body(
    outcome: std::thread::Result<Result<()>>,
    fixture: Result<()>,
    cleanup: std::thread::Result<Result<()>>,
) -> Result<()> {
    let mut skipped = Ok(());
    for (stage, outcome) in [outcome, Ok(fixture), cleanup].into_iter().enumerate() {
        // Batch builds turn ? into or_raise(), including for a skipped body.
        let result = outcome
            .or_else(|payload| raised(payload).map(Err))
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        match result {
            Err(error) if error.is::<Skipped>() => {
                if stage == 2 && std::env::var_os("LARAVEL_TESTING_RS_LEGACY_CLEANUP").is_some() {
                    return Err(format!("afterEach skipped: {error}").into());
                }
                skipped = Err(error);
            }
            Err(error) => return Err(error),
            Ok(()) => {}
        }
    }
    skipped
}

/// Ends the application of a skipped case with teardown only. PHP would
/// take a connection that only closes for a case that broke, and its process would end with an error.
#[allow(dead_code)]
pub fn end_skipped() -> Result<()> {
    SKIPPED
        .take()
        .map_or(Ok(()), |app| app.finish_fixture(false))
}

#[track_caller]
pub fn check_no_exception(result: Result<()>, class: Value, message: Option<Value>) -> Result<()> {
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

/// Keep the throwing step only while checking a case's throws() modifier.
/// Ordinary Rust panics must still fail the test, even when it expects Throwable.
#[track_caller]
pub fn check_exception_body(
    body: impl FnOnce() -> Result<()>,
    class: Value,
    message: Option<Value>,
) -> Result<()> {
    let error = match with_php_exceptions(|| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(body))
    }) {
        Ok(Ok(())) => return check_exception(Ok(()), class, message),
        Ok(Err(error)) => error,
        Err(payload) => match raised(payload) {
            Ok(error) => error,
            Err(panic) => std::panic::resume_unwind(panic),
        },
    };
    let place = PLACE.take();
    let error: Box<dyn std::error::Error> = match error.downcast::<ServiceException>() {
        Ok(service) if !service.answers_to_class(&class) => {
            if service.is_of_class("PHPUnit\\Framework\\SkippedTest")
                || service.is_of_class("PHPUnit\\Framework\\IncompleteTest")
            {
                return skip_case(service.message);
            }
            // The report names the step that threw, not the end of the test.
            if place.is_some() {
                raise_from_place(service, place);
            }
            return Err(service);
        }
        Ok(service) => service,
        Err(error) => error,
    };
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            THROWN_AT.set(None);
        }
    }
    let _clear = Clear;
    THROWN_AT.set(place);
    check_exception(Err(error), class, message)
}

#[track_caller]
pub fn check_exception(result: Result<()>, class: Value, message: Option<Value>) -> Result<()> {
    checked_exception(result, class, message)?;
    Ok(())
}

#[track_caller]
pub fn checked_exception(
    result: Result<()>,
    class: Value,
    message: Option<Value>,
) -> Result<Value> {
    let error = result
        .err()
        .ok_or_else(|| {
            UNSHOWN
                .take()
                .unwrap_or_else(|| "service did not throw".into())
        })?
        .downcast::<ServiceException>()?;
    let says = |value: &Value| match value {
        Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        other => format!("{other:?}"),
    };
    assert!(
        error.classes.check("toContain", &class)?,
        "wrong exception type: {}, expected {}: {}",
        says(&error.classes.get(&Int(0))?),
        says(&class),
        says(&error.message)
    );
    if let Some(expected) = message {
        assert!(
            error.message.check("toContain", &expected)?,
            "wrong exception message: {}, expected {}",
            says(&error.message),
            says(&expected)
        );
    }
    // One that nobody made as an object is not null for the test: it has its class and what it says.
    #[cfg(rust_backend)]
    return Ok(crate::rust_backend::language::caught(&error));
    #[cfg(not(rust_backend))]
    Ok(error.exception)
}

pub type CallbackFn = std::rc::Rc<dyn Fn(&mut Application, Vec<Value>) -> Result<Value>>;

/// One Node process for the pages that PHP holds, with its browsers. A case takes a browser that no other
/// case uses at that time, and gets a new context in it: see page.cjs.
///
/// It lives as long as this process, whose end closes its standard input.
struct PageHost {
    socket: std::path::PathBuf,
    _input: std::process::ChildStdin,
}

impl PageHost {
    /// Starts Node and does not wait for it: PHP does when it opens the first page.
    fn start(script: &std::path::Path, copy: bool) -> std::io::Result<Self> {
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let name = format!(
            "pages-{}-{}",
            std::process::id(),
            clock.unwrap_or_default().subsec_nanos()
        );
        // The path of a socket has room for about a hundred bytes.
        let mut dir = std::env::temp_dir();
        if dir.as_os_str().len() > 70 {
            dir = "/tmp".into();
        }
        dir.push(name);
        let mut private = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
        private.create(&dir)?;
        let mut page = script.to_owned();
        if copy {
            page = dir.join("page.cjs");
            std::fs::copy(script, &page)?;
        }
        let socket = dir.join("s");
        let started = std::process::Command::new("node")
            .arg(page)
            .arg(&socket)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn();
        let mut node = started.inspect_err(|_| drop(std::fs::remove_dir_all(&dir)))?;
        let input = node.stdin.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        // Without the directory, PHP knows that Node stopped.
        std::thread::spawn(move || {
            let _ = node.wait();
            let _ = std::fs::remove_dir_all(dir);
        });
        Ok(Self {
            socket,
            _input: input,
        })
    }
}

/// The socket of the page host of this process. Node finds Playwright from the directory of the script. With
/// `copy` that is of no use: the script is in the directory of a case, which ends before the host.
#[allow(dead_code)]
pub fn page_host(
    script: &std::path::Path,
    copy: bool,
) -> std::result::Result<&'static std::path::Path, String> {
    static HOST: std::sync::OnceLock<std::result::Result<PageHost, String>> =
        std::sync::OnceLock::new();
    HOST.get_or_init(|| {
        PageHost::start(script, copy).map_err(|error| format!("Cannot start Node: {error}"))
    })
    .as_ref()
    .map(|host| host.socket.as_path())
    .map_err(Clone::clone)
}

// Closing a duplicate descriptor alone leaves the read half holding a writer.
// PHP must observe EOF even when Rust is still draining a failed case.
#[cfg(unix)]
pub struct SocketWriter(std::os::unix::net::UnixStream);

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
pub struct IdleChannel {
    pub input: Box<dyn Write + Send>,
    pub reader: BufReader<Box<dyn std::io::Read + Send>>,
    pub lease: std::fs::File,
}
// Storage::fake clears a disk shared by all PHP workers of this test binary.
pub static FAKE_DISK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The lock of a case that only fakes disks. None where no other case has its folder: Laravel ends the name of each one
/// with the token of the worker, and each application in Rust has disks of its own.
pub fn fake_disk_guard() -> Option<std::sync::MutexGuard<'static, ()>> {
    let by_token = || {
        std::env::var("UNIT_OCTANE_DISKS").as_deref() == Ok("token")
            && std::env::var_os("UNIT_OCTANE_DIR").is_some()
    };
    let is_shared = !cfg!(rust_backend) && !by_token();
    is_shared.then(|| {
        FAKE_DISK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    })
}

pub static IDLE: std::sync::Mutex<Vec<IdleChannel>> = std::sync::Mutex::new(Vec::new());
// Class constants without handles, by step: the same in every PHP process of the suite.
pub static CONSTANTS: std::sync::Mutex<std::collections::BTreeMap<usize, Value>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

// Application-created exports use PHP's own sys_get_temp_dir(). Only a
// fresh CLI process can give it a case-local root before PHP starts.
pub struct CaseDirectory(std::path::PathBuf);

impl CaseDirectory {
    pub fn create() -> Result<Self> {
        let root = std::env::temp_dir().canonicalize()?;
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        // A suite of several files has a copy of this counter for each one.
        loop {
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = root.join(format!("unit-{}-{id}", std::process::id()));
            match builder.create(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                result => result?,
            }
            return Ok(Self(path));
        }
    }
}

impl Drop for CaseDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A variable that a test and its closures change: each clone is the same one.
#[derive(Clone)]
pub struct Shared(std::rc::Rc<std::cell::RefCell<Value>>);
#[allow(dead_code)]
impl Shared {
    pub fn new(value: impl Into<Value>) -> Self {
        Self(std::rc::Rc::new(std::cell::RefCell::new(value.into())))
    }
    pub fn get(&self) -> Value {
        // What a listener of the test writes comes with what the application did since the last step.
        #[cfg(rust_data)]
        rust_backend::hear().or_raise();
        self.0.borrow().clone()
    }
    pub fn set(&self, value: impl Into<Value>) {
        // PHP can call back while it answers, so this borrows only after that.
        let value = value.into();
        self.0.replace(value);
    }
}
impl std::ops::Deref for Shared {
    type Target = std::cell::RefCell<Value>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub struct Application {
    pub helper_locals: std::collections::HashMap<&'static str, Shared>,
    // Factories reach the application of their case without naming it, as Laravel's do.
    pub shared: std::rc::Rc<std::cell::RefCell<Connection>>,
}

/// A batch can share the same translated body across different context maps.
/// Only open PHP for an otherwise standalone body when its class has fixture work.
#[allow(dead_code)]
pub struct MappedFixture(Option<Application>);

#[allow(dead_code)]
impl MappedFixture {
    pub fn start() -> Result<Self> {
        let Some(files) = std::env::var_os("LARAVEL_TESTING_RS_FIXTURES") else {
            #[cfg(not(rust_backend))]
            {
                if std::env::var_os("UNIT_OCTANE_SHARED").is_some() {
                    return Ok(Self(None));
                }
                static WARNING: std::sync::Once = std::sync::Once::new();
                WARNING.call_once(|| {
                    eprintln!("No fixture map. Run via suite test to include mapped PHP fixtures.")
                });
            }
            return Ok(Self(None));
        };
        let index = CASE
            .get()
            .strip_prefix("case_f")
            .and_then(|id| id.split_once('_'))
            .ok_or("missing fixture file index")?
            .0
            .parse::<usize>()?;
        match files.as_encoded_bytes().get(index) {
            Some(b'0') => Ok(Self(None)),
            Some(b'1') => Ok(Self(Some(Application::for_case()?))),
            _ => Err("missing fixture mapping".into()),
        }
    }

    pub fn begin_fixture(&mut self) -> Result<()> {
        self.0.as_mut().map_or(Ok(()), Application::begin_fixture)
    }

    pub fn before_body(&mut self) -> Result<()> {
        self.0.as_mut().map_or(Ok(()), Application::before_body)
    }

    pub fn after_body(
        &mut self,
        outcome: &std::thread::Result<Result<()>>,
        keep: &[&Shared],
    ) -> Result<()> {
        self.0
            .as_mut()
            .map_or(Ok(()), |app| app.after_body(outcome, keep))
    }

    pub fn finish(self) -> Result<()> {
        self.0.map_or(Ok(()), Application::finish)
    }
}

pub struct Connection {
    pub pre: bool,
    pub fixture: bool,
    pub tokens: std::collections::HashMap<usize, Value>,
    pub _directory: Option<CaseDirectory>,
    pub callbacks: Vec<CallbackFn>,
    pub depth: usize,
    pub child: Option<Child>,
    pub persistent: bool,
    pub input: Option<Box<dyn Write + Send>>,
    pub reader: BufReader<Box<dyn std::io::Read + Send>>,
    // Drop the lease after closing both ends of the case's transport.
    pub lease: Option<std::fs::File>,
}

impl Connection {
    fn new(
        input: Option<Box<dyn Write + Send>>,
        reader: BufReader<Box<dyn std::io::Read + Send>>,
    ) -> Self {
        Connection {
            pre: false,
            fixture: false,
            tokens: Default::default(),
            _directory: None,
            callbacks: Vec::new(),
            depth: 0,
            child: None,
            persistent: false,
            input,
            reader,
            lease: None,
        }
    }
}

// PHPUnit calls such a test risky. Only a runner that compares with it may accept one.
// Counts the assertions a case executed.
pub type Checks = std::rc::Rc<std::cell::Cell<usize>>;
pub trait RecordChecks {
    fn record(&self, count: usize);
    fn report(&self);
    fn finish(&self, setup: usize) -> Result<()>;
}
impl RecordChecks for Checks {
    fn record(&self, count: usize) {
        self.set(self.get() + count);
    }
    fn report(&self) {
        report_checks(CASE.get(), self);
    }
    fn finish(&self, setup: usize) -> Result<()> {
        finish_checks(CASE.get(), self, setup)
    }
}
thread_local! {
    // The case this thread runs. The batch runner sets it before each one.
    pub static CASE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
    // Whether the file of this case declares strict types. The batch runner sets it before each one.
    pub static STRICT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // How long the case waited for a PHP process. It is not part of its duration.
    pub static WAITED: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
    pub static CURRENT: std::cell::RefCell<std::rc::Weak<std::cell::RefCell<Connection>>> = const { std::cell::RefCell::new(std::rc::Weak::new()) };
    // The HTTP responses of the case, by object. PHP sends each one once.
    pub static RESPONSES: std::cell::RefCell<std::collections::HashMap<u64, std::rc::Rc<Response>>> = Default::default();
    pub static SOURCE_TOKENS: std::cell::RefCell<std::collections::HashMap<u64, SourceToken>> = Default::default();
    // The assertions that test responses and the database count themselves.
    pub static ASSERTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
// What the test checked before its body, such as in setUp(). From here ASSERTED has only what the body does.
#[allow(dead_code)]
pub fn body_starts(checks: &Checks) -> usize {
    checks.record(ASSERTED.take());
    checks.get()
}
#[allow(dead_code)]
pub fn report_checks(case: &str, checks: &Checks) {
    checks.record(ASSERTED.take());
    if std::env::var_os("UNIT_REPORT_CHECKS").is_some() {
        eprintln!("{case}: {} checks", checks.get());
    }
}
// A case whose body ran no assertion fails, as PHPUnit reports it risky.
#[allow(dead_code)]
pub fn finish_checks(case: &str, checks: &Checks, setup: usize) -> Result<()> {
    if checks.get() == setup {
        without_checks()?;
    }
    report_checks(case, checks);
    Ok(())
}
#[allow(dead_code)]
pub fn without_checks() -> Result<()> {
    if ASSERTED.get() > 0 {
        return Ok(());
    }
    if std::env::var("UNIT_ALLOW_RISKY").as_deref() == Ok("1") {
        eprintln!("RISKY test body executed no checks");
        return Ok(());
    }
    Err("test body executed no checks".into())
}

impl Application {
    #[allow(dead_code)]
    pub fn helper_context(&mut self) -> &mut Self {
        self
    }

    pub fn with(connection: Connection) -> Self {
        let shared = std::rc::Rc::new(std::cell::RefCell::new(connection));
        CURRENT.set(std::rc::Rc::downgrade(&shared));
        Self {
            helper_locals: Default::default(),
            shared,
        }
    }

    /// The application of the case that this thread runs.
    #[allow(dead_code)]
    pub fn current() -> Result<Self> {
        let shared = CURRENT
            .with_borrow(std::rc::Weak::upgrade)
            .ok_or("no application is running")?;
        Ok(Self {
            helper_locals: Default::default(),
            shared,
        })
    }

    pub fn isolated() -> Result<Self> {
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

    #[allow(dead_code)]
    pub fn for_case() -> Result<Self> {
        #[cfg(rust_backend)]
        return Ok(Self::without_php());
        #[cfg(not(rust_backend))]
        Self::start_case(CASE.get())
    }

    #[allow(dead_code)]
    pub fn for_setup() -> Result<Self> {
        let mut app = Self::for_case()?;
        app.begin_fixture()?;
        Ok(app)
    }

    #[allow(dead_code)]
    pub fn for_body() -> Result<Self> {
        let mut app = Self::for_setup()?;
        app.before_body()?;
        Ok(app)
    }

    #[allow(dead_code)]
    pub fn for_isolated_case() -> Result<Self> {
        #[cfg(rust_backend)]
        return Ok(Self::without_php());
        #[cfg(not(rust_backend))]
        Self::start_isolated(CASE.get())
    }

    // The application in Rust answers the case's steps (backend.rs): no PHP process.
    #[cfg(rust_backend)]
    pub fn without_php() -> Self {
        let nothing = BufReader::with_capacity(0, Box::new(std::io::empty()) as Box<_>);
        Self::with(Connection::new(None, nothing))
    }

    #[allow(dead_code)]
    pub fn php_scalar(
        &mut self,
        op: &str,
        id: usize,
        code: &'static str,
        args: Vec<Value>,
    ) -> Result<Value> {
        #[cfg(rust_backend)]
        return rust_backend::php(code, args);
        #[cfg(not(rust_backend))]
        self.scalar(op, id, args)
            .map_err(|error| located(error, id, code.split('\0').next().unwrap_or(code)))
    }

    // scalar! with its arguments by reference.
    #[allow(dead_code)]
    #[inline(never)]
    pub fn php_scalar_ref(
        &mut self,
        op: &str,
        id: usize,
        code: &'static str,
        args: &[&Value],
    ) -> Result<Value> {
        self.php_scalar(
            op,
            id,
            code,
            args.iter().map(|&value| value.clone()).collect(),
        )
    }

    // PHP functions that Rust answers exactly for these operands. None leaves them to PHP.
    pub(crate) fn native(op: &str, args: &[Value]) -> Option<Value> {
        if let Some(kinds) = op.strip_prefix("spread:") {
            return Value::spread(kinds, args);
        }
        Some(match (op, args) {
            // === compares scalars as Rust does: NaN differs from itself and 0.0 equals -0.0.
            (
                "contains",
                [
                    needle @ (Null | Bool(_) | Int(_) | Float(_) | Text(_)),
                    Array(items),
                    Bool(true),
                ],
            ) => Bool(items.iter().any(|(_, item)| item == needle)),
            ("contains", [needle, Array(items)] | [needle, Array(items), Bool(false)]) => {
                let mut found = false;
                for (_, item) in items {
                    found |= needle.loose_equals(item)?;
                }
                Bool(found)
            }
            ("ltrim" | "rtrim" | "trim", [Text(value)]) => {
                Text(trim_bytes(op, value, b" \n\r\t\x0b\0").to_vec())
            }
            ("ltrim" | "rtrim" | "trim", [Text(value), Text(set)])
                if !set.windows(2).any(|pair| pair == b"..") =>
            {
                Text(trim_bytes(op, value, set).to_vec())
            }
            ("implode", [Text(separator), Array(items)]) => {
                let mut joined = Vec::new();
                for (i, (_, item)) in items.iter().enumerate() {
                    if i > 0 {
                        joined.extend_from_slice(separator);
                    }
                    match item {
                        Text(_) | Int(_) | Bool(_) | Null => {
                            joined.extend(item.clone().concat_bytes().ok()?)
                        }
                        _ => return None,
                    }
                }
                Text(joined)
            }
            ("str_replace", [Text(search), Text(replace), Text(subject)]) if !search.is_empty() => {
                let mut out = Vec::with_capacity(subject.len());
                let mut rest = subject.as_slice();
                while let Some(at) = rest
                    .windows(search.len())
                    .position(|part| part == search.as_slice())
                {
                    out.extend_from_slice(&rest[..at]);
                    out.extend_from_slice(replace);
                    rest = &rest[at + search.len()..];
                }
                out.extend_from_slice(rest);
                Text(out)
            }
            ("key_exists", [key @ (Int(_) | Text(_)), array @ Array(items)])
                if key.plain_offset() && array.plain_keys() =>
            {
                Bool(items.iter().any(|(k, _)| k == key))
            }
            ("unique", [array @ Array(items)]) if array.plain_keys() => {
                // SORT_STRING: the first of the values with the same text stays, with its key.
                let mut seen = std::collections::HashSet::new();
                let mut kept = Vec::with_capacity(items.len());
                for (key, item) in items {
                    if !matches!(item, Text(_) | Int(_) | Bool(_) | Null) {
                        return None;
                    }
                    if seen.insert(item.clone().concat_bytes().ok()?) {
                        kept.push((key.clone(), item.clone()));
                    }
                }
                Array(kept)
            }
            ("pop_pair", [array @ Array(items)]) if array.plain_keys() => {
                let mut items = items.clone();
                let last = items.pop().map_or(Null, |(_, item)| item);
                list_pair(last, Array(items))
            }
            ("shift_pair", [array @ Array(items)]) if array.plain_keys() => {
                let mut items = items.clone();
                let first = if items.is_empty() {
                    Null
                } else {
                    items.remove(0).1
                };
                // The integer keys start again from 0.
                let mut next = 0;
                for (key, _) in &mut items {
                    if let Int(_) = key {
                        *key = Int(next);
                        next += 1;
                    }
                }
                list_pair(first, Array(items))
            }
            ("push_pair", [array @ Array(_), values @ ..]) if array.is_list() => {
                let mut array = array.clone();
                for value in values {
                    array.push_item(value.clone()).ok()?;
                }
                let Array(items) = &array else { return None };
                list_pair(Int(items.len() as i64), array)
            }
            // Like the loop accumulators: a list takes the next index, which PHP would also give it.
            ("append", [array @ Array(_), item]) if array.is_list() => {
                let mut array = array.clone();
                array.push_item(item.clone()).ok()?;
                array
            }
            ("append_nested", [array @ Array(_), key, item])
                if key.plain_offset() && array.plain_keys() =>
            {
                let inner = match array.plain_entry(key) {
                    None | Some(Null) => Array(vec![(Int(0), item.clone())]),
                    Some(inner) if inner.is_list() => {
                        let mut inner = inner.clone();
                        inner.push_item(item.clone()).ok()?;
                        inner
                    }
                    Some(_) => return None,
                };
                let mut array = array.clone();
                array.put(key.clone(), inner).ok()?;
                array
            }
            ("cast_string", [Text(_) | Int(_) | Bool(_) | Null]) => {
                Text(args[0].clone().concat_bytes().ok()?)
            }
            _ => return None,
        })
    }

    pub fn format_text(&mut self, format: &str, values: Vec<Value>) -> Result<Value> {
        let mut out = Vec::new();
        let mut values = values.into_iter();
        let mut chars = format.chars();
        let mut buffer = [0; 4];
        while let Some(c) = chars.next() {
            if !matches!(c, '{' | '}') {
                out.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
                continue;
            }
            // {{ and }} are braces; {} takes the next value.
            if chars.next() == Some(c) {
                out.push(c as u8);
                continue;
            }
            let value = values.next().ok_or("missing text value")?;
            let value = if matches!(value, Text(_) | Int(_)) {
                value
            } else {
                #[cfg(rust_backend)]
                {
                    text(&crate::rust_backend::string(&value)?)
                }
                #[cfg(not(rust_backend))]
                self.call((1 << 62) | 5, vec![value])?
            };
            out.extend(value.concat_bytes()?);
        }
        Ok(Text(out))
    }

    /// A case that needs its own PHP process. A pool runs it in a private slot,
    /// which the batch report lists; elsewhere it starts PHP itself.
    #[allow(dead_code)]
    pub fn start_isolated(name: &'static str) -> Result<Self> {
        if std::env::var_os("UNIT_OCTANE_DIR").is_some()
            && std::env::var_os("UNIT_OCTANE_CHANNELS").is_some()
        {
            return Self::open_slot(None, name, true);
        }
        Self::isolated()
    }

    pub fn start() -> Result<Self> {
        Self::start_with(None)
    }

    pub fn start_with(bindings: Option<&std::path::Path>) -> Result<Self> {
        Self::open(bindings, "")
    }

    pub fn start_case(name: &'static str) -> Result<Self> {
        Self::open(None, name)
    }

    pub fn open(bindings: Option<&std::path::Path>, name: &str) -> Result<Self> {
        Self::open_slot(bindings, name, false)
    }

    // `alone`: the case never runs in a process that another case used or will use.
    fn open_slot(bindings: Option<&std::path::Path>, name: &str, alone: bool) -> Result<Self> {
        // Outside a batch, nobody ended the previous case if it was skipped. It holds its slot until now.
        SKIPPED.take();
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
            // Two binaries can share the slots. Wait for one that the other gives back.
            let shared = std::env::var_os("UNIT_OCTANE_SHARED").is_some();
            let asked = std::time::Instant::now();
            // Such a case ends the process that this thread kept for shared cases, and takes its slot.
            let alone = alone && std::env::var_os("UNIT_OCTANE_MIXED").is_some();
            loop {
                let mut idle = IDLE.lock().map_err(|_| "worker selection failed")?;
                let mut available = if reuse { idle.pop() } else { None };
                if alone {
                    available = None;
                }
                if let Some(mut channel) = available {
                    drop(idle);
                    WAITED.set(asked.elapsed());
                    writeln!(channel.input, "keep {suite}{suffix}")?;
                    let mut connection = Connection::new(Some(channel.input), channel.reader);
                    connection.persistent = true;
                    connection.lease = Some(channel.lease);
                    return Ok(Self::with(connection));
                }
                for i in 0..workers {
                    let lease = File::open(dir.join(format!("{i}.lock")))?;
                    match lease.try_lock() {
                        Ok(()) => (),
                        Err(std::fs::TryLockError::WouldBlock) => continue,
                        Err(std::fs::TryLockError::Error(err)) => return Err(err.into()),
                    }
                    drop(idle);
                    WAITED.set(asked.elapsed());
                    let command = if reuse { "keep" } else { "case" };
                    let (input, output): (Box<dyn Write + Send>, Box<dyn std::io::Read + Send>) =
                        if std::env::var_os("UNIT_OCTANE_SOCKETS").is_some() {
                            let mut socket = std::os::unix::net::UnixStream::connect(
                                dir.join(format!("{i}.sock")),
                            )?;
                            writeln!(socket, "{command} {suite}{suffix}")?;
                            (
                                Box::new(SocketWriter(socket.try_clone()?)),
                                Box::new(socket),
                            )
                        } else {
                            let order = format!("{command} {suite}{suffix}\n");
                            (
                                Box::new(send_order(&dir.join(format!("{i}.in")), &order)?),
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
                    let mut connection = Connection::new(Some(input), reader);
                    connection.persistent = persistent;
                    connection.lease = Some(lease);
                    return Ok(Self::with(connection));
                }
                drop(idle);
                if !shared {
                    return Err("No free Octane slot".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        Self::cli(None, bindings)
    }

    pub fn cli(
        directory: Option<CaseDirectory>,
        bindings: Option<&std::path::Path>,
    ) -> Result<Self> {
        let bindings = match bindings {
            Some(path) => path.to_owned(),
            None => std::env::current_exe()?.with_file_name("bindings.php"),
        };
        let mut command = Command::new("php");
        // Only a suite of browser cases has this file.
        let script = bindings.with_file_name("page.cjs");
        if cfg!(unix) && script.is_file() {
            command.env("UNIT_PAGE_HOST", page_host(&script, false)?);
        }
        Self::spawn(directory, bindings, command)
    }

    pub fn spawn(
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
        command
            .args(["-d", "display_errors=stderr"])
            .arg(bindings)
            .arg(
                std::env::var_os("UNIT_BOOTSTRAP")
                    .ok_or("set UNIT_BOOTSTRAP to a trusted PHP autoloader")?,
            )
            .env("APP_ENV", "testing")
            .env("UNIT_PROTOCOL_FD", "3");
        // The answers have a descriptor of their own. What the application, PHP or a process that
        // they start writes to the standard output goes to the errors, and never between two answers.
        let mut shell = Command::new("sh");
        shell
            .args(["-c", r#"exec "$0" "$@" 3>&1 1>&2"#])
            .arg(command.get_program())
            .args(command.get_args());
        for (name, value) in command.get_envs() {
            match value {
                Some(value) => shell.env(name, value),
                None => shell.env_remove(name),
            };
        }
        if let Some(path) = command.get_current_dir() {
            shell.current_dir(path);
        }
        let mut child = shell.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let reader = BufReader::new(Box::new(child.stdout.take().ok_or("missing output pipe")?)
            as Box<dyn std::io::Read + Send>);
        let input = child.stdin.take().ok_or("missing input pipe")?;
        let mut connection = Connection::new(Some(Box::new(input)), reader);
        connection._directory = directory;
        connection.child = Some(child);
        Ok(Self::with(connection))
    }

    pub fn register(
        &mut self,
        callback: impl Fn(&mut Self, Vec<Value>) -> Result<Value> + 'static,
    ) -> Value {
        self.register_callback(std::rc::Rc::new(callback))
    }

    // Only the conversion to CallbackFn depends on the type of the closure.
    fn register_callback(&mut self, callback: CallbackFn) -> Value {
        let callbacks = &mut self.shared.borrow_mut().callbacks;
        let id = callbacks.len();
        callbacks.push(callback);
        Callback(id)
    }

    pub fn dispatch(&mut self, request: &str) -> Result<Value> {
        if self.shared.borrow().depth >= 32 {
            return Err("callback recursion limit".into());
        }
        let mut words = request.trim_end().split(' ');
        let id: usize = words.next().ok_or("missing callback id")?.parse()?;
        let handler = self
            .shared
            .borrow()
            .callbacks
            .get(id)
            .ok_or("unknown callback")?
            .clone();
        let mut args = Vec::new();
        while words.clone().next().is_some() {
            args.push(Value::decode(&mut words, 0)?);
        }
        self.shared.borrow_mut().depth += 1;
        // PHP sees the callback's error, raised or returned, as before.
        let result = catching(|| handler(self, args));
        self.shared.borrow_mut().depth -= 1;
        result
    }

    // Keep common token-loop operations local. PHP handles coercions and overflow.
    pub fn scalar(&mut self, op: &str, id: usize, args: Vec<Value>) -> Result<Value> {
        if op.starts_with("token_") {
            if let Some(value) = SourceToken::read(op, &args) {
                return Ok(value);
            }
            return self.call(id, args);
        }
        // Exact parameter types need no PHP coercion, even in strict mode.
        if matches!(
            (op, args.as_slice()),
            ("bool", [Bool(_)])
                | ("string", [Text(_)])
                | ("int", [Int(_)])
                | ("typed_array", [Array(_)])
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
        if let Some(value) = Self::native(op, &args) {
            return Ok(value);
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
                if let Some(value) = self.shared.borrow().tokens.get(&id) {
                    return Ok(value.clone());
                }
                let value = self.call(id, args)?;
                self.shared.borrow_mut().tokens.insert(id, value.clone());
                return Ok(value);
            }
            ("array", [v]) => Some(Bool(matches!(v, Array(_)))),
            ("concat", [Text(_) | Int(_), Text(_) | Int(_)]) => {
                let mut operands = args.into_iter();
                let left = operands.next().ok_or("missing left operand")?;
                let right = operands.next().ok_or("missing right operand")?;
                return left.binary("concat", right);
            }
            ("concat", parts) if parts.iter().all(|part| matches!(part, Text(_) | Int(_))) => {
                let mut joined = Vec::new();
                for part in args {
                    joined.extend(part.concat_bytes()?);
                }
                return Ok(Text(joined));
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
            ("strrchr", [Text(value), Text(needle)]) if needle.len() == 1 => Some(
                value
                    .iter()
                    .rposition(|byte| *byte == needle[0])
                    .map_or(Bool(false), |at| Text(value[at..].to_vec())),
            ),
            ("is_string", [v]) => Some(Bool(matches!(v, Text(_)))),
            ("strpos", [Text(value), Text(needle)]) if !needle.is_empty() && needle.len() <= 32 => {
                let found = value.windows(needle.len()).position(|part| part == needle);
                Some(found.map_or(Bool(false), |index| Int(index as i64)))
            }
            ("substr", [Text(value), Int(offset)]) if *offset >= 0 => usize::try_from(*offset)
                .ok()
                .map(|start| Text(value.get(start..).unwrap_or_default().to_vec())),
            ("strpos", [Text(value), Text(needle), Int(offset)])
                if !needle.is_empty()
                    && needle.len() <= 32
                    && usize::try_from(*offset).is_ok_and(|start| start <= value.len()) =>
            {
                let start = *offset as usize;
                let found = value[start..]
                    .windows(needle.len())
                    .position(|part| part == needle);
                Some(found.map_or(Bool(false), |index| Int((start + index) as i64)))
            }
            ("substr", [Text(value), Int(offset), Int(length)]) if *offset >= 0 && *length >= 0 => {
                let start = (*offset as usize).min(value.len());
                let end = start.saturating_add(*length as usize).min(value.len());
                Some(Text(value[start..end].to_vec()))
            }
            ("key", [key @ Text(_)]) if key.plain_offset() => Some(key.clone()),
            ("explode", [Text(separator), Text(value)]) if separator.len() == 1 => {
                let parts = value.split(|byte| *byte == separator[0]);
                Some(make_list(parts.map(|part| Text(part.to_vec())).collect()))
            }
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

    pub fn call(&mut self, id: usize, args: Vec<Value>) -> Result<Value> {
        #[cfg(rust_backend)]
        return Err(format!(
            "needs PHP: step {id} runs PHP that the application in Rust doesn't answer"
        )
        .into());
        let mut input = format!("{id} ");
        for v in args {
            v.encode(&mut input);
        }
        input.push('\n');
        self.request(Some(id), &input)
    }

    pub fn write(&self, frame: &str) -> Result<()> {
        let mut connection = self.shared.borrow_mut();
        connection
            .input
            .as_mut()
            .ok_or("missing input pipe")?
            .write_all(frame.as_bytes())?;
        Ok(())
    }

    // PHP starts a case with the handle of its test object, which a step reads as $this.
    fn remember_test(&mut self, line: &str) -> Result<()> {
        let mut tokens = line.trim_end().split(' ').peekable();
        let mut connection = self.shared.borrow_mut();
        connection.pre = tokens.next_if_eq(&"pre").is_some();
        // Both plain PHPUnit contexts and mapped Laravel fixtures need the body boundary.
        connection.fixture = tokens.next_if_eq(&"fixture").is_some();
        let test = Value::decode(&mut tokens, 0)?;
        connection.tokens.insert(usize::MAX, test);
        drop(connection);
        if tokens.next_if_eq(&"skip").is_some() {
            return skip_case(Value::decode(&mut tokens, 0)?);
        }
        Ok(())
    }

    /// The test object of the case, without a call: the first frame of PHP carries it.
    /// Null when the bootstrap returned none.
    pub fn test_object(&mut self) -> Result<Value> {
        if !self.shared.borrow().tokens.contains_key(&usize::MAX) {
            self.read_test()?;
        }
        Ok(self
            .shared
            .borrow()
            .tokens
            .get(&usize::MAX)
            .cloned()
            .unwrap_or(Null))
    }

    fn read_test(&mut self) -> Result<()> {
        let mut line = String::new();
        if self.shared.borrow_mut().reader.read_line(&mut line)? == 0 {
            return Err(
                "the PHP process of this case stopped during the step: see the PHP error above"
                    .into(),
            );
        }
        self.remember_test(
            line.strip_prefix("@ ")
                .ok_or("expected the test object of the case")?,
        )
    }

    // Serve callbacks until PHP writes another line. It is empty when PHP stopped.
    fn serve(&mut self) -> Result<String> {
        let mut line = String::new();
        loop {
            line.clear();
            self.shared.borrow_mut().reader.read_line(&mut line)?;
            if let Some(test) = line.strip_prefix("@ ") {
                self.remember_test(test)?;
                continue;
            }
            let Some(request) = line.strip_prefix("? ") else {
                return Ok(line);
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
                        self.shared.borrow_mut().input.take();
                        return Err(error);
                    }
                }
            }
            answer.push('\n');
            self.write(&answer)?;
        }
    }

    pub fn request(&mut self, binding: Option<usize>, input: &str) -> Result<Value> {
        if binding.is_some() && CATCH_PHP_ASSERTIONS.get() {
            self.write(&format!("+{input}"))?;
        } else {
            self.write(input)?;
        }
        let line = self.serve()?;
        if line.is_empty() {
            // PHP wrote why to its error output, just before this case's result.
            return Err(
                "the PHP process of this case stopped during the step: see the PHP error above"
                    .into(),
            );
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
                binding,
                code: None,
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

    // Read setup skips before writing any body request, including a file's beforeEach.
    #[allow(dead_code)]
    pub fn begin_fixture(&mut self) -> Result<()> {
        let unopened = {
            let connection = self.shared.borrow();
            (connection.lease.is_some() || connection.child.is_some())
                && !connection.tokens.contains_key(&usize::MAX)
        };
        if unopened {
            self.read_test()?;
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn before_body(&mut self) -> Result<()> {
        if self.shared.borrow().pre {
            self.fixture_phase("pre\n")?;
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn after_body(
        &mut self,
        outcome: &std::thread::Result<Result<()>>,
        keep: &[&Shared],
    ) -> Result<()> {
        #[cfg(rust_backend)]
        rust_backend::body_ended();
        if self.shared.borrow().fixture {
            // Prefix the first cleanup request (or teardown). PHP reports
            // verification errors at close, so cleanup still runs.
            fn handles(value: &Value, ids: &mut Vec<String>) {
                match value {
                    Object(id) => ids.push(id.to_string()),
                    Array(items) => {
                        for (_, item) in items {
                            handles(item, ids);
                        }
                    }
                    _ => {}
                }
            }
            let phase = match outcome {
                Ok(Ok(())) => "post ",
                Ok(Err(error)) if error.is::<Skipped>() => "skip ",
                _ => "after ",
            };
            let mut ids = Vec::new();
            for cell in keep {
                handles(&cell.borrow(), &mut ids);
            }
            if ids.is_empty() {
                self.write(phase)?;
            } else {
                self.write(&format!("{phase}@{} ", ids.join(",")))?;
            }
        }
        Ok(())
    }

    fn fixture_phase(&mut self, frame: &str) -> Result<()> {
        match self.request(None, frame)? {
            Null => Ok(()),
            reason @ Text(_) => skip_case(reason),
            _ => Err("unexpected fixture reply".into()),
        }
    }

    pub fn finish(self) -> Result<()> {
        self.finish_fixture(true)
    }

    fn finish_fixture(mut self, passed: bool) -> Result<()> {
        #[cfg(rust_backend)]
        return Ok(());
        // Laravel's tearDown runs beforeApplicationDestroyed callbacks, which may
        // be Rust closures, so run them while this side still serves callbacks.
        let result = self.request(None, if passed { "teardown\n" } else { "skipped\n" })?;
        if self.shared.borrow().child.is_none() {
            // The rest of the teardown can call them too, until the task ends.
            self.write("finish\n")?;
            if self.serve()? != "done\n" {
                // PHP wrote why to its error output, just before this case's result.
                return Err("the end of this case failed: see the PHP error above".into());
            }
        }
        let mut connection = self.shared.borrow_mut();
        let connection = &mut *connection;
        if let Some(mut child) = connection.child.take() {
            connection.input.take();
            if !child.wait()?.success() {
                return Err("service failed".into());
            }
        } else {
            // Close before the isolated supervisor opens its next FIFO.
            if !connection.persistent {
                connection.input.take();
            }
            let mut line = String::new();
            connection.reader.read_line(&mut line)?;
            if connection.persistent && line == "ready\n" {
                let channel = IdleChannel {
                    input: connection.input.take().ok_or("missing worker stream")?,
                    reader: std::mem::replace(
                        &mut connection.reader,
                        BufReader::with_capacity(0, Box::new(std::io::empty())),
                    ),
                    lease: connection.lease.take().ok_or("missing worker lease")?,
                };
                IDLE.lock()
                    .map_err(|_| "worker selection failed")?
                    .push(channel);
            } else if line != "ok\n" {
                return Err("Octane task shutdown failed".into());
            } else {
                // ok is the supervisor's last frame after waitpid. Close our reader
                // while holding the lease instead of waiting for a second FIFO EOF.
                connection.reader = BufReader::with_capacity(0, Box::new(std::io::empty()));
            }
        }
        match result {
            Null => Ok(()),
            Text(reason) => Err(Box::new(Skipped(String::from_utf8(reason)?))),
            _ => Err("unexpected teardown reply".into()),
        }
    }
}

/// This thread has no more cases. Give its PHP process back and tell the pool,
/// which starts the next binary on it.
#[allow(dead_code)]
pub fn retire_worker() {
    #[cfg(unix)]
    if std::env::var_os("UNIT_OCTANE_SHARED").is_some() {
        if let Ok(mut pool) = std::fs::File::options().write(true).open("/dev/fd/3") {
            let _ = pool.write_all(b".");
        }
        drop(IDLE.lock().ok().and_then(|mut idle| idle.pop()));
    }
}

/// Gives a slot its first order. After a case whose PHP died, the slot can still have its input open
/// from the previous writer, and close it before this order: it opens the FIFO again, so do the same.
/// One write, so that an order never arrives in part.
#[cfg(unix)]
fn send_order(path: &std::path::Path, order: &str) -> std::io::Result<std::fs::File> {
    loop {
        // This waits until the slot has its end open.
        let mut input = std::fs::File::options().write(true).open(path)?;
        match input.write_all(order.as_bytes()) {
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => continue,
            result => return result.map(|()| input),
        }
    }
}

impl Drop for Connection {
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

pub fn check_architecture(rows: &Value, rule: &str, target: &str, negative: bool) -> Result<()> {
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
            // Pest never compares a namespace with itself.
            "toUse" if row.get(&Int(8))? == text(target) => continue,
            "toUse" => {
                let Array(uses) = row.get(&Int(5))? else {
                    return Err("missing dependencies".into());
                };
                let namespace = format!("{target}\\");
                uses.iter().any(|(_,v)| matches!(v, Text(dep) if dep==target.as_bytes() || dep.starts_with(namespace.as_bytes())))
            }
            _ => match row.get(&Int(9))?.get(&text(rule))? {
                Bool(held) => held,
                _ => return Err("unsupported architecture predicate".into()),
            },
        };
        assert_ne!(
            matches, negative,
            "{class}: {rule} {target} (negated={negative})"
        );
    }
    Ok(())
}

pub fn check_preset(groups: &Value) -> Result<()> {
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
                _ => match fact {
                    Bool(held) => *held,
                    _ => return Err("unknown preset rule".into()),
                },
            };
            assert_ne!(
                found, negated,
                "{class}: {op} {targets:?} (negated={negated})"
            );
        }
    }
    Ok(())
}

pub fn local_store_unavailable() -> bool {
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
