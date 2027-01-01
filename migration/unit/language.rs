// PHP's own functions, operators and constants for the evaluator, and the classes that a test writes. Compiled
// inside backend.rs, with the application's data or without it: tests/php_functions.rs compares them with PHP.

use std::sync::Arc;

use super::answers::{list_of, property};

/// The items of a list, or a value alone, as the functions that take one or many read it.
fn each_of(given: &Value) -> Vec<Value> {
    if let Array(items) = given { items.iter().map(|(_, item)| item.clone()).collect() } else { vec![given.clone()] }
}

fn utf8(value: &Value) -> Result<String> {
    String::from_utf8(bytes_of(value)?).map_err(|_| "a text that isn't UTF-8".into())
}

// --- The code ----------------------------------------------------------------------

/// `<<<TEXT ... TEXT` at a place of the code: its tokens, and where it ends.
pub(super) fn heredoc(chars: &[char], at: usize) -> Result<(Vec<Token>, usize)> {
    let line = chars[at..].iter().position(|c| *c == '\n').ok_or("a heredoc without its lines")? + at;
    let label: String = chars[at + 3..line].iter().collect();
    let label = label.trim();
    let (raw, name) = match label.strip_prefix('\'') {
        Some(name) => (true, name.trim_end_matches('\'')),
        None => (false, label.trim_matches('"')),
    };
    // Its last line is the label, whose indentation the others lose.
    let mut lines: Vec<String> = Vec::new();
    let mut start = line + 1;
    let (indent, end) = loop {
        let stop = chars[start..].iter().position(|c| *c == '\n').map_or(chars.len(), |stop| start + stop);
        let text: String = chars[start..stop].iter().collect();
        let body = text.trim_start();
        let indent = text.chars().count() - body.chars().count();
        if body.strip_prefix(name).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')) {
            break (indent, start + indent + name.chars().count());
        }
        if stop == chars.len() {
            return Err("an unclosed heredoc".into());
        }
        lines.push(text);
        start = stop + 1;
    };
    let body = lines.iter().map(|line| line.chars().skip(indent.min(line.chars().count())).collect::<String>()).collect::<Vec<_>>().join("\n");
    if raw {
        return Ok((vec![Token::Text(body.into_bytes())], end));
    }
    // The same as a text in double quotes, where a quote stands for itself.
    let mut quoted = String::from("\"");
    let mut depth = 0;
    let letters: Vec<char> = body.chars().collect();
    for (index, letter) in letters.iter().enumerate() {
        match letter {
            '{' if depth > 0 || letters.get(index + 1) == Some(&'$') => depth += 1,
            '}' if depth > 0 => depth -= 1,
            '"' if depth == 0 => {
                // A backslash before a quote stays, unless another one takes it.
                let slashes = letters[..index].iter().rev().take_while(|c| **c == '\\').count();
                if slashes % 2 == 1 {
                    quoted.push('\\');
                }
                quoted.push('\\');
            }
            _ => {}
        }
        quoted.push(*letter);
    }
    quoted.push('"');
    Ok((tokens(&quoted)?, end))
}

/// `0`, `x41` or `u{e9}` after a backslash: its bytes, and where it ends.
pub(super) fn escape(chars: &[char], at: usize) -> Result<Option<(Vec<u8>, usize)>> {
    let digits = |from: usize, most: usize, radix: u32| chars[from.min(chars.len())..].iter().take(most).take_while(|c| c.is_digit(radix)).count();
    let (start, count, radix, end) = match chars[at] {
        'x' => {
            let count = digits(at + 1, 2, 16);
            (at + 1, count, 16, at + 1 + count)
        }
        'u' if chars.get(at + 1) == Some(&'{') => {
            let count = digits(at + 2, 8, 16);
            (at + 2, count, 16, at + 3 + count)
        }
        'u' => return Ok(None),
        _ => {
            let count = digits(at, 3, 8);
            (at, count, 8, at + count)
        }
    };
    if count == 0 {
        return Ok(None);
    }
    let number = u32::from_str_radix(&chars[start..start + count].iter().collect::<String>(), radix)?;
    if chars[at] == 'u' {
        let letter = char::from_u32(number).ok_or("a character by its number")?;
        return Ok(Some((letter.to_string().into_bytes(), end)));
    }
    // "\400" is more than a byte holds: PHP keeps the last eight bits.
    Ok(Some((vec![(number & 0xff) as u8], end)))
}

/// The values of a row that only PHP can compute, as it gave them before the cases ran (runner/datasets.php). Without
/// them, those of the name that Pest gives to the row, when it has them whole.
pub fn computed_row(test: &[u8], label: &[u8], count: i64) -> Result<Value> {
    type Tests = HashMap<String, Vec<(String, serde_json::Value, serde_json::Value)>>;
    static KNOWN: std::sync::OnceLock<Option<Tests>> = std::sync::OnceLock::new();
    let known = KNOWN.get_or_init(|| serde_json::from_slice(&std::fs::read(std::env::var_os("LARAVEL_TESTING_RS_ROWS")?).ok()?).ok());
    let (test, bytes, label) = (String::from_utf8_lossy(test), label, String::from_utf8_lossy(label));
    let file = STATE.with_borrow(|state| state.uses.iter().find_map(|class| class.strip_prefix("$file ")));
    let tests = known.as_ref().zip(file).and_then(|(known, file)| known.get(file));
    let rows = tests.and_then(|tests| tests.iter().find(|(name, ..)| *name == test)).and_then(|(_, rows, _)| rows.as_object());
    let Some(rows) = rows else {
        return row(&label).ok_or_else(|| format!("needs PHP (the rows of the data set of \"{test}\", which PHP didn't give before the cases)").into());
    };
    let of_it = rows.get(&super::rust_backend::answers::hex(bytes)).filter(|_| rows.len() as i64 == count);
    let found = of_it.ok_or_else(|| format!("The data set of \"{test}\" is not the one that was translated: run suite translate {}", file.unwrap_or_default()))?;
    match (&found[0], found[1].as_str()) {
        (_, Some(why)) => row(&label).ok_or_else(|| format!("needs PHP (the row {label} of \"{test}\", which has {why})").into()),
        (value, None) => plain_value(value).ok_or_else(|| "a row of a data set".into()),
    }
}

fn plain_value(value: &serde_json::Value) -> Option<Value> {
    Some(match value {
        serde_json::Value::Array(items) => Array(items.iter().map(|pair| Some((plain_value(&pair[0])?, plain_value(&pair[1])?))).collect::<Option<_>>()?),
        serde_json::Value::Object(given) if given.contains_key("f") => Float(given["f"].as_str()?.parse().ok()?),
        serde_json::Value::Object(given) if given.contains_key("e") => {
            let (class, value) = (given["e"][0].as_str()?, plain_value(&given["e"][1])?);
            #[cfg(rust_data)]
            let value = super::data::objects::enum_object(class, value);
            #[cfg(not(rust_data))]
            let _ = class;
            value
        }
        serde_json::Value::Object(given) => {
            let hex = given.get("x")?.as_str()?;
            Text((0..hex.len()).step_by(2).map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok()).collect::<Option<_>>()?)
        }
        plain => parse_json(plain.to_string().as_bytes())?,
    })
}

/// The values of a row by the name that Pest gives to it: `('a', 7)`.
pub fn row(name: &str) -> Option<Value> {
    let mut left = name.strip_prefix('(')?.strip_suffix(')')?;
    let mut values = Vec::new();
    loop {
        // `App\Enums\Plan Enum (Team, 'team')`: a case is its value here.
        let class = left.find(|letter: char| !letter.is_alphanumeric() && !matches!(letter, '\\' | '_')).unwrap_or(left.len());
        if let Some(case) = left[class..].strip_prefix(" Enum (") {
            let (case, rest) = case.split_once(')')?;
            let (_, value) = case.split_once(", ")?;
            let [(_, value)] = array_items(row(&format!("({value})"))?).try_into().ok()?;
            values.push(value);
            if rest.is_empty() {
                return Some(make_list(values));
            }
            left = rest.strip_prefix(", ")?;
            continue;
        }
        let end;
        if let Some(rest) = left.strip_prefix('\'') {
            let value = &rest[..rest.find('\'')?];
            // Pest cuts a long text short, writes a line's end as `\n` and leaves a quote as it is.
            if value.contains(['…', '\\']) || value.contains("...") {
                return None;
            }
            values.push(text(value));
            end = value.len() + 2;
        } else {
            end = left.find(", ").unwrap_or(left.len());
            values.push(match &left[..end] {
                "true" => Bool(true),
                "false" => Bool(false),
                "null" => Null,
                number => Int(number.parse().ok()?),
            });
        }
        left = &left[end..];
        if left.is_empty() {
            return Some(make_list(values));
        }
        left = left.strip_prefix(", ")?;
    }
}

/// The constants of PHP that don't change with its version, and those that the tests use, as PHP said.
pub(super) fn constant(name: &str) -> Option<Value> {
    let name = name.strip_prefix("PestRustUnit\\").unwrap_or(name);
    let number = match name {
        "E_ERROR" => 1,
        "ZipArchive::CREATE" => 1,
        "Imagick::NOISE_UNIFORM" => 1,
        "Imagick::NOISE_RANDOM" => 7,
        "Imagick::INTERLACE_PLANE" => 3,
        "Imagick::ORIENTATION_RIGHTTOP" => 6,
        "ZipArchive::OVERWRITE" => 8,
        "LIBXML_NOBLANKS" => 256,
        "FILTER_VALIDATE_IP" => 275,
        "FILTER_VALIDATE_INT" => 257,
        "FILTER_VALIDATE_BOOL" | "FILTER_VALIDATE_BOOLEAN" => 258,
        "FILTER_VALIDATE_EMAIL" => 274,
        "FILTER_NULL_ON_FAILURE" => 134_217_728,
        "FILTER_FLAG_IPV4" => 1_048_576,
        "FILTER_FLAG_IPV6" => 2_097_152,
        "FILTER_FLAG_NO_RES_RANGE" => 4_194_304,
        "FILTER_FLAG_NO_PRIV_RANGE" => 8_388_608,
        "E_WARNING" => 2,
        "E_PARSE" => 4,
        "E_NOTICE" => 8,
        "E_USER_ERROR" => 256,
        "E_USER_WARNING" => 512,
        "E_USER_NOTICE" => 1024,
        "E_DEPRECATED" => 8192,
        "E_USER_DEPRECATED" => 16384,
        "OPENSSL_KEYTYPE_RSA" => 0,
        "OPENSSL_KEYTYPE_EC" => 3,
        "OPENSSL_CMS_DETACHED" => 64,
        "OPENSSL_CMS_BINARY" => 128,
        "OPENSSL_ENCODING_DER" => 0,
        "OPENSSL_ENCODING_PEM" => 2,
        "OPENSSL_ALGO_SHA1" => 1,
        "OPENSSL_ALGO_SHA256" => 7,
        "OPENSSL_ALGO_SHA384" => 8,
        "OPENSSL_ALGO_SHA512" => 9,
        "ENT_COMPAT" => 2,
        "ENT_QUOTES" => 3,
        "ENT_NOQUOTES" => 0,
        "ENT_SUBSTITUTE" => 8,
        "ENT_HTML401" => 0,
        "ENT_XML1" => 16,
        "ENT_XHTML" => 32,
        "ENT_HTML5" => 48,
        "STR_PAD_LEFT" => 0,
        "STR_PAD_RIGHT" => 1,
        "STR_PAD_BOTH" => 2,
        "PREG_SPLIT_NO_EMPTY" => 1,
        "PREG_SPLIT_DELIM_CAPTURE" => 2,
        "PREG_PATTERN_ORDER" => 1,
        "PREG_SET_ORDER" => 2,
        "SORT_ASC" => 4,
        "SORT_DESC" => 3,
        "SORT_REGULAR" | "CASE_LOWER" => 0,
        "SORT_NUMERIC" | "CASE_UPPER" => 1,
        "SORT_STRING" => 2,
        "SORT_NATURAL" => 6,
        "SORT_FLAG_CASE" => 8,
        "ARRAY_FILTER_USE_KEY" => 2,
        "ARRAY_FILTER_USE_BOTH" => 1,
        "PHP_FLOAT_DIG" => 15,
        "PHP_INT_SIZE" => 8,
        "PHP_INT_MIN" => i64::MIN,
        "FILE_IGNORE_NEW_LINES" => 2,
        "FILE_SKIP_EMPTY_LINES" => 4,
        "FILE_APPEND" => 8,
        "LOCK_EX" => 2,
        "PHP_ROUND_HALF_UP" => 1,
        "MB_CASE_UPPER" => 0,
        "MB_CASE_LOWER" => 1,
        "MB_CASE_TITLE" => 2,
        _ => {
            return match name {
                "PHP_FLOAT_EPSILON" => Some(Float(f64::EPSILON)),
                "PHP_FLOAT_MAX" => Some(Float(f64::MAX)),
                "INF" => Some(Float(f64::INFINITY)),
                "NAN" => Some(Float(f64::NAN)),
                "M_PI" => Some(Float(std::f64::consts::PI)),
                _ => crate::factories::PHP_CONSTANTS.iter().find(|(known, _)| *known == name).and_then(|(_, json)| parse_json(json.as_bytes())),
            }
        }
    };
    Some(Int(number))
}

// --- Exceptions --------------------------------------------------------------------

/// PHP's own exceptions, each one with the class it extends.
const EXCEPTIONS: &[(&str, &str)] = &[
    ("Exception", ""),
    ("Error", ""),
    ("ErrorException", "Exception"),
    ("setasign\\Fpdi\\FpdiException", "Exception"),
    ("setasign\\Fpdi\\PdfParser\\PdfParserException", "setasign\\Fpdi\\FpdiException"),
    ("setasign\\Fpdi\\PdfParser\\CrossReference\\CrossReferenceException", "setasign\\Fpdi\\PdfParser\\PdfParserException"),
    (SOAP_FAULT, "Exception"),
    ("TypeError", "Error"),
    ("ValueError", "Error"),
    ("ArithmeticError", "Error"),
    ("DivisionByZeroError", "ArithmeticError"),
    ("ArgumentCountError", "TypeError"),
    ("UnhandledMatchError", "Error"),
    ("JsonException", "Exception"),
    ("League\\Flysystem\\UnableToCheckExistence", "RuntimeException"),
    ("League\\Flysystem\\UnableToListContents", "RuntimeException"),
    ("LogicException", "Exception"),
    ("PDOException", "RuntimeException"),
    ("Illuminate\\Contracts\\Filesystem\\FileNotFoundException", "Exception"),
    ("Illuminate\\Database\\QueryException", "PDOException"),
    ("BadFunctionCallException", "LogicException"),
    ("BadMethodCallException", "BadFunctionCallException"),
    ("DomainException", "LogicException"),
    ("InvalidArgumentException", "LogicException"),
    ("LengthException", "LogicException"),
    ("OutOfRangeException", "LogicException"),
    ("RuntimeException", "Exception"),
    ("Illuminate\\Database\\RecordsNotFoundException", "RuntimeException"),
    (NOT_FOUND, "Illuminate\\Database\\RecordsNotFoundException"),
    ("OutOfBoundsException", "RuntimeException"),
    ("OverflowException", "RuntimeException"),
    ("RangeException", "RuntimeException"),
    ("UnderflowException", "RuntimeException"),
    ("UnexpectedValueException", "RuntimeException"),
];

const SOAP_FAULT: &str = "SoapFault";

/// What a request that isn't valid throws.
const VALIDATION: &str = "Illuminate\\Validation\\ValidationException";

/// The exception of `findOrFail()`, which says the model and the keys that it had.
pub(super) const NOT_FOUND: &str = "Illuminate\\Database\\Eloquent\\ModelNotFoundException";

/// `->setModel()`, `->getModel()` and `->getIds()` of a ModelNotFoundException.
fn not_found(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    let property = |wanted: &str| property(properties, wanted).clone();
    Ok(Some(match (name, args) {
        ("setModel", [model, ids @ ..]) if ids.len() <= 1 => {
            let ids = match ids.first() {
                None | Some(Null) => list![],
                Some(ids @ Array(_)) => ids.clone(),
                Some(id) => list![id.clone()],
            };
            let named: Vec<String> = array_items(ids.clone()).iter().map(|(_, id)| string(id)).collect::<Result<_>>()?;
            let end = if named.is_empty() { ".".to_owned() } else { format!(" {}", named.join(", ")) };
            let message = text(&format!("No query results for model [{}]{end}", string(model)?));
            for (name, value) in [("model", model.clone()), ("ids", ids), ("message", message)] {
                set_property(target, name, value);
            }
            target.clone()
        }
        ("getModel", []) => property("model"),
        ("getIds", []) => property("ids"),
        _ => return Ok(None),
    }))
}

/// The whole name of an exception that an error of the application in Rust says without its namespace: the one of PHP itself, or
/// else the only one of the application that is called so.
pub(super) fn whole_name(class: &str) -> &str {
    if class.contains('\\') || EXCEPTIONS.iter().any(|(name, _)| *name == class) {
        return class;
    }
    let mut called = crate::factories::EXCEPTIONS.iter().map(|(name, ..)| *name).filter(|name| short(name) == class);
    match (called.next(), called.next()) {
        (Some(only), None) => only,
        _ => class,
    }
}

pub(super) fn known_parents(class: &str) -> Option<Vec<String>> {
    let class = class.trim_start_matches('\\');
    if let Some((_, parents, _)) = crate::factories::EXCEPTIONS.iter().find(|(known, ..)| *known == class) {
        return Some(std::iter::once(class).chain(parents.iter().copied()).map(str::to_owned).collect());
    }
    let mut found = Vec::new();
    let mut next = class;
    while let Some((name, parent)) = EXCEPTIONS.iter().find(|(name, _)| *name == next) {
        found.push((*name).to_owned());
        next = parent;
    }
    (!found.is_empty()).then(|| found.into_iter().chain(["Throwable".to_owned()]).collect())
}

/// The class of an exception and those it extends.
pub(super) fn parents_of(class: &str) -> Value {
    let class = class.trim_start_matches('\\');
    match known_parents(class) {
        Some(classes) => list_of(classes.iter().map(|class| text(class))),
        None => list![class, "Exception", "Throwable"],
    }
}

/// `new RuntimeException('...', 5, $previous)`: an exception whose constructor is PHP's.
pub(super) fn exception(class: &str, args: &[Value]) -> Option<Result<Value>> {
    let class = class.trim_start_matches('\\');
    if class == "Illuminate\\Database\\QueryException" {
        return failed_query(class, args).map(Ok);
    }
    // It is made of the code of SOAP and its text, and PHP gives it these properties.
    if let (SOAP_FAULT, [code @ (Text(_) | Null), message @ Text(_)]) = (class, args) {
        let mut properties = vec![("message".into(), message.clone()), ("code".into(), Int(0)), ("previous".into(), Null)];
        properties.extend([("faultstring".into(), message.clone()), ("faultcode".into(), code.clone())]);
        properties.extend(["faultcodens", "faultactor", "detail", "_name", "headerfault"].map(|name| (name.into(), Null)));
        properties.push(("lang".into(), text("en")));
        return Some(Ok(object(class, properties)));
    }
    if let Some(name) = class.strip_prefix("Symfony\\Component\\HttpKernel\\Exception\\") {
        return http_exception(class, name, args).map(Ok);
    }
    let plain = EXCEPTIONS.iter().any(|(name, _)| *name == class && *name != "ErrorException" && *name != SOAP_FAULT) || crate::factories::EXCEPTIONS.iter().any(|(name, _, plain)| *name == class && *plain);
    // PHP makes a text and a number of others, or throws, as the file declares strict types or not.
    let typed = matches!(args.first(), None | Some(Text(_))) && matches!(args.get(1), None | Some(Int(_)));
    if !plain || args.len() > 3 {
        return None;
    }
    if !typed {
        return Some(Err(format!("new {}() of a message or a code of another type", short(class)).into()));
    }
    let given = |at: usize, other: Value| args.get(at).cloned().unwrap_or(other);
    Some(Ok(object(class, vec![("message".into(), given(0, text(""))), ("code".into(), given(1, Int(0))), ("previous".into(), given(2, Null))])))
}

/// A static method of a package's class that has the short name of one of Laravel.
pub fn of_package(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    match (class.trim_start_matches('\\'), name, args) {
        // Laravel's snake(), and `_` for each hyphen.
        ("LaravelJsonApi\\Core\\Support\\Str", "underscore", [value]) => {
            let snake = super::static_call("Illuminate\\Support\\Str", "snake", vec![value.clone()])?;
            Ok(Some(text(&string(&snake)?.replace('-', "_"))))
        }
        // PhpSpreadsheet reads the clocks of the timezone that the date has.
        ("PhpOffice\\PhpSpreadsheet\\Shared\\Date", "dateTimeToExcel" | "PHPToExcel", [given]) if date_of(given).is_some() => {
            let date = string(&date_of(given).ok_or("a date")?)?;
            let time = parse_time(&date)?;
            let clock = if super::rust_backend::told_with_offset(date.as_bytes()) { there(&date, time)? } else { clock(time) };
            excel_serial(&clock).map(|serial| Some(Float(serial)))
        }
        _ => Ok(None),
    }
}

/// A moment as a sheet of Excel has it, whose calendar starts in 1900: its days, with a February 29 that 1900 never had.
fn excel_serial(clock: &laravel::time::ZonedDateTime) -> Result<f64> {
    let first = laravel::time::civil::date(1899, 12, 31);
    let days = i64::from(clock.date().since(first)?.get_days());
    if days < 1 {
        return Err("needs PHP (a date before 1900 in a sheet)".into());
    }
    let leap = i64::from(days >= 60);
    let seconds = f64::from(clock.second()) + f64::from(clock.subsec_nanosecond() / 1000) / 1e6;
    let time = (f64::from(clock.hour()) * 3600.0 + f64::from(clock.minute()) * 60.0 + seconds) / 86400.0;
    Ok((days + leap) as f64 + time)
}

/// What `DB::raw()` gives, whose SQL a query takes as it is.
pub const EXPRESSION: &str = "Illuminate\\Database\\Query\\Expression";

/// The SQL of a `DB::raw()`, or None for another value.
pub fn sql_of(value: &Value) -> Result<Option<String>> {
    let Some((class, properties)) = plain_object(value) else { return Ok(None) };
    if class != EXPRESSION {
        return Ok(None);
    }
    string(&properties.first().ok_or("an expression without its SQL")?.1).map(Some)
}

/// A query of the test's own SQL with the marks of PostgreSQL in place of PDO's, `?` or `:name`, and its values as PDO
/// sends them: each one is a text that the server reads as the type that it expects there. None where PHP doesn't say
/// which value goes where.
pub fn with_marks(sql: &str, bindings: &Value) -> Result<Option<(String, Vec<Value>)>> {
    let given = match bindings {
        Null => Vec::new(),
        Array(items) => items.clone(),
        _ => return Ok(None),
    };
    let named = given.iter().all(|(key, _)| matches!(key, Text(_))) && !given.is_empty();
    if !named && given.iter().enumerate().any(|(at, (key, _))| *key != Int(at as i64)) {
        return Ok(None);
    }
    let names: Vec<String> = given.iter().filter(|_| named).map(|(key, _)| Ok(string(key)?.trim_start_matches(':').to_owned())).collect::<Result<_>>()?;
    // A `$body$` and an escaped quote end where each version of PDO says.
    if sql.contains("\\'") || sql.contains('$') && !given.is_empty() {
        return Ok(None);
    }
    let (mut written, mut rest) = (String::new(), sql);
    let (mut marks, mut used) = (0, vec![false; names.len()]);
    while let Some(letter) = rest.chars().next() {
        let whole = |end: &str| rest[letter.len_utf8()..].find(end).map_or(rest.len(), |at| at + letter.len_utf8() + end.len());
        let taken = match letter {
            '\'' | '"' => whole(&letter.to_string()),
            '-' if rest.starts_with("--") => whole("\n"),
            '/' if rest.starts_with("/*") => whole("*/"),
            ':' if rest.starts_with("::") => 2,
            // An operator of PostgreSQL.
            '?' if rest.starts_with("??") => {
                written.push('?');
                rest = &rest[2..];
                continue;
            }
            '?' => {
                marks += 1;
                written += &format!("${marks}");
                rest = &rest[1..];
                continue;
            }
            ':' => {
                let name: String = rest[1..].chars().take_while(|letter| letter.is_ascii_alphanumeric() || *letter == '_').collect();
                if name.is_empty() {
                    1
                } else {
                    let Some(at) = names.iter().position(|known| *known == name) else { return Ok(None) };
                    used[at] = true;
                    written += &format!("${}", at + 1);
                    rest = &rest[1 + name.len()..];
                    continue;
                }
            }
            letter => letter.len_utf8(),
        };
        written += &rest[..taken];
        rest = &rest[taken..];
    }
    if named && (marks > 0 || used.contains(&false)) || !named && marks != given.len() {
        return Ok(None);
    }
    let values = given.into_iter().map(|(_, value)| {
        Ok(match value {
            Null => Null,
            Bool(value) => text(if value { "1" } else { "0" }),
            Int(_) | Float(_) | Text(_) => text(&string(&value)?),
            other => return Err(format!("needs PHP ({} in a query)", shown(&other)).into()),
        })
    });
    Ok(Some((written, values.collect::<Result<_>>()?)))
}

/// A method of a query with a `DB::raw()` in the place of a column, as the one that takes SQL: `whereIn(DB::raw('lower(name)'), $names)`
/// is `whereRaw('lower(name) in (?, ?)', $names)`. None for one without it.
pub fn raw_method(name: &str, args: &[Value]) -> Result<Option<(&'static str, Vec<Value>)>> {
    let Some(sql) = args.first().map(sql_of).transpose()?.flatten() else { return Ok(None) };
    let mark = |value: &Value, values: &mut Vec<Value>| -> Result<String> {
        Ok(match sql_of(value)? {
            Some(sql) => sql,
            None => {
                values.push(value.clone());
                "?".to_owned()
            }
        })
    };
    let mut values = Vec::new();
    let made = match (name, &args[1..]) {
        ("orderBy", rest) if rest.len() <= 1 => {
            let direction = rest.first().map_or(Ok("asc".to_owned()), string)?.to_lowercase();
            if !matches!(direction.as_str(), "asc" | "desc") {
                return Err(format!("->orderBy() with the direction {direction}").into());
            }
            return Ok(Some(("orderByRaw", vec![text(&format!("{sql} {direction}"))])));
        }
        ("orderByDesc" | "latest", []) => return Ok(Some(("orderByRaw", vec![text(&format!("{sql} desc"))]))),
        ("oldest", []) => return Ok(Some(("orderByRaw", vec![text(&format!("{sql} asc"))]))),
        ("whereNull", []) | ("where", [Null]) => format!("{sql} is null"),
        ("whereNotNull", []) | ("whereNot", [Null]) => format!("{sql} is not null"),
        ("whereIn" | "whereNotIn", [Array(among)]) => {
            let not = name == "whereNotIn";
            if among.is_empty() {
                // As the grammar of Laravel writes none.
                (if not { "1 = 1" } else { "0 = 1" }).to_owned()
            } else {
                let marks = among.iter().map(|(_, value)| mark(value, &mut values)).collect::<Result<Vec<_>>>()?;
                format!("{sql} {}in ({})", if not { "not " } else { "" }, marks.join(", "))
            }
        }
        ("where", [value]) if !matches!(value, Array(_)) => format!("{sql} = {}", mark(value, &mut values)?),
        ("where", [op, value]) if !matches!(value, Array(_)) => {
            let op = string(op)?.to_lowercase();
            match (op.as_str(), value) {
                ("=", Null) => format!("{sql} is null"),
                ("!=" | "<>", Null) => format!("{sql} is not null"),
                (_, Null) => return Err(format!("->where() of SQL with {op} null").into()),
                // The grammar of PostgreSQL compares the text of the column.
                ("like" | "not like" | "ilike" | "not ilike", _) => format!("{sql}::text {op} {}", mark(value, &mut values)?),
                ("=" | "!=" | "<>" | "<" | ">" | "<=" | ">=", _) => format!("{sql} {op} {}", mark(value, &mut values)?),
                _ => return Err(format!("->where() of SQL with {op}").into()),
            }
        }
        _ => return Err(format!("->{name}() of a DB::raw()").into()),
    };
    Ok(Some(("whereRaw", vec![text(&made), list_of(values)])))
}

/// `new HttpException(422, 'No.')`: those of Symfony, where the status or a header may come before the message.
fn http_exception(class: &str, name: &str, args: &[Value]) -> Option<Value> {
    let status = match name {
        "HttpException" => None,
        "BadRequestHttpException" => Some(400),
        "UnauthorizedHttpException" => Some(401),
        "AccessDeniedHttpException" => Some(403),
        "NotFoundHttpException" => Some(404),
        "MethodNotAllowedHttpException" => Some(405),
        "NotAcceptableHttpException" => Some(406),
        "ConflictHttpException" => Some(409),
        "GoneHttpException" => Some(410),
        "LengthRequiredHttpException" => Some(411),
        "PreconditionFailedHttpException" => Some(412),
        "UnsupportedMediaTypeHttpException" => Some(415),
        "UnprocessableEntityHttpException" => Some(422),
        "LockedHttpException" => Some(423),
        "PreconditionRequiredHttpException" => Some(428),
        "TooManyRequestsHttpException" => Some(429),
        "ServiceUnavailableHttpException" => Some(503),
        _ => return None,
    };
    let (header, rest) = match name {
        "UnauthorizedHttpException" => (Some("WWW-Authenticate"), args.get(1..)?),
        "MethodNotAllowedHttpException" => (Some("Allow"), args.get(1..)?),
        "TooManyRequestsHttpException" | "ServiceUnavailableHttpException" => (Some("Retry-After"), args.get(1..).unwrap_or_default()),
        "HttpException" => (None, args.get(1..)?),
        _ => (None, args),
    };
    let given = |at: usize, other: Value| rest.get(at).cloned().unwrap_or(other);
    // Only the first of them has its headers before its code.
    let (code, headers) = if status.is_none() { (given(3, Int(0)), given(2, list![])) } else { (given(2, Int(0)), given(3, list![])) };
    let mut headers = array_items(headers);
    if let Some((header, value)) = header.zip(args.first()) {
        let value = match value {
            Array(methods) => Some(text(&methods.iter().map(|(_, method)| string(method).ok()).collect::<Option<Vec<_>>>()?.join(", ").to_uppercase())),
            value => (value.truthy() || name == "UnauthorizedHttpException").then(|| value.clone()),
        };
        if let Some(value) = value {
            headers.retain(|(key, _)| *key != text(header));
            headers.push((text(header), value));
        }
    }
    let message = given(0, text(""));
    let status = status.map_or_else(|| args[0].clone(), Int);
    if !matches!((&message, &status), (Text(_), Int(_))) {
        return None;
    }
    Some(object(class, vec![("message".into(), message), ("code".into(), code), ("previous".into(), given(1, Null)), ("statusCode".into(), status), ("headers".into(), Array(headers))]))
}

/// `new QueryException($connection, $sql, $bindings, $previous)`, whose message is the previous one with the query.
fn failed_query(class: &str, args: &[Value]) -> Option<Value> {
    let [connection, sql, bindings, previous] = args else { return None };
    let (_, properties) = plain_object(previous)?;
    let property = |wanted: &str| properties.iter().find(|(name, _)| name == wanted).map(|(_, value)| value.clone());
    let sql = string(sql).ok()?;
    let mut parts = sql.split('?');
    let mut query = parts.next()?.to_owned();
    let mut given = super::answers::wrapped(bindings).into_iter();
    for part in parts {
        query += &given.next().map_or(Some("?".to_owned()), |value| string(&value).ok())?;
        query += part;
    }
    let message = format!("{} (Connection: {}, SQL: {query})", string(&property("message")?).ok()?, string(connection).ok()?);
    Some(object(class, vec![("message".into(), text(&message)), ("code".into(), property("code").unwrap_or(Int(0))), ("previous".into(), previous.clone())]))
}

/// A line of Laravel for a number, in the language of the application.
#[cfg(rust_data)]
fn in_language(line: &str, count: i64) -> Result<Value> {
    super::function("trans_choice", vec![text(line), Int(count)])
}

#[cfg(not(rust_data))]
fn in_language(line: &str, count: i64) -> Result<Value> {
    Ok(text(&line.replace(":count", &count.to_string())))
}

/// `ValidationException::withMessages(['email' => '...'])`: the messages of each field, and in the exception's own the first
/// one and how many more there are.
pub(super) fn of_validation(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    let (VALIDATION, "withMessages", [Array(fields)]) = (class, name, args) else { return Ok(None) };
    let (mut errors, mut all) = (Vec::new(), Vec::new());
    for (field, messages) in fields {
        // The bag of messages keeps each one once, and no field without any.
        let mut own: Vec<Value> = Vec::new();
        for message in super::answers::wrapped(messages) {
            if !matches!(message, Text(_)) {
                return Err("needs PHP (withMessages() of what is no text)".into());
            }
            if !own.contains(&message) {
                own.push(message);
            }
        }
        all.extend(own.iter().cloned());
        if !own.is_empty() {
            errors.push((field.clone(), list_of(own.into_iter())));
        }
    }
    let message = match all.split_first() {
        None => in_language("The given data was invalid.", 0)?,
        Some((first, [])) => first.clone(),
        Some((first, more)) => {
            let line = format!("(and :count more {})", if more.len() == 1 { "error" } else { "errors" });
            text(&format!("{} {}", string(first)?, string(&in_language(&line, more.len() as i64)?)?))
        }
    };
    let properties = [("message", message), ("code", Int(0)), ("previous", Null), ("errors", Array(errors)), ("status", Int(422)), ("errorBag", text("default")), ("redirectTo", Null), ("response", Null)];
    Ok(Some(object(class, properties.map(|(name, value)| (name.to_owned(), value)).into())))
}

/// The exceptions of Flysystem that a double of a disk throws, `UnableToCheckExistence::forLocation($path)`.
pub(super) fn of_flysystem(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    let (message, previous) = match (class, name, args) {
        ("League\\Flysystem\\UnableToCheckExistence", "forLocation", [path, previous @ ..]) if previous.len() <= 1 => (format!("Unable to check existence for: {}", string(path)?), previous.first().cloned().unwrap_or(Null)),
        ("League\\Flysystem\\UnableToListContents", "atLocation", [location, Bool(deep), previous]) => {
            let Some((_, properties)) = plain_object(previous) else { return Ok(None) };
            let Some((_, reason)) = properties.iter().find(|(name, _)| name == "message") else { return Ok(None) };
            let how = if *deep { "deep" } else { "shallow" };
            (format!("Unable to list contents for '{}', {how} listing\n\nReason: {}", string(location)?, string(reason)?), previous.clone())
        }
        _ => return Ok(None),
    };
    exception(class, &[text(&message), Int(0), previous]).transpose()
}

pub(super) fn thrown(value: &Value) -> Result<Box<dyn std::error::Error>> {
    let Some((class, properties)) = plain_object(value) else { return Err("throw of a dynamic exception".into()) };
    let message = properties.iter().find(|(name, _)| name == "message").map(|(_, value)| value.clone()).ok_or("throw of a dynamic exception")?;
    // One that was caught, or made in Rust, says its class apart.
    let classes = parents_of(&thrown_class(value).map_or(Ok(class), |class| string(&class))?);
    Ok(Box::new(ServiceException { binding: None, code: None, classes, message, exception: value.clone() }))
}

/// Whether `catch (A | B $error)` takes what was thrown.
pub(super) fn catches(thrown: &ServiceException, classes: &[String]) -> Result<bool> {
    let Array(actual) = &thrown.classes else { return Err("catch of an unknown exception".into()) };
    let actual: Vec<String> = actual.iter().map(|(_, class)| string(class)).collect::<Result<_>>()?;
    if classes.iter().any(|class| actual.iter().any(|one| one.trim_start_matches('\\') == class.trim_start_matches('\\'))) {
        return Ok(true);
    }
    // A class whose parents nobody wrote down may still extend one of these.
    match actual.first() {
        Some(first) if known_parents(first).is_some() => Ok(false),
        first => Err(format!("whether {} is a {}", first.map_or("the exception", |first| short(first)), classes.join(" or a ")).into()),
    }
}

pub fn caught(thrown: &ServiceException) -> Value {
    if plain_object(&thrown.exception).is_some() {
        return thrown.exception.clone();
    }
    let class = match &thrown.classes {
        Array(classes) => classes.first().and_then(|(_, class)| string(class).ok()),
        _ => None,
    };
    object(&class.unwrap_or_else(|| "Exception".to_owned()), vec![("message".into(), thrown.message.clone()), ("code".into(), Int(0)), ("previous".into(), Null)])
}

// --- The classes of the tests --------------------------------------------------------

/// A class that a test writes, `new class { ... }` or one of tests/.
#[derive(Clone, Default)]
pub(super) struct Class {
    pub(super) name: String,
    /// The class that it extends.
    pub(super) parents: Vec<String>,
    pub(super) interfaces: Vec<String>,
    pub(super) constants: Vec<(String, Expr)>,
    /// Each property: its name, whether it is static, and its default, none for a typed one without it.
    pub(super) properties: Vec<(String, bool, Option<Expr>)>,
    /// The parameters of the constructor that are properties.
    pub(super) promoted: Vec<String>,
    /// Traits of the application, whose methods are the project's helpers: `Trait->method`.
    pub(super) traits: Vec<String>,
    pub(super) methods: Vec<(String, bool, Closure)>,
    /// Its properties that are not static, in the order of its PHP.
    pub(super) declared: Vec<Member>,
}

/// What a class says of a property of its objects.
#[derive(Clone, Default)]
pub(super) struct Member {
    pub(super) name: String,
    /// `protected` or `private`: everybody reads another one.
    pub(super) hidden: &'static str,
    pub(super) readonly: bool,
    /// The type as its PHP has it, without spaces.
    pub(super) kind: String,
}

/// Who reads a property whose PHP only says who writes it, in the words that are kept of it.
const UNSAID: &str = "unsaid";

impl Member {
    /// Takes one word of what its PHP has before its name.
    pub(super) fn says(&mut self, token: &Token) {
        match token {
            Token::Name(word) => match word.to_ascii_lowercase().as_str() {
                "protected" if self.hidden.is_empty() => self.hidden = "protected",
                "private" if self.hidden.is_empty() => self.hidden = "private",
                "readonly" => self.readonly = true,
                "public" => self.hidden = "public",
                "protected" | "private" | "var" | "static" | "final" | "abstract" => {}
                // `private(set)`, which says who writes it.
                "set" if self.kind == "(" => {
                    self.kind.clear();
                    self.readonly = true;
                    self.hidden = if self.hidden == "public" { "public" } else { UNSAID };
                }
                _ => self.kind.push_str(word),
            },
            Token::Symbol(")") if self.kind.is_empty() => {}
            Token::Symbol(symbol) => self.kind.push_str(symbol),
            _ => {}
        }
    }
}

impl Class {
    /// A method that the class writes itself, with whether it is static.
    fn method(&self, name: &str) -> Option<(bool, &Closure)> {
        self.methods.iter().find(|(method, ..)| method.eq_ignore_ascii_case(name)).map(|(_, shared, function)| (*shared, function))
    }
}

thread_local! {
    static CLASSES: RefCell<Vec<Arc<Class>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn declare(mut class: Class) -> usize {
    CLASSES.with_borrow_mut(|classes| {
        class.name = format!("{}#{}", class.name, classes.len());
        classes.push(Arc::new(class));
        classes.len() - 1
    })
}

/// How many classes this case has read. When the code that it reads next adds none, no other case tells it apart: a
/// `new class` has its place among them.
pub(super) fn classes() -> usize {
    CLASSES.with_borrow(Vec::len)
}

pub(super) fn declared(index: usize) -> Arc<Class> {
    CLASSES.with_borrow(|classes| classes[index].clone())
}

/// Whether the file of the case is the test of this class of the application, which makes data for the others.
fn is_tested(name: &str) -> bool {
    let uses = STATE.with_borrow(|state| state.uses);
    let bare = |class: &str| class.strip_suffix("Service").unwrap_or(class).to_owned();
    uses.iter().filter_map(|class| class.strip_prefix("$tests ")).any(|subject| bare(short(name)) == bare(subject)) && crate::factories::TEST_CLASSES.iter().any(|(class, _)| *class == name)
}

/// The class of an object of the tests by its name, read from its PHP the first time that a case of the run asks for it.
fn class_of(name: &str) -> Result<Option<Arc<Class>>> {
    let name = name.trim_start_matches('\\');
    if !["Tests\\", "Database\\"].iter().any(|own| name.starts_with(own)) && is_tested(name) {
        return Err(format!("needs PHP ({} is the class that the test is about)", short(name)).into());
    }
    if let Some(found) = CLASSES.with_borrow(|classes| classes.iter().find(|class| class.name == name).cloned()) {
        return Ok(Some(found));
    }
    static READ: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Arc<Class>>>> = std::sync::LazyLock::new(Default::default);
    let read = || READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let known = read().get(name).cloned();
    if let Some(class) = known {
        CLASSES.with_borrow_mut(|classes| classes.push(class.clone()));
        return Ok(Some(class));
    }
    let source = crate::factories::TEST_CLASSES.iter().find(|(class, _)| *class == name).map(|(_, source)| (*source).to_owned());
    let source = match source {
        None => super::seeders::source(name)?,
        source => source,
    };
    let Some(source) = source else { return Ok(None) };
    let mut parser = Parser { tokens: tokens(&source)?, at: 0, depth: 0, returns: String::new() };
    let before = classes();
    let class = Arc::new(parser.class_body(name).map_err(|error| format!("needs PHP (the class {}: {error})", short(name)))?);
    if classes() == before {
        read().insert(name.to_owned(), class.clone());
    }
    CLASSES.with_borrow_mut(|classes| classes.push(class.clone()));
    Ok(Some(class))
}

pub(super) fn constructor(class: &Class) -> Option<Closure> {
    class.method("__construct").map(|(_, function)| function.clone())
}

/// The class and those that it extends, up to one that is not of the tests.
fn lineage(class: &Arc<Class>) -> Result<Vec<Arc<Class>>> {
    let mut found = vec![class.clone()];
    while let Some(parent) = found.last().and_then(|last| last.parents.first().cloned()) {
        match class_of(&parent)? {
            Some(parent) => found.push(parent),
            None => break,
        }
    }
    Ok(found)
}

/// What the properties of an object start with, those of its parents under its own.
fn property_values(class: &Arc<Class>) -> Result<Vec<(String, Value)>> {
    let mut found: Vec<(String, Value)> = Vec::new();
    for class in lineage(class)?.iter().rev() {
        if class.parents.iter().any(|parent| parent.trim_start_matches('\\') == super::seeders::SEEDER) {
            found.extend([("container".to_owned(), Null), ("command".to_owned(), Null)]);
        }
        for (name, value) in own_values(class)? {
            set_entry(&mut found, name, value);
        }
    }
    Ok(found)
}

/// Gives a column or a property its value, in the place that it had if it had one.
pub(super) fn set_entry(entries: &mut Vec<(String, Value)>, name: String, value: Value) {
    match entries.iter_mut().find(|(known, _)| *known == name) {
        Some(entry) => entry.1 = value,
        None => entries.push((name, value)),
    }
}

fn own_values(class: &Class) -> Result<Vec<(String, Value)>> {
    class.properties.iter().filter(|(_, shared, _)| !shared).filter_map(|(name, _, default)| default.as_ref().map(|default| Ok((name.clone(), Scope { locals: Vec::new() }.eval(default)?)))).collect()
}

/// An object of a class of the tests.
pub(super) fn instance(class: &Arc<Class>, args: Vec<Value>, _outside: &[(String, Value)]) -> Result<Value> {
    // The methods and the state that a parent has are PHP's, or the application's.
    let lineage = lineage(class)?;
    if let Some(parent) = lineage.last().and_then(|last| last.parents.first()) {
        if parent.trim_start_matches('\\') == REQUEST_FACTORY {
            let given = |at: usize| args.get(at).cloned().unwrap_or_else(|| list![]);
            return Ok(object(&class.name, ["attributes", "without", "hooks"].into_iter().enumerate().map(|(at, name)| (name.to_owned(), given(at))).chain(property_values(class)?).collect()));
        }
        // The double of a class that the application in Rust has a place for: `Converter::double`, `Converter::instance`.
        let doubled = super::doubles::place(parent).is_some();
        let extended = extended(parent);
        if !doubled && extended.is_none() && !super::seeders::is_framework(parent) {
            // The project may make it: a double that stands for something the application in Rust has too.
            #[cfg(rust_data)]
            if let Some(helper) = helper(&format!("{}::__construct", short(&class.name))) {
                return helper(args);
            }
            let Some(outline) = outline(parent)? else {
                return Err(format!("needs PHP (a class of the test that is a {0}, without a helper: `{0}::extended` gets each object of it, `{0}::double` the one that the test gives to the container)", short(parent)).into());
            };
            return of_outline(&lineage, &outline, args, false);
        }
        if let Some(extended) = extended {
            let own = lineage.iter().find(|class| class.method("__construct").is_some());
            // A constructor of its own says what goes to that of the parent, if anything does.
            let arguments = if own.is_some() { list![] } else { list_of(args.iter().cloned()) };
            let this = object(&class.name, std::iter::once(("arguments".to_owned(), arguments)).chain(property_values(class)?).collect());
            if let Some(own) = own {
                construct(own, &this, args)?;
            }
            extended(vec![this.clone()])?;
            return Ok(this);
        }
        let is_made = |outline: &Outline| outline.more.is_empty() || lineage.iter().any(|class| class.method("__construct").is_some());
        if let Some(outline) = outline(parent)?.filter(is_made) {
            return of_outline(&lineage, &outline, args, true);
        }
    }
    let this = object(&class.name, property_values(class)?);
    if let Some(class) = lineage.iter().find(|class| class.method("__construct").is_some()) {
        construct(class, &this, args)?;
    }
    Ok(this)
}

/// What an object of a class of the tests has from the class of the application that it extends. Its methods are not in
/// it: the application in Rust has them, and no PHP of the application runs here.
struct Outline {
    class: Arc<Class>,
    /// What its constructor does, when it does more than keep what it gets.
    more: &'static str,
    line: &'static [&'static str],
    members: &'static [&'static str],
}

fn outline(name: &str) -> Result<Option<Outline>> {
    let name = name.trim_start_matches('\\');
    let Some((name, source, more, line, members)) = crate::factories::OUTLINES.iter().find(|(class, ..)| *class == name).copied() else { return Ok(None) };
    let mut parser = Parser { tokens: tokens(source)?, at: 0, depth: 0, returns: String::new() };
    let class = parser.class_body(name).map_err(|error| format!("needs PHP (the class {}: {error})", short(name)))?;
    Ok(Some(Outline { class: Arc::new(class), more, line, members }))
}

/// The class of the application that the class of this object extends, when only its outline is here.
fn outline_of(class: &str) -> Result<Option<Outline>> {
    let Some(class) = class_of(class)? else { return Ok(None) };
    match lineage(&class)?.last().and_then(|last| last.parents.first()) {
        Some(parent) if extended(parent).is_none() => outline(parent),
        _ => Ok(None),
    }
}

/// An object of a class of the tests that extends one of the application without a helper for it. What the test writes
/// of it runs. Only the one of a class that the project has a place for goes to the application: see `unplaced()`.
fn of_outline(lineage: &[Arc<Class>], outline: &Outline, args: Vec<Value>, placed: bool) -> Result<Value> {
    let class = &lineage[0];
    let mut values = own_values(&outline.class)?;
    for (name, value) in property_values(class)? {
        set_entry(&mut values, name, value);
    }
    let this = object(&class.name, values);
    if !placed {
        UNPLACED.with_borrow_mut(|unplaced| unplaced.push(class.name.clone()));
    }
    match lineage.iter().find(|class| class.method("__construct").is_some()) {
        Some(own) => construct(own, &this, args)?,
        None => of_outlined_constructor(outline, &this, args)?,
    };
    Ok(this)
}

fn of_outlined_constructor(outline: &Outline, this: &Value, args: Vec<Value>) -> Result<Value> {
    let name = short(&outline.class.name);
    if !outline.more.is_empty() {
        return Err(format!("needs PHP (the constructor of {name}, which {}: a helper `{name}::extended` gets the object of the test in its place)", outline.more).into());
    }
    if outline.class.method("__construct").is_some() { construct(&outline.class, this, args) } else { Ok(Null) }
}

/// Why an object of a class of the tests has no such method or `$property`: the class of the application that it extends
/// has it.
pub(super) fn of_outlined(class: &str, member: &str) -> Result<Option<String>> {
    let Some(outline) = outline_of(class)? else { return Ok(None) };
    let is_it = |known: &&&str| if member.starts_with('$') { **known == member } else { known.trim_start_matches("::").eq_ignore_ascii_case(member) };
    let Some(known) = outline.members.iter().find(is_it) else { return Ok(None) };
    let (class, parent) = (short(class), short(&outline.class.name));
    Ok(Some(match known.strip_prefix("::") {
        _ if known.starts_with('$') => format!("needs PHP (->{} of a {class}, which {parent} gives a value: a helper `{parent}::extended` gets the object and can set it)", &known[1..]),
        Some(known) => format!("needs PHP ({parent}::{known}(), which {class} doesn't write: a helper `{parent}::{known}`)"),
        None => format!("needs PHP (->{known}() of {parent}, which {class} doesn't write: a helper `{parent}->{known}`, and `{parent}::extended` to say that it takes such an object)"),
    }))
}

thread_local! {
    /// The classes of the tests whose objects this case made with no more than the outline of their parent.
    static UNPLACED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Why a helper of the project can't get these values, or run with what the test gave to the container: one of them is,
/// or has, an object of the tests over a class of the application, and nothing says that the helper looks at what the
/// test writes instead. It would answer for a method that the test replaced.
pub(super) fn unplaced(helper: &str, args: &[Value]) -> Option<String> {
    let classes = UNPLACED.with_borrow(Clone::clone);
    if classes.is_empty() {
        return None;
    }
    fn found(value: &Value, classes: &[String], seen: &mut Vec<Value>) -> Option<String> {
        if let Array(items) = value {
            return items.iter().find_map(|(_, item)| found(item, classes, seen));
        }
        let (class, properties) = plain_object(value)?;
        if classes.contains(&class) {
            return Some(class);
        }
        if seen.contains(value) {
            return None;
        }
        seen.push(value.clone());
        properties.iter().find_map(|(_, item)| found(item, classes, seen))
    }
    let bound: Vec<Value> = STATE.with_borrow(|state| state.bound.iter().map(|(_, value)| value.clone()).collect());
    let class = args.iter().chain(&bound).find_map(|value| found(value, &classes, &mut Vec::new()))?;
    let parent = outline_of(&class).ok().flatten().map_or_else(String::new, |outline| short(&outline.class.name).to_owned());
    Some(format!("needs PHP ({helper} with a {} of the test, which writes methods of {parent}: a helper `{parent}::double` or `{parent}::extended` says that the application in Rust takes it)", short(&class)))
}

/// The helper `Scoring::extended` of a project, which gets each object of a class of the tests that extends its
/// Scoring. The methods that the class writes are the ones of the test, and the rest is answered by the helpers of
/// Scoring. The project has to say it: a helper that calls the application in Rust and doesn't look at what the class
/// writes instead (`overrides()`) would answer for a method that the test replaced.
fn extended(parent: &str) -> Option<super::rust_backend::Helper> {
    super::rust_backend::place_of(&format!("{}::extended", short(parent)))
}

/// Whether the class of this object, one of the tests, writes the method itself.
pub fn overrides(target: &Value, name: &str) -> Result<bool> {
    let Some((class, _)) = plain_object(target) else { return Ok(false) };
    let Some(class) = class_of(&class)? else { return Ok(false) };
    Ok(lineage(&class)?.iter().any(|class| class.method(name).is_some()))
}

/// `clone $value`: an object with the same properties. One that stands for something kept elsewhere, and one of a package,
/// which may say how it is copied, needs PHP.
pub(super) fn copy(value: &Value) -> Result<Value> {
    let Object(_) = value else { return Ok(value.clone()) };
    let Some((class, properties)) = plain_object(value) else { return Err(format!("needs PHP (a clone of {})", shown(value)).into()) };
    let name = class.trim_start_matches('\\');
    let is_plain = matches!(name, "stdClass" | "ArrayObject" | "Illuminate\\Foundation\\Application" | "Illuminate\\Support\\Fluent") || name.starts_with("Illuminate\\JsonSchema\\Types\\");
    let is_own = || -> Result<bool> {
        #[cfg(rust_data)]
        if let Some(path) = name.strip_prefix("App\\") {
            let source = std::fs::read_to_string(format!("{}/app/{}.php", crate::app_facts::ROOT, path.replace('\\', "/")));
            return Ok(source.is_ok_and(|source| !source.contains("__clone")));
        }
        Ok(class_of(name)?.is_some() && !overrides(value, "__clone")?)
    };
    if is_plain || is_own()? { Ok(object(&class, properties)) } else { Err(format!("needs PHP (a clone of a {name})").into()) }
}

/// The constructor that this class writes, on an object of it or of one that extends it.
fn construct(class: &Class, this: &Value, args: Vec<Value>) -> Result<Value> {
    let function = constructor(class).ok_or("a constructor")?;
    for (index, param) in function.params.iter().enumerate().filter(|(_, param)| class.promoted.contains(&param.name)) {
        let value = match (args.get(index), &param.default) {
            (Some(value), _) => value.clone(),
            (None, Some(default)) => Scope { locals: Vec::new() }.eval(default)?,
            (None, None) => return Err(format!("{} needs ${}", short(&class.name), param.name).into()),
        };
        set_property(this, &param.name, value);
    }
    bound(class, function, this, args)
}

/// The class that one of the tests extends.
pub(super) fn parent_of(class: &str) -> Option<String> {
    class_of(class).ok()??.parents.first().cloned()
}

/// `Parent::method()`, as `parent::method()` is written, in a method of an object: on that object.
pub(super) fn of_parent(this: &Value, class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((actual, _)) = plain_object(this) else { return Ok(None) };
    if !is_kind(&actual, class) && actual != class.trim_start_matches('\\') {
        return Ok(None);
    }
    let Some(class) = class_of(class)? else {
        if extended(class).is_none() {
            let is_construct = name.eq_ignore_ascii_case("__construct");
            return match outline(class)? {
                Some(outline) if is_construct => of_outlined_constructor(&outline, this, args.to_vec()).map(Some),
                _ if helper(&format!("{}->{name}", short(class))).is_some() => Ok(None),
                _ => of_outlined(&actual, name)?.map_or(Ok(None), |why| Err(why.into())),
            };
        }
        if name.eq_ignore_ascii_case("__construct") {
            set_property(this, "arguments", list_of(args.iter().cloned()));
            return Ok(Some(Null));
        }
        return of_extended(this, class, name, args);
    };
    for class in lineage(&class)? {
        if let Some((shared, function)) = class.method(name) {
            return match (shared, name.eq_ignore_ascii_case("__construct")) {
                (true, _) => Ok(None),
                (_, true) => construct(&class, this, args.to_vec()).map(Some),
                _ => bound(&class, function.clone(), this, args.to_vec()).map(Some),
            };
        }
    }
    Ok(None)
}

/// What the helper of the project for a method of the application's class answers of an object that extends it.
fn of_extended(this: &Value, parent: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    match helper(&format!("{}->{name}", short(parent))).filter(|_| extended(parent).is_some()) {
        Some(helper) => helper(std::iter::once(this.clone()).chain(args.iter().cloned()).collect()).map(Some),
        None => Ok(None),
    }
}

/// The variable of a method, and of the closures in it, that says whose code it is.
pub(super) const WITHIN: &str = "\0within";

fn bound(class: &Class, mut function: Closure, this: &Value, args: Vec<Value>) -> Result<Value> {
    function.captured = vec![("this".to_owned(), this.clone()), (WITHIN.to_owned(), text(&class.name))];
    invoke(&kept(function), args)
}

/// A function as a value that can be called.
pub(super) fn kept(function: Closure) -> Value {
    STATE.with_borrow_mut(|state| {
        state.closures.push(function);
        Callback(CLOSURES + state.closures.len() - 1)
    })
}

const CURSOR: &str = "Illuminate\\Pagination\\Cursor";

pub(super) fn new_of_test(class: &str, args: &[Value]) -> Result<Option<Value>> {
    // A class of the tests over one of the application: the project says what the object is.
    if let Some(helper) = helper(&format!("{}::__construct", short(class))).filter(|_| crate::factories::TEST_CLASSES.iter().any(|(own, _)| *own == class.trim_start_matches('\\'))) {
        return helper(args.to_vec()).map(Some);
    }
    if let (CURSOR, [parameters @ Array(_)] | [parameters @ Array(_), _]) = (class.trim_start_matches('\\'), args) {
        let next = args.get(1).cloned().unwrap_or(Bool(true));
        return Ok(Some(object(CURSOR, vec![("parameters".into(), parameters.clone()), ("next".into(), next)])));
    }
    if let (HTML, [] | [Text(_)]) = (class.trim_start_matches('\\'), args) {
        return Ok(Some(object(HTML, vec![("html".into(), args.first().cloned().unwrap_or_else(|| text("")))])));
    }
    if let (tools::REQUEST, [] | [Array(_)]) = (class.trim_start_matches('\\'), args) {
        return Ok(Some(object(tools::REQUEST, vec![("arguments".into(), args.first().cloned().unwrap_or_else(|| list![]))])));
    }
    if let ("ArrayObject", [] | [Array(_)]) = (class.trim_start_matches('\\'), args) {
        return Ok(Some(object("ArrayObject", vec![("storage".into(), args.first().cloned().unwrap_or_else(|| Array(Vec::new())))])));
    }
    let Some(class) = class_of(class)? else { return Ok(None) };
    instance(&class, args.to_vec(), &[]).map(Some)
}

/// `resolve(Scoring::class)` or `new Scoring($rates)` of a class of the application that the project has helpers for:
/// each helper of its methods, `Scoring->score`, gets the object first, with what the constructor took as its
/// `arguments`. A helper `Scoring::__construct` makes the object instead.
pub(super) fn of_application(class: &str, args: &[Value]) -> Result<Option<Value>> {
    if info(class).is_ok() {
        return Ok(None);
    }
    if let Some(helper) = helper(&format!("{}::__construct", short(class))) {
        return helper(args.to_vec()).map(Some);
    }
    let method = format!("{}->", short(class));
    let known = super::rust_backend::helpers().iter().any(|(name, _)| name.starts_with(&method));
    Ok(known.then(|| object(class.trim_start_matches('\\'), vec![("arguments".into(), list_of(args.iter().cloned()))])))
}

/// The object that Laravel's container makes of a class of the tests: what `given` names, the default of the rest,
/// and a service for each class. One of the application has only what the helpers of the project give it: anything
/// else that is asked of it needs PHP.
pub(super) fn injected(class: &str, given: &[(Value, Value)]) -> Result<Option<Value>> {
    if class_of(class)?.is_none() {
        return Ok(None);
    }
    let params = parameters(class, "__construct").map(|made| made.params).unwrap_or_default();
    let given = |_, name: &str| given.iter().find(|(known, _)| *known == text(name)).map(|(_, value)| value.clone());
    new_of_test(class, &container_args(&params, &given, short(class))?)
}

/// The arguments with which the container calls `what`: those that `given` has by their place and name, the default of
/// the rest, and a service for each class.
pub(super) fn container_args(params: &[Param], given: &dyn Fn(usize, &str) -> Option<Value>, what: &str) -> Result<Vec<Value>> {
    let arg = |(index, param): (usize, &Param)| match (given(index, &param.name), &param.default) {
        (Some(value), _) => Ok(value),
        (None, Some(default)) => Scope { locals: Vec::new() }.eval(default),
        (None, None) => of_container(&param.kind)?.ok_or_else(|| format!("{what} needs ${}", param.name).into()),
    };
    params.iter().enumerate().map(arg).collect()
}

/// What the container gives to a parameter of this type: nothing for one that is no class.
fn of_container(kind: &str) -> Result<Option<Value>> {
    let kind = kind.trim_start_matches('\\');
    if !kind.contains('\\') {
        return Ok(None);
    }
    if let Some(bound) = super::doubles::resolved(kind) {
        return Ok(Some(bound));
    }
    #[cfg(rust_data)]
    if kind == super::packages::REGISTRAR {
        return Ok(Some(super::packages::registrar()));
    }
    Ok(Some(match injected(kind, &[])? {
        Some(made) => made,
        None => of_application(kind, &[])?.unwrap_or_else(|| object(kind, Vec::new())),
    }))
}

/// The classes that say what an object of the tests has, from the first parent to its own, when they are all here.
fn whole_lineage(class: &str) -> Result<Option<Vec<Arc<Class>>>> {
    let Some(class) = class_of(class)? else { return Ok(None) };
    let mut classes = lineage(&class)?;
    if classes.last().is_some_and(|last| !last.parents.is_empty()) {
        match outline_of(&class.name)? {
            Some(outline) => classes.push(outline.class),
            None => return Ok(None),
        }
    }
    // A trait that is not in the class has properties and methods that nobody wrote down here.
    if classes.iter().any(|class| !class.traits.is_empty()) {
        return Ok(None);
    }
    classes.reverse();
    Ok(Some(classes))
}

/// `get_object_vars($object)` of a class of the tests: the properties that the code of `within` reads, in the order that
/// PHP gives them in. None for another object.
pub(super) fn object_vars(value: &Value, within: Option<&str>) -> Result<Option<Value>> {
    let Some((name, properties)) = plain_object(value) else { return Ok(None) };
    let Some(classes) = whole_lineage(&name)? else { return Ok(None) };
    // A parent's own property and one of its child with the same name are two, and the object has one here.
    let is_twice = |at: usize, member: &Member| member.hidden == "private" && classes.iter().enumerate().any(|(other, class)| other != at && class.declared.iter().any(|one| one.name == member.name));
    let mut order: Vec<(&str, &Member)> = Vec::new();
    for (at, class) in classes.iter().enumerate() {
        for member in &class.declared {
            if is_twice(at, member) || member.hidden == UNSAID {
                let why = if member.hidden == UNSAID { "whose readers its class doesn't say" } else { "which a parent has too" };
                return Err(format!("needs PHP (get_object_vars() of a {}: the property ${}, {why})", short(&name), member.name).into());
            }
            match order.iter_mut().find(|(_, known)| known.name == member.name) {
                Some(known) => *known = (&class.name, member),
                None => order.push((&class.name, member)),
            }
        }
    }
    let related = |class: &str| within.is_some_and(|within| within == class || is_kind(within, class) || is_kind(class, within));
    let is_seen = |class: &str, member: &Member| match member.hidden {
        "private" => within == Some(class),
        "protected" => related(class),
        _ => true,
    };
    let mut found = Vec::new();
    for (class, member) in &order {
        if let Some((_, value)) = properties.iter().find(|(name, _)| *name == member.name).filter(|_| is_seen(class, member)) {
            #[cfg(rust_data)]
            super::data::objects::read(Some(&format!("enum:{}", member.kind.trim_start_matches(['?', '\\']))).filter(|_| super::data::objects::is_enum(&member.kind)).map(String::as_str), value);
            found.push((text(&member.name), value.clone()));
        }
    }
    // One that the object got without a declaration.
    let others = properties.iter().filter(|(name, _)| !order.iter().any(|(_, member)| member.name == *name));
    for (name, value) in others {
        found.push((array_key(&text(name))?, value.clone()));
    }
    Ok(Some(Array(found)))
}

/// Whether a class of the tests has a method, its parents' with it. None when a part of it is not here.
pub(super) fn has_method(class: &str, name: &str) -> Result<Option<bool>> {
    let Some(found) = class_of(class)? else { return Ok(None) };
    let classes = lineage(&found)?;
    let above = outline_of(&found.name)?;
    let of_outline = above.as_ref().is_some_and(|outline| outline.members.iter().any(|known| !known.contains('$') && known.trim_start_matches("::").eq_ignore_ascii_case(name)));
    if of_outline || classes.iter().any(|class| class.method(name).is_some()) {
        return Ok(Some(true));
    }
    let is_whole = classes.iter().all(|class| class.traits.is_empty()) && (above.is_some() || classes.last().is_some_and(|last| last.parents.is_empty()));
    Ok(is_whole.then_some(false))
}

/// The class of an exception that the test made or caught.
fn thrown_class(value: &Value) -> Option<Value> {
    let (class, properties) = plain_object(value)?;
    (class == "Throwable").then(|| properties.into_iter().find(|(name, _)| name == "class").map(|(_, class)| class))?
}

/// The interfaces of PHP that say nothing more of a class, and those that make it a Traversable.
const INTERFACES: [&str; 6] = ["Countable", "ArrayAccess", "JsonSerializable", "Stringable", "Serializable", "Traversable"];
const ITERATORS: [&str; 2] = ["Iterator", "IteratorAggregate"];

pub(super) fn is_kind(actual: &str, class: &str) -> bool {
    kind_of(actual, class) == Some(true)
}

/// Whether the tests, or the seeders of the application, have the PHP of the class.
pub(super) fn is_written(class: &str) -> bool {
    !matches!(class_of(class), Ok(None))
}

/// Whether a class is, extends or implements another one. None when nobody wrote down what one of its parents is.
pub(super) fn kind_of(actual: &str, class: &str) -> Option<bool> {
    let (actual, class) = (actual.trim_start_matches('\\'), class.trim_start_matches('\\'));
    if matches!((actual, short(class)), (STRINGABLE, "Stringable" | "JsonSerializable" | "ArrayAccess") | (HTML, "Stringable" | "Htmlable") | (tools::TEXT | tools::STRUCTURED, "Stringable" | "Content"))
        || (actual, class) == (tools::STRUCTURED, tools::TEXT) {
        return Some(true);
    }
    if actual == generators::GENERATOR {
        return Some(matches!(class, "Generator" | "Iterator" | "Traversable"));
    }
    let known = known_parents(actual);
    if known.as_ref().is_some_and(|parents| parents.iter().any(|parent| parent == class)) {
        return Some(true);
    }
    if actual == "Laravel\\Ai\\AnonymousAgent" && matches!(class, "Laravel\\Ai\\Contracts\\Agent" | "Laravel\\Ai\\Contracts\\Conversational" | "Laravel\\Ai\\Contracts\\HasTools") {
        return Some(true);
    }
    let Ok(Some(found)) = class_of(actual) else {
        if let Some((.., line, _)) = crate::factories::OUTLINES.iter().find(|(known, ..)| *known == actual) {
            return Some(line.contains(&class));
        }
        #[cfg(rust_data)]
        if let Some(line) = super::data::class_line(actual).filter(|line| !line.is_empty()) {
            return Some(line.iter().any(|one| one.trim_start_matches('\\') == class));
        }
        if ITERATORS.contains(&actual) {
            return Some(class == "Traversable");
        }
        let is_known = known.is_some() || INTERFACES.contains(&actual) || [super::seeders::SEEDER, super::seeders::WITHOUT_EVENTS].contains(&actual);
        return is_known.then_some(false);
    };
    // PHP gives the interface to whoever has the method.
    if class == "Stringable" && found.method("__toString").is_some() {
        return Some(true);
    }
    let mut answer = Some(false);
    for parent in found.parents.iter().chain(&found.interfaces) {
        let parent = parent.trim_start_matches('\\');
        match if parent == class { Some(true) } else { kind_of(parent, class) } {
            Some(true) => return Some(true),
            Some(false) => {}
            None => answer = None,
        }
    }
    answer
}

/// Whether the methods of Throwable may be those of the class: not of one of the tests that extends no exception.
fn may_be_thrown(class: &str) -> bool {
    let Ok(Some(found)) = class_of(class) else { return true };
    let Ok(lineage) = lineage(&found) else { return true };
    known_parents(class).is_some() || lineage.last().and_then(|last| last.parents.first()).is_some_and(|parent| known_parents(parent).is_some())
}

/// A method of an object that a test wrote the class of, or of an exception.
pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    if class == STRINGABLE {
        return of_stringable(&properties[0].1, name, args).map(Some);
    }
    if class == HTML {
        return match (name, args) {
            ("toHtml" | "__toString", []) => Ok(Some(properties[0].1.clone())),
            ("isEmpty" | "isNotEmpty", []) => Ok(Some(Bool(string(&properties[0].1)?.is_empty() == (name == "isEmpty")))),
            _ => Err(format!("needs PHP (->{name}() of an HtmlString)").into()),
        };
    }
    if let Some(answer) = tools::method(&class, &properties, name, args)? {
        return Ok(Some(answer));
    }
    if class == generators::GENERATOR {
        return Err(format!("needs PHP (->{name}() of a generator: it is walked here, in a foreach or with iterator_to_array())").into());
    }
    if class == CURSOR {
        let [(_, Array(parameters)), (_, next)] = properties.as_slice() else { return Ok(None) };
        return Ok(Some(match (name, args) {
            // Laravel's own base64 for addresses, of the parameters and of which way the cursor goes.
            ("encode", []) => {
                let mut items = parameters.clone();
                items.push((text("_pointsToNextItems"), next.clone()));
                let json = bytes_of(&super::rust_backend::function("json_encode", vec![Array(items)])?)?;
                text(&super::rust_backend::base64_encode(&json).replace('+', "-").replace('/', "_").replace('=', ""))
            }
            _ => return Err(format!("needs PHP (->{name}() of a cursor)").into()),
        }));
    }
    if class == "ArrayObject" {
        let mut storage = properties[0].1.clone();
        return Ok(Some(match (name, args) {
            ("getArrayCopy", []) => storage,
            ("count", []) => Int(array_items(storage).len() as i64),
            ("append", [value]) => {
                append(&mut storage, value.clone())?;
                set_property(target, "storage", storage);
                Null
            }
            ("exchangeArray", [new @ Array(_)]) => {
                set_property(target, "storage", new.clone());
                storage
            }
            _ => return Err(format!("needs PHP (->{name}() of an ArrayObject)").into()),
        }));
    }
    if class == NOT_FOUND {
        if let Some(value) = not_found(target, &properties, name, args)? {
            return Ok(Some(value));
        }
    }
    if let ("getMessage" | "getCode" | "getPrevious", [], true) = (name, args, may_be_thrown(&class)) {
        let property = name[3..].to_ascii_lowercase();
        return Ok(properties.into_iter().find(|(key, _)| *key == property).map(|(_, value)| value));
    }
    // The messages by field, which a helper gives as the property of the same name.
    if class.trim_start_matches('\\') == VALIDATION && name == "errors" && args.is_empty() {
        return Ok(properties.into_iter().find(|(key, _)| key == "errors").map(|(_, value)| value));
    }
    // Of an exception of Symfony that the test made.
    if let ("getStatusCode" | "getHeaders", [], true) = (name, args, class.starts_with("Symfony\\Component\\HttpKernel\\Exception\\")) {
        let property = if name == "getHeaders" { "headers" } else { "statusCode" };
        return Ok(properties.into_iter().find(|(key, _)| key == property).map(|(_, value)| value));
    }
    let name_of = class;
    let Some(class) = class_of(&name_of)? else { return super::seeders::method(target, &name_of, name, args) };
    let lineage = lineage(&class)?;
    for class in &lineage {
        if let Some((shared, function)) = class.method(name) {
            if shared {
                return static_method(&class.name, name, args);
            }
            let value = bound(class, function.clone(), target, args.to_vec())?;
            #[cfg(rust_data)]
            super::data::objects::declares(name, &function.returns, &value);
            return Ok(Some(value));
        }
        if let Some(helper) = class.traits.iter().find_map(|used| helper(&format!("{}->{name}", short(used)))) {
            return helper(std::iter::once(target.clone()).chain(args.iter().cloned()).collect()).map(Some);
        }
    }
    if let Some(parent) = lineage.last().and_then(|last| last.parents.first()) {
        if let Some(value) = of_extended(target, parent, name, args)? {
            return Ok(Some(value));
        }
        if let Some(why) = of_outlined(&class.name, name)? {
            return Err(why.into());
        }
    }
    if makes_requests(&class) {
        return request_factory(target, &properties, name, args).map(Some);
    }
    super::seeders::method(target, &class.name, name, args)
}

/// A static method that a class of the tests has from its parent.
pub(super) fn static_method(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some(answer) = tools::static_call(class.trim_start_matches('\\'), name, args)? {
        return Ok(Some(answer));
    }
    let Some(found) = class_of(class)? else {
        // FormRequest::factory(), which the package adds: the factory of the tests has the name of the request.
        // The package leaves out `App\Http\Requests`, where the requests are.
        if name != "factory" || !args.is_empty() {
            return Ok(None);
        }
        let class = class.trim_start_matches('\\');
        // The one that the request names in its `$factory`.
        if let Some((_, factory)) = crate::factories::REQUEST_FACTORIES.iter().find(|(request, _)| *request == class) {
            return static_method(factory, "new", &[]);
        }
        for own in [class, class.strip_prefix("App\\Http\\Requests\\").unwrap_or(class)] {
            let own = format!("\\{own}Factory");
            // The nearest to the root of the factories, when a folder deeper has the same names.
            let mut factories: Vec<_> = crate::factories::TEST_CLASSES.iter().filter(|(known, _)| known.ends_with(&own)).collect();
            factories.sort_by_key(|(known, _)| known.len());
            for (factory, _) in factories {
                if class_of(factory)?.is_some_and(|factory| makes_requests(&factory)) {
                    return static_method(factory, "new", &[]);
                }
            }
        }
        return Ok(None);
    };
    if let Some((class, function)) = lineage(&found)?.iter().find_map(|class| class.method(name).filter(|(shared, _)| *shared).map(|(_, function)| (class.name.clone(), function.clone()))) {
        let value = invoke(&kept(Closure { captured: vec![(WITHIN.to_owned(), text(&class))], ..function.clone() }), args.to_vec())?;
        #[cfg(rust_data)]
        super::data::objects::declares(name, &function.returns, &value);
        return Ok(Some(value));
    }
    if name == "new" && makes_requests(&found) && args.len() <= 1 {
        let made = instance(&found, Vec::new(), &[])?;
        let given = match args.first() {
            None => list![],
            Some(given @ Array(_)) => given.clone(),
            // The same factory again.
            Some(other) => return Ok(Some(other.clone())),
        };
        let made = method(&made, "state", &[given])?.ok_or("a request factory")?;
        return method(&made, "configure", &[]);
    }
    Ok(None)
}

// --- The request factories of worksome/request-factories ------------------------------

const REQUEST_FACTORY: &str = "Worksome\\RequestFactories\\RequestFactory";

fn makes_requests(class: &Class) -> bool {
    class.parents.iter().any(|parent| parent.trim_start_matches('\\') == REQUEST_FACTORY || class_of(parent).ok().flatten().is_some_and(|parent| makes_requests(&parent)))
}

/// What the package's RequestFactory does: each change is another factory, and create() gives the data of the request.
fn request_factory(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let part = |wanted: &str| properties.iter().find(|(name, _)| name == wanted).map_or(list![], |(_, value)| value.clone());
    let changed = |property: &str, value: Value| -> Result<Value> {
        let (class, _) = plain_object(target).ok_or("a request factory")?;
        Ok(object(&class, properties.iter().map(|(name, before)| (name.clone(), if name == property { value.clone() } else { before.clone() })).collect()))
    };
    let own = |name: &str| method(target, name, &[])?.ok_or_else(|| format!("a request factory without {name}()").into());
    Ok(match (name, args) {
        ("configure", []) => target.clone(),
        ("files", []) => list![],
        ("faker", []) => super::function("fake", Vec::new())?,
        ("state", [given]) => changed("attributes", super::function("array_replace_recursive", vec![part("attributes"), undot(given)?])?)?,
        ("without", [names]) => {
            let names = if matches!(names, Array(_)) { names.clone() } else { list![names.clone()] };
            changed("without", super::function("array_merge", vec![part("without"), names])?)?
        }
        ("afterCreating", [hook]) => changed("hooks", super::function("array_merge", vec![part("hooks"), list![hook.clone()]])?)?,
        ("create", given) if given.len() <= 1 => {
            if let Some(given) = given.first() {
                let whole = request_factory(target, properties, "state", &[given.clone()])?;
                return method(&whole, "create", &[])?.ok_or_else(|| "a request factory".into());
            }
            let (definition, files): (Result<Value>, Result<Value>) = super::events::asking(|| (own("definition"), own("files")));
            let mut data = super::function("array_replace_recursive", vec![definition?, files?, part("attributes")])?;
            data = each_item(&data, &|item, _| match plain_object(item) {
                Some((class, _)) if class_of(&class)?.is_some_and(|class| makes_requests(&class)) => method(item, "create", &[])?.ok_or_else(|| "a request factory".into()),
                _ => Ok(item.clone()),
            })?;
            data = each_item(&data, &|item, siblings| if matches!(item, Callback(_)) { call(item, vec![siblings.clone()]) } else { Ok(item.clone()) })?;
            for (_, name) in array_items(part("without")) {
                data = forgotten(&data, &string(&name)?)?;
            }
            data = each_item(&data, &|item, _| {
                if item.plain_entry(&text("__factory")).is_none() {
                    return Ok(item.clone());
                }
                key(&super::method(item, &Expr::Literal(Null), "createOne", Vec::new())?)
            })?;
            for (_, hook) in array_items(part("hooks")) {
                let after = call(&hook, vec![data.clone()])?;
                if after != Null {
                    data = after;
                }
            }
            data
        }
        _ => return Err(format!("->{name}() of a request factory").into()),
    })
}

/// Changes each item, the inner arrays first; the function also gets the array that has the item.
fn each_item(value: &Value, change: &dyn Fn(&Value, &Value) -> Result<Value>) -> Result<Value> {
    let Array(items) = value else { return Ok(value.clone()) };
    // A factory of a model is an array of the evaluator's own.
    let inner = |item: &Value| matches!(item, Array(_)) && item.plain_entry(&text("__factory")).is_none();
    let items: Vec<(Value, Value)> = items.iter().map(|(key, item)| Ok((key.clone(), if inner(item) { each_item(item, change)? } else { item.clone() }))).collect::<Result<_>>()?;
    let siblings = Array(items.clone());
    Ok(Array(items.into_iter().map(|(key, item)| Ok((key, change(&item, &siblings)?))).collect::<Result<_>>()?))
}

/// Arr::undot(): `'a.b' => 1` is `'a' => ['b' => 1]`.
pub(super) fn undot(value: &Value) -> Result<Value> {
    let Array(items) = value else { return Err(format!("Arr::undot() of {}", shown(value)).into()) };
    let mut out = list![];
    for (name, item) in items {
        let path = string(name)?;
        if path.contains("\\.") {
            return Err("a key with an escaped dot".into());
        }
        let keys: Vec<Value> = path.split('.').map(|key| array_key(&text(key))).collect::<Result<_>>()?;
        if keys.iter().any(|key| *key == text("*")) {
            return Err("a key with *".into());
        }
        out = with_path(&out, &keys, item, true)?;
    }
    Ok(out)
}

/// Whether an array has what data_get() reads at a path: each part of it is a key.
pub(super) fn is_there(target: &Value, path: &str) -> Result<bool> {
    let mut found = target;
    for key in path.split('.') {
        match entry(found, &array_key(&text(key))?)? {
            Some(next) if matches!(found, Array(_)) => found = next,
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// Arr::forget() of one key: itself, or the path that its dots say.
pub(super) fn forgotten(value: &Value, path: &str) -> Result<Value> {
    let Array(items) = value else { return Ok(value.clone()) };
    let whole = array_key(&text(path))?;
    if let Some(at) = items.iter().position(|(key, _)| *key == whole) {
        let mut items = items.clone();
        items.remove(at);
        return Ok(Array(items));
    }
    let Some((first, rest)) = path.split_once('.') else { return Ok(value.clone()) };
    let first = array_key(&text(first))?;
    // Below the first key, a name with a dot is a path and no key.
    fn below(value: &Value, path: &str) -> Result<Value> {
        let Array(items) = value else { return Ok(value.clone()) };
        let (first, rest) = path.split_once('.').map_or((path, None), |(first, rest)| (first, Some(rest)));
        let first = array_key(&text(first))?;
        let mut out = Vec::new();
        for (key, item) in items {
            match rest {
                _ if *key != first => out.push((key.clone(), item.clone())),
                Some(rest) => out.push((key.clone(), below(item, rest)?)),
                None => {}
            }
        }
        Ok(Array(out))
    }
    Ok(Array(items.iter().map(|(key, item)| Ok((key.clone(), if *key == first { below(item, rest)? } else { item.clone() }))).collect::<Result<_>>()?))
}

/// The parameters of a method of a class of the tests, for its named arguments.
pub(super) fn parameters(class: &str, method: &str) -> Option<Closure> {
    let class = class_of(class).ok()??;
    let above = outline_of(&class.name).ok().flatten().map(|outline| outline.class);
    lineage(&class).ok()?.iter().chain(&above).find_map(|class| class.method(method)).map(|(_, function)| function.clone())
}

/// `Class::NAME` and the first value of `Class::$name`.
pub(super) fn class_constant(class: &str, name: &str) -> Result<Option<Value>> {
    let Some(class) = class_of(class)? else { return Ok(None) };
    let above = outline_of(&class.name)?.map(|outline| outline.class);
    lineage(&class)?.iter().chain(&above).flat_map(|class| &class.constants).find(|(constant, _)| constant == name).map(|(_, value)| Scope { locals: Vec::new() }.eval(value)).transpose()
}

/// The name that a static property has whoever asks for it: that of the class that declares it, for a child shares the
/// one of its parent, and in full, for two classes may have one short name.
pub(super) fn static_name(member: &str) -> Result<String> {
    let Some((class, name)) = member.split_once("::$") else { return Ok(member.to_owned()) };
    if let Some((_, declared, _)) = crate::factories::FACTORY_STATICS.iter().find(|(known, ..)| *known == member) {
        return Ok((*declared).to_owned());
    }
    // A name alone is that of the class of the tests that has it.
    let mut known = crate::factories::TEST_CLASSES.iter().filter(|(known, _)| *known == class || !class.contains('\\') && short(known) == class);
    let (Some((class, _)), None) = (known.next(), known.next()) else { return Ok(member.to_owned()) };
    let Some(class) = class_of(class)? else { return Ok(member.to_owned()) };
    let declares = lineage(&class)?.into_iter().find(|class| class.properties.iter().any(|(property, shared, _)| property == name && *shared));
    Ok(declares.map_or_else(|| member.to_owned(), |class| format!("{}::${name}", class.name.trim_start_matches('\\'))))
}

pub(super) fn static_property(member: &str) -> Result<Option<Value>> {
    let Some((class, name)) = member.split_once("::$") else { return Ok(None) };
    if let Some((.., first)) = crate::factories::FACTORY_STATICS.iter().find(|(_, declared, _)| *declared == member) {
        return Ok(parse_json(first.as_bytes()));
    }
    let Some(class) = class_of(class)? else { return Ok(None) };
    match class.properties.iter().find(|(property, shared, _)| property == name && *shared) {
        Some((.., Some(default))) => Scope { locals: Vec::new() }.eval(default).map(Some),
        _ => Ok(None),
    }
}

// --- Calls -------------------------------------------------------------------------

/// Calls what PHP can: a closure, the name of a function, `[$object, 'method']`, an object with `__invoke`.
pub(super) fn call(callable: &Value, args: Vec<Value>) -> Result<Value> {
    match callable {
        Text(name) => {
            let name = String::from_utf8_lossy(name).into_owned();
            match name.split_once("::") {
                Some((class, method)) => super::static_call(class, method, args),
                None => super::function(&name, args),
            }
        }
        Array(parts) => match parts.as_slice() {
            [(_, target @ Object(_)), (_, Text(name))] => super::method(target, &Expr::Literal(Null), &String::from_utf8_lossy(name), args),
            [(_, Text(class)), (_, Text(name))] => super::static_call(&String::from_utf8_lossy(class), &String::from_utf8_lossy(name), args),
            _ => Err(format!("a call of {}", shown(callable)).into()),
        },
        Object(_) => match method(callable, "__invoke", &args)? {
            Some(value) => Ok(value),
            None => invoke(callable, args),
        },
        _ => invoke(callable, args),
    }
}

/// The array after array_walk(): a function that takes the item by reference changes it.
fn walk(value: &Value, callable: &Value, given: &[Value], within: bool) -> Result<Value> {
    let Array(items) = value else { return Ok(value.clone()) };
    let after = items.iter().map(|(key, item)| {
        if within && matches!(item, Array(_)) {
            return Ok((key.clone(), walk(item, callable, given, within)?));
        }
        let args = [item.clone(), key.clone()].into_iter().chain(given.iter().cloned()).collect();
        Ok((key.clone(), if matches!(callable, Callback(_)) { super::left_in_first(callable, args)? } else { call(callable, args).map(|_| item.clone())? }))
    });
    Ok(Array(after.collect::<Result<_>>()?))
}

/// The functions that change the variable of their first argument.
pub(super) fn changes_first(name: &str) -> bool {
    matches!(
        name.trim_start_matches('\\'),
        "sort" | "rsort" | "usort" | "uasort" | "uksort" | "asort" | "arsort" | "ksort" | "krsort" | "natsort" | "natcasesort" | "shuffle" | "array_push" | "array_pop" | "array_shift" | "array_unshift" | "array_splice" | "data_set" | "data_fill" | "data_forget" | "array_walk" | "array_walk_recursive"
    )
}

/// What such a function gives, and the variable after it.
pub(super) fn changing(name: &str, before: &Value, args: &[Value]) -> Result<(Value, Value)> {
    let name = name.trim_start_matches('\\');
    if let ("data_set" | "data_fill", [path, value, rest @ ..]) = (name, args) {
        let over = name == "data_set" && rest.first().is_none_or(Value::truthy);
        let keys: Vec<Value> = match path {
            Array(keys) => keys.iter().map(|(_, key)| key.clone()).collect(),
            path => string(path)?.split('.').map(text).collect(),
        };
        let after = with_path(before, &keys, value, over)?;
        return Ok((after.clone(), after));
    }
    if let ("data_forget", [path]) = (name, args) {
        let keys: Vec<Value> = match path {
            Array(keys) => keys.iter().map(|(_, key)| key.clone()).collect(),
            path => string(path)?.split('.').map(text).collect(),
        };
        let after = without_path(before, &keys)?;
        return Ok((after.clone(), after));
    }
    let Array(items) = before else { return Err(format!("{name}() of {}", shown(before)).into()) };
    let keep = |items: Vec<(Value, Value)>| (Bool(true), Array(items));
    let relist = |items: Vec<(Value, Value)>| (Bool(true), list_of(items.into_iter().map(|(_, item)| item)));
    Ok(match (name, args) {
        ("sort", rest) if rest.len() <= 1 => relist(ordered(items, rest.first(), false)?),
        ("rsort", rest) if rest.len() <= 1 => relist(ordered(items, rest.first(), true)?),
        ("asort", rest) if rest.len() <= 1 => keep(ordered(items, rest.first(), false)?),
        ("arsort", rest) if rest.len() <= 1 => keep(ordered(items, rest.first(), true)?),
        ("natsort", []) => keep(ordered(items, Some(&Int(6)), false)?),
        ("natcasesort", []) => keep(ordered(items, Some(&Int(6 | 8)), false)?),
        ("ksort" | "krsort", rest) if rest.len() <= 1 => {
            // By the keys, which carry their items.
            let keys: Vec<(Value, Value)> = items.iter().enumerate().map(|(index, (key, _))| (Int(index as i64), key.clone())).collect();
            keep(ordered(&keys, rest.first(), name == "krsort")?.into_iter().map(|(index, _)| items[int_of(&index).unwrap_or(0) as usize].clone()).collect())
        }
        ("usort", [function]) => relist(sorted_by(items, function, |item| &item.1)?),
        ("uasort", [function]) => keep(sorted_by(items, function, |item| &item.1)?),
        ("uksort", [function]) => keep(sorted_by(items, function, |item| &item.0)?),
        ("shuffle", []) => {
            let mut items = items.clone();
            for index in (1..items.len()).rev() {
                items.swap(index, drawn(0, index as i64) as usize);
            }
            relist(items)
        }
        ("array_walk" | "array_walk_recursive", [callable, rest @ ..]) if rest.len() <= 1 => (Bool(true), walk(before, callable, rest, name == "array_walk_recursive")?),
        ("array_push", added) => {
            let mut after = before.clone();
            for item in added {
                append(&mut after, item.clone())?;
            }
            (Int(array_items(after.clone()).len() as i64), after)
        }
        ("array_unshift", added) => {
            let all = added.iter().map(|item| (Int(0), item.clone())).chain(items.iter().cloned());
            (Int((added.len() + items.len()) as i64), renumbered(all))
        }
        // What is left keeps its keys.
        ("array_pop", []) => {
            let mut items = items.clone();
            let last = items.pop().map_or(Null, |(_, item)| item);
            (last, Array(items))
        }
        ("array_shift", []) => match items.split_first() {
            None => (Null, before.clone()),
            Some(((_, first), rest)) => (first.clone(), renumbered(rest.iter().cloned())),
        },
        ("array_splice", [offset, rest @ ..]) if rest.len() <= 2 => {
            let (start, end) = window(items.len(), offset, rest.first())?;
            let new = match rest.get(1) {
                None => Vec::new(),
                Some(Array(new)) => new.iter().map(|(_, item)| (Int(0), item.clone())).collect(),
                Some(Null) => Vec::new(),
                Some(one) => vec![(Int(0), one.clone())],
            };
            let after = items[..start].iter().cloned().chain(new).chain(items[end..].iter().cloned());
            (renumbered(items[start..end].iter().cloned()), renumbered(after))
        }
        _ => return Err(format!("{name}() with these arguments").into()),
    })
}

/// `data_forget()`: the array without what the path leads to, where `*` is each item.
fn without_path(before: &Value, keys: &[Value]) -> Result<Value> {
    let ([key, rest @ ..], Array(items)) = (keys, before) else {
        return if matches!(before, Object(_)) { Err("needs PHP (data_forget() of an object)".into()) } else { Ok(before.clone()) };
    };
    if *key == text("*") {
        let inside = |item: &Value| if rest.is_empty() { Ok(item.clone()) } else { without_path(item, rest) };
        return Ok(Array(items.iter().map(|(name, item)| Ok((name.clone(), inside(item)?))).collect::<Result<_>>()?));
    }
    let key = array_key(key)?;
    if before.plain_entry(&key).is_none() {
        // Arr::forget() reads the dots of a key that isn't there.
        return if matches!(&key, Text(name) if name.contains(&b'.')) { Err("needs PHP (data_forget() of a key with dots)".into()) } else { Ok(before.clone()) };
    }
    if rest.is_empty() {
        return Ok(Array(items.iter().filter(|(name, _)| *name != key).cloned().collect()));
    }
    Ok(Array(items.iter().map(|(name, item)| Ok((name.clone(), if *name == key { without_path(item, rest)? } else { item.clone() }))).collect::<Result<_>>()?))
}

/// The methods that change the collection they are called on.
pub(super) fn changes_collection(name: &str) -> bool {
    matches!(name, "push" | "add" | "unshift" | "prepend" | "put" | "forget" | "pull" | "pop" | "shift" | "splice" | "transform")
}

/// What such a method gives, none for the collection itself, and the items after it.
pub(super) fn changing_collection(items: &[(Value, Value)], name: &str, args: &[Value]) -> Result<Option<(Option<Value>, Value)>> {
    let before = || Array(items.to_vec());
    let itself = |after: Value| Ok(Some((None, after)));
    match (name, args) {
        ("push", added) => {
            let mut after = before();
            for item in added {
                append(&mut after, item.clone())?;
            }
            itself(after)
        }
        ("add", [_]) => changing_collection(items, "push", args),
        ("unshift", added) => itself(changing("array_unshift", &before(), added)?.1),
        ("prepend", [item]) => itself(changing("array_unshift", &before(), std::slice::from_ref(item))?.1),
        ("prepend", [item, key]) => {
            let mut after = Array(Vec::new());
            put_key(&mut after, key.clone(), item.clone())?;
            for (key, item) in items {
                if after.plain_entry(key).is_none() {
                    after.put(key.clone(), item.clone())?;
                }
            }
            itself(after)
        }
        ("put", [Null, _]) => changing_collection(items, "push", &args[1..]),
        ("put", [key, item]) => {
            let mut after = before();
            put_key(&mut after, key.clone(), item.clone())?;
            itself(after)
        }
        ("forget", [keys]) => {
            let gone = if let Array(keys) = keys { keys.iter().map(|(_, key)| array_key(key)).collect::<Result<_>>()? } else { vec![array_key(keys)?] };
            itself(Array(items.iter().filter(|(key, _)| !gone.contains(key)).cloned().collect()))
        }
        // Arr::pull(): a key with dots leads to an entry within.
        ("pull", [key, rest @ ..]) if rest.len() <= 1 => {
            let key = array_key(key)?;
            match items.iter().find(|(own, _)| *own == key) {
                Some((_, item)) => Ok(Some((Some(item.clone()), Array(items.iter().filter(|(own, _)| *own != key).cloned().collect())))),
                None if matches!(&key, Text(path) if path.contains(&b'.')) => Err("->pull() of a key with dots".into()),
                None => match rest.first() {
                    Some(default @ Callback(_)) => Ok(Some((Some(call(default, Vec::new())?), before()))),
                    default => Ok(Some((Some(default.cloned().unwrap_or(Null)), before()))),
                },
            }
        }
        ("pop" | "shift", []) => changing(if name == "pop" { "array_pop" } else { "array_shift" }, &before(), &[]).map(|(item, after)| Some((Some(item), after))),
        ("pop" | "shift", [Int(1)]) => changing_collection(items, name, &[]),
        ("pop", [Int(count)]) => {
            let kept = items.len() - (*count).clamp(0, items.len() as i64) as usize;
            Ok(Some((Some(list_of(items[kept..].iter().rev().map(|(_, item)| item.clone()))), Array(items[..kept].to_vec()))))
        }
        ("shift", [Int(count @ 0..)]) => {
            let (gone, rest) = items.split_at((*count as usize).min(items.len()));
            Ok(Some((Some(list_of(gone.iter().map(|(_, item)| item.clone()))), if gone.is_empty() { before() } else { renumbered(rest.iter().cloned()) })))
        }
        ("splice", [_, ..]) if args.len() <= 3 => changing("array_splice", &before(), args).map(|(gone, after)| Some((Some(gone), after))),
        ("transform", [function @ Callback(_)]) => itself(super::collected(items, "map", std::slice::from_ref(function))?.ok_or("->transform()")?),
        _ => Ok(None),
    }
}

/// The items of an array without the gaps of its numbers; the names stay.
fn renumbered(items: impl IntoIterator<Item = (Value, Value)>) -> Value {
    let mut numbers = 0..;
    let number = |(key, item)| (if let Int(_) = key { Int(numbers.next().unwrap_or_default()) } else { key }, item);
    Array(items.into_iter().map(number).collect())
}

fn with_path(target: &Value, keys: &[Value], value: &Value, over: bool) -> Result<Value> {
    let Some((key, rest)) = keys.split_first() else { return Ok(if over { value.clone() } else { target.clone() }) };
    if matches!(target, Object(_)) {
        return Err("data_set() of an object".into());
    }
    let mut after = if matches!(target, Array(_)) { target.clone() } else { Array(Vec::new()) };
    if *key == text("*") {
        let Array(items) = &mut after else { unreachable!() };
        for (_, item) in items.iter_mut() {
            *item = with_path(item, rest, value, over)?;
        }
        return Ok(after);
    }
    // data_fill() makes an array of what is none, and leaves it empty.
    if !over && rest.is_empty() && !matches!(target, Array(_)) {
        return Ok(after);
    }
    let found = entry(&after, key)?.cloned();
    let inner = match (&found, rest.is_empty()) {
        (Some(found), true) if !over => found.clone(),
        (_, true) => value.clone(),
        (found, false) => with_path(found.as_ref().unwrap_or(&if matches!(target, Array(_)) { Array(Vec::new()) } else { Null }), rest, value, over)?,
    };
    put_key(&mut after, key.clone(), inner)?;
    Ok(after)
}

fn ordered(items: &[(Value, Value)], flag: Option<&Value>, descending: bool) -> Result<Vec<(Value, Value)>> {
    let by = |order: &dyn Fn(&Value, &Value) -> Result<std::cmp::Ordering>| sorted_with(items.to_vec(), &|a, b| if descending { order(&b.1, &a.1) } else { order(&a.1, &b.1) });
    match flag {
        None | Some(Int(0)) => sorted(items, descending),
        Some(Int(1)) => by(&|a, b| a.number()?.partial_cmp(&b.number()?).ok_or_else(|| "a comparison with NAN".into())),
        Some(Int(2)) => by(&|a, b| Ok(bytes_of(a)?.cmp(&bytes_of(b)?))),
        Some(Int(10)) => by(&|a, b| Ok(bytes_of(a)?.to_ascii_lowercase().cmp(&bytes_of(b)?.to_ascii_lowercase()))),
        Some(Int(flag @ (6 | 14))) => by(&|a, b| Ok(natural(&bytes_of(a)?, &bytes_of(b)?, *flag == 14))),
        Some(other) => Err(format!("a sort with the flag {}", shown(other)).into()),
    }
}

fn ordering_of(answer: Result<Value>) -> Result<std::cmp::Ordering> {
    if let Some(OnlySign(sign)) = only_sign(&answer) {
        return Ok(sign.cmp(&0));
    }
    Ok(match answer? {
        Int(number) => number.cmp(&0),
        Float(number) => (float_to_int(number)).cmp(&0),
        other => return Err(format!("an order that says {}", shown(&other)).into()),
    })
}

/// A stable sort, as PHP's, by a function that may fail. The standard library's may panic when the order that a
/// test writes contradicts itself.
pub(super) fn sorted_with(mut items: Vec<(Value, Value)>, order: &dyn Fn(&(Value, Value), &(Value, Value)) -> Result<std::cmp::Ordering>) -> Result<Vec<(Value, Value)>> {
    if items.len() < 2 {
        return Ok(items);
    }
    let right = sorted_with(items.split_off(items.len() / 2), order)?;
    let mut left = sorted_with(items, order)?.into_iter().peekable();
    let mut right = right.into_iter().peekable();
    let mut out = Vec::new();
    while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
        let next = if order(a, b)?.is_gt() { right.next() } else { left.next() };
        out.extend(next);
    }
    out.extend(left);
    out.extend(right);
    Ok(out)
}

/// The same by a function of the test, which gets the key or the value of each.
fn sorted_by(items: &[(Value, Value)], function: &Value, part: fn(&(Value, Value)) -> &Value) -> Result<Vec<(Value, Value)>> {
    let parts: Vec<(Value, Value)> = items.iter().map(|item| (Null, part(item).clone())).collect();
    let of_one_type = parts.windows(2).all(|pair| std::mem::discriminant(&pair[0].1) == std::mem::discriminant(&pair[1].1));
    // An array may be a collection here, which PHP can't compare with a number.
    let is = |kind: fn(&Value) -> bool| parts.iter().any(|(_, part)| kind(part));
    let may_warn = is(|part| matches!(part, Array(_))) && is(|part| matches!(part, Int(_) | Float(_)));
    if may_warn || !of_one_type && !one_order(&parts) {
        return Err("a sort of values whose order contradicts itself".into());
    }
    sorted_with(items.to_vec(), &|a, b| ordering_of(call(function, vec![part(a).clone(), part(b).clone()])))
}

/// `[$offset, $length]` of a list, of a text or of an array: where it starts and ends.
fn window(size: usize, offset: &Value, length: Option<&Value>) -> Result<(usize, usize)> {
    let (size, offset) = (size as i64, int_of(offset)?);
    let start = if offset < 0 { (size + offset).max(0) } else { offset.min(size) };
    let end = match length.filter(|length| **length != Null).map(int_of).transpose()? {
        None => size,
        Some(length) if length < 0 => (size + length).max(start),
        Some(length) => start.saturating_add(length).min(size),
    };
    Ok((start as usize, end as usize))
}

// --- Operators ---------------------------------------------------------------------

pub(super) fn spaceship(a: &Value, b: &Value) -> Result<i64> {
    use std::cmp::Ordering;
    let ordering = match (a, b) {
        (Null, Null) => Ordering::Equal,
        (Bool(_) | Null, Bool(_) | Int(_) | Float(_) | Array(_)) | (Bool(_), Text(_) | Null) | (Int(_) | Float(_) | Array(_) | Text(_), Bool(_)) | (Int(_) | Float(_) | Array(_), Null) => a.truthy().cmp(&b.truthy()),
        // Null is "" for a text.
        (Null, Text(b)) => b""[..].cmp(&b[..]),
        (Text(a), Null) => a[..].cmp(&b""[..]),
        (Text(a), Text(b)) => text_order(a, b).ok_or("a comparison of long numbers")?,
        (Int(a), Int(b)) => a.cmp(b),
        (Int(_) | Float(_), Int(_) | Float(_)) => a.number()?.partial_cmp(&b.number()?).ok_or("a comparison with NAN")?,
        (Array(items), Array(others)) => {
            if items.len() != others.len() {
                items.len().cmp(&others.len())
            } else {
                for (key, item) in items {
                    // Without a key of the first one, the two have no order.
                    let other = b.plain_entry(key).ok_or("the order of two arrays")?;
                    match spaceship(item, other)? {
                        0 => {}
                        order => return Ok(order),
                    }
                }
                Ordering::Equal
            }
        }
        (Text(bytes), Int(_) | Float(_)) | (Int(_) | Float(_), Text(bytes)) => match Number::read(bytes) {
            Some(number) => {
                let number = if number.exact { Int(number.int) } else { Float(number.float) };
                return if matches!(a, Text(_)) { spaceship(&number, b) } else { spaceship(a, &number) };
            }
            None => bytes_of(a)?.cmp(&bytes_of(b)?),
        },
        // An array is more than any number or text.
        (Array(_), Int(_) | Float(_) | Text(_)) => Ordering::Greater,
        (Int(_) | Float(_) | Text(_), Array(_)) => Ordering::Less,
        _ => return Err(format!("the order of {} and {}", shown(a), shown(b)).into()),
    };
    Ok(ordering as i64)
}

/// PHPUnit's IsEqualCanonicalizing, with `equal` for what isn't an array. Before version 13 it sorts the
/// items of every array; since then only those of a list, and first by their type. The answer has to be
/// the same with both.
pub fn equal_in_any_order(a: &Value, b: &Value, equal: &dyn Fn(&Value, &Value) -> Result<bool>) -> Result<bool> {
    if a == b {
        return Ok(true);
    }
    let answer = matched(a, b, true, equal)?;
    if answer != matched(a, b, false, equal)? {
        return Err("needs PHP (toEqualCanonicalizing(), which depends on the version of PHPUnit here)".into());
    }
    Ok(answer)
}

fn matched(a: &Value, b: &Value, by_type: bool, equal: &dyn Fn(&Value, &Value) -> Result<bool>) -> Result<bool> {
    if super::is_changing(a) && super::is_changing(b) {
        return equal(a, b);
    }
    let (Array(items), Array(others)) = (a, b) else { return equal(a, b) };
    if items.len() != others.len() {
        return Ok(false);
    }
    if by_type && !(a.is_list() && b.is_list()) {
        for (key, item) in items {
            match b.plain_entry(key) {
                Some(other) if matched(item, other, by_type, equal)? => {}
                _ => return Ok(false),
            }
        }
        return Ok(true);
    }
    for (item, other) in arranged(items, by_type)?.iter().zip(&arranged(others, by_type)?) {
        if !matched(item, other, by_type, equal)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The items in the order that PHPUnit gives them.
fn arranged(items: &[(Value, Value)], by_type: bool) -> Result<Vec<Value>> {
    let forms: Vec<(Value, Value)> = items.iter().map(|(_, item)| Ok((if by_type { canonical_form(item)? } else { item.clone() }, item.clone()))).collect::<Result<_>>()?;
    let order = |a: &Value, b: &Value| if by_type { typed_order(a, b) } else { Ok(spaceship(a, b)?.cmp(&0)) };
    let sorted = sorted_with(forms, &|(a, _), (b, _)| order(a, b))?;
    // PHP's order can contradict itself, and then the result depends on how it sorts.
    if sorted.len() > 2000 {
        return Err("needs PHP (toEqualCanonicalizing() of so many items)".into());
    }
    for (at, (a, _)) in sorted.iter().enumerate() {
        for (b, _) in &sorted[at + 1..] {
            if order(a, b)?.is_gt() {
                return Err("needs PHP (toEqualCanonicalizing() of items without one order)".into());
            }
        }
    }
    Ok(sorted.into_iter().map(|(_, item)| item).collect())
}

fn canonical_form(value: &Value) -> Result<Value> {
    let Array(items) = value else { return Ok(value.clone()) };
    let items: Vec<(Value, Value)> = items.iter().map(|(key, item)| Ok((key.clone(), canonical_form(item)?))).collect::<Result<_>>()?;
    Ok(if value.is_list() {
        list_of(arranged(&items, true)?)
    } else {
        Array(sorted_with(items, &|(a, _), (b, _)| Ok(spaceship(a, b)?.cmp(&0)))?)
    })
}

fn typed_order(a: &Value, b: &Value) -> Result<std::cmp::Ordering> {
    let place = |value: &Value| match value {
        Null => 0,
        Bool(_) => 1,
        Int(_) | Float(_) => 2,
        Text(_) => 3,
        Array(_) => 4,
        _ => 5,
    };
    let (Array(items), Array(others)) = (a, b) else {
        return Ok(if place(a) == place(b) { spaceship(a, b)?.cmp(&0) } else { place(a).cmp(&place(b)) });
    };
    for ((key, item), (name, other)) in items.iter().zip(others).filter(|_| items.len() == others.len()) {
        let order = if key == name { typed_order(item, other)? } else { return typed_order(key, name) };
        if order.is_ne() {
            return Ok(order);
        }
    }
    Ok(items.len().cmp(&others.len()))
}

/// Whether PHP's order of these values doesn't contradict itself, as `'9' < '10' < '1a' < '9'` does.
pub(super) fn one_order(items: &[(Value, Value)]) -> bool {
    let mut values: Vec<&Value> = Vec::new();
    for (_, item) in items {
        if !values.contains(&item) {
            values.push(item);
        }
    }
    // Objects are what they are here: equal ones are the same.
    let alike = |is: &dyn Fn(&Value) -> bool| values.iter().all(|value| is(value));
    if alike(&|value| matches!(value, Int(_))) || alike(&|value| matches!(value, Object(_))) || alike(&|value| matches!(value, Text(text) if Number::read(text).is_none())) {
        return true;
    }
    if values.len() > 100 {
        return false;
    }
    let mut order = Vec::new();
    for a in &values {
        let Ok(row) = values.iter().map(|b| spaceship(a, b)).collect::<Result<Vec<_>>>() else { return false };
        order.push(row);
    }
    let all = 0..values.len();
    all.clone().all(|a| all.clone().all(|b| order[a][b] == -order[b][a] && all.clone().all(|c| order[a][b] > 0 || order[b][c] > 0 || order[a][c] == order[a][b].min(order[b][c]))))
}

/// The number that an operator of PHP reads. A text with something else throws, or warns.
pub(super) fn operand(value: Value) -> Result<Value> {
    Ok(match value {
        Null => Int(0),
        Bool(flag) => Int(i64::from(flag)),
        Text(bytes) => Number::read(&bytes).map(|number| if number.exact { Int(number.int) } else { Float(number.float) }).ok_or("the number of a text that is none")?,
        other => other,
    })
}

pub(super) fn power(base: &Value, exponent: &Value) -> Result<Value> {
    if let (Int(base), Int(exponent @ 0..)) = (&base, &exponent) {
        // An integer that doesn't fit is a float.
        if let Some(whole) = u32::try_from(*exponent).ok().and_then(|exponent| base.checked_pow(exponent)) {
            return Ok(Int(whole));
        }
        // PHP multiplies floats from where the integer ended, and pow() rounds once.
        return Err("a power that doesn't fit an integer".into());
    }
    Ok(Float(base.number()?.powf(exponent.number()?)))
}

pub(super) fn bits(op: &str, a: &Value, b: &Value) -> Result<Value> {
    let (a, b) = (int_of(a)?, int_of(b)?);
    Ok(Int(match op {
        "|" => a | b,
        "&" => a & b,
        "^" => a ^ b,
        _ if b < 0 => return Err("a shift by a negative number, which throws".into()),
        "<<" => if b > 63 { 0 } else { a << b },
        _ => a >> b.min(63),
    }))
}

// --- Texts -------------------------------------------------------------------------

/// The digits of a number rounded half away from zero, as PHP's round() since it reads the decimal that was written.
fn rounded(number: f64, places: i64) -> f64 {
    if !number.is_finite() || number == 0.0 {
        return number;
    }
    let written = format!("{:e}", number.abs());
    let Some((mantissa, exponent)) = written.split_once('e') else { return number };
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|digit| digit - b'0').collect();
    let mut exponent: i64 = exponent.parse().unwrap_or(0);
    // How many digits stay.
    let keep = exponent + 1 + places;
    if keep >= digits.len() as i64 {
        return number;
    }
    if keep < 0 {
        return 0.0_f64.copysign(number);
    }
    let keep = keep as usize;
    let up = digits[keep] >= 5;
    digits.truncate(keep);
    if up {
        let mut at = keep;
        loop {
            if at == 0 {
                digits.insert(0, 1);
                exponent += 1;
                break;
            }
            at -= 1;
            if digits[at] < 9 {
                digits[at] += 1;
                break;
            }
            digits[at] = 0;
        }
    }
    if digits.is_empty() {
        return 0.0_f64.copysign(number);
    }
    let whole: String = digits.iter().map(|digit| char::from(digit + b'0')).collect();
    let value: f64 = format!("{whole}e{}", exponent - whole.len() as i64 + 1).parse().unwrap_or(number);
    value.copysign(number)
}

fn number_format(number: f64, places: i64, point: &str, separator: &str) -> Result<String> {
    if places < 0 || !number.is_finite() {
        return Err("number_format() of this number".into());
    }
    let written = format!("{:.*}", places as usize, rounded(number, places).abs());
    let (whole, decimals) = written.split_once('.').unwrap_or((&written, ""));
    let mut out = String::new();
    if number < 0.0 && written.bytes().any(|byte| matches!(byte, b'1'..=b'9')) {
        out.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            out.push_str(separator);
        }
        out.push(digit);
    }
    if places > 0 {
        out.push_str(point);
        out.push_str(decimals);
    }
    Ok(out)
}

/// sprintf(): `%[position$][flags][width][.precision]letter`.
fn formatted(format: &[u8], values: &[Value]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut next = 0;
    let digits = |at: &mut usize| {
        let start = *at;
        while format.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        std::str::from_utf8(&format[start..*at]).ok().and_then(|digits| digits.parse::<usize>().ok())
    };
    while at < format.len() {
        if format[at] != b'%' {
            out.push(format[at]);
            at += 1;
            continue;
        }
        at += 1;
        if format.get(at) == Some(&b'%') {
            out.push(b'%');
            at += 1;
            continue;
        }
        let start = at;
        let position = digits(&mut at).filter(|_| format.get(at) == Some(&b'$'));
        if position.is_some() {
            at += 1;
        } else {
            at = start;
        }
        let (mut left, mut plus, mut pad) = (false, false, b' ');
        loop {
            match format.get(at) {
                Some(b'-') => left = true,
                Some(b'+') => plus = true,
                Some(b'0') => pad = b'0',
                Some(b' ') => pad = b' ',
                Some(b'\'') => {
                    at += 1;
                    pad = *format.get(at).ok_or("sprintf() with an incomplete padding")?;
                }
                _ => break,
            }
            at += 1;
        }
        let width = digits(&mut at).unwrap_or(0);
        let mut precision = None;
        if format.get(at) == Some(&b'.') {
            at += 1;
            precision = Some(digits(&mut at).unwrap_or(0));
        }
        let kind = *format.get(at).ok_or("sprintf() with an incomplete format, which throws")?;
        at += 1;
        if kind == b'%' {
            out.push(b'%');
            continue;
        }
        let value = match position {
            Some(0) => return Err("sprintf() of the argument 0, which throws".into()),
            Some(position) => values.get(position - 1),
            None => {
                next += 1;
                values.get(next - 1)
            }
        }
        .ok_or("sprintf() needs more values")?;
        let whole = || super::function("(int)", vec![value.clone()]).and_then(|value| int_of(&value));
        let numeric = matches!(kind, b'd' | b'f' | b'F' | b'e' | b'E');
        let mut piece = match kind {
            b's' => {
                let mut bytes = bytes_of(value)?;
                bytes.truncate(precision.unwrap_or(usize::MAX));
                bytes
            }
            b'd' => whole()?.to_string().into_bytes(),
            b'u' => (whole()? as u64).to_string().into_bytes(),
            b'x' => format!("{:x}", whole()?).into_bytes(),
            b'X' => format!("{:X}", whole()?).into_bytes(),
            b'o' => format!("{:o}", whole()?).into_bytes(),
            b'b' => format!("{:b}", whole()?).into_bytes(),
            // One byte, without its width.
            b'c' => {
                out.push(whole()? as u8);
                continue;
            }
            b'f' | b'F' | b'e' | b'E' => {
                let Float(number) = super::function("(float)", vec![value.clone()])? else { return Err("sprintf() of a number".into()) };
                let places = precision.unwrap_or(6);
                if !number.is_finite() || places > 50 {
                    return Err("sprintf() of this number".into());
                }
                // The zero below zero has no sign here.
                let number = number + 0.0;
                if matches!(kind, b'f' | b'F') {
                    format!("{number:.places$}").into_bytes()
                } else {
                    let (mantissa, exponent) = format!("{number:.places$e}").split_once('e').map(|(mantissa, exponent)| (mantissa.to_owned(), exponent.parse::<i32>().unwrap_or(0))).unwrap_or_default();
                    format!("{mantissa}{}{}{}", char::from(kind), if exponent < 0 { '-' } else { '+' }, exponent.abs()).into_bytes()
                }
            }
            other => return Err(format!("sprintf() with %{}", char::from(other)).into()),
        };
        if numeric && plus && !piece.starts_with(b"-") {
            piece.insert(0, b'+');
        }
        let missing = width.saturating_sub(piece.len());
        if missing > 0 && left && pad == b'0' && kind != b's' {
            return Err("sprintf() of a number with zeros after it".into());
        }
        if left {
            piece.extend(vec![pad; missing]);
        } else {
            // Only a number keeps its sign before the zeros.
            let sign = usize::from(pad == b'0' && numeric && matches!(piece.first(), Some(b'-' | b'+')));
            piece.splice(sign..sign, vec![pad; missing]);
        }
        out.extend(piece);
    }
    Ok(out)
}

/// PHP's wordwrap(): the breaks that the text has count, and a space at the width is where it breaks.
fn wordwrap(value: &[u8], width: i64, glue: &[u8], cut: bool) -> Result<Vec<u8>> {
    if glue.is_empty() || (width == 0 && cut) {
        return Err("wordwrap() with these arguments, which throws".into());
    }
    let (mut out, mut start, mut space) = (Vec::new(), 0usize, 0usize);
    // A break of one byte takes the place of the space, and PHP has a loop of its own for it.
    if let ([mark], false) = (glue, cut) {
        out = value.to_vec();
        for (at, byte) in value.iter().enumerate() {
            if byte == mark {
                start = at + 1;
                space = at + 1;
            } else if *byte == b' ' {
                if at as i64 - start as i64 >= width {
                    out[at] = *mark;
                    start = at + 1;
                }
                space = at;
            } else if at as i64 - start as i64 >= width && start != space {
                out[space] = *mark;
                start = space + 1;
            }
        }
        return Ok(out);
    }
    let mut at = 0usize;
    while at < value.len() {
        if value[at..].starts_with(glue) && at + glue.len() < value.len() {
            out.extend(&value[start..at + glue.len()]);
            at += glue.len() - 1;
            start = at + 1;
            space = start;
        } else if value[at] == b' ' {
            if (at - start) as i64 >= width {
                out.extend(&value[start..at]);
                out.extend(glue);
                start = at + 1;
            }
            space = at;
        } else if (at - start) as i64 >= width && cut && start >= space {
            out.extend(&value[start..at]);
            out.extend(glue);
            start = at;
            space = at;
        } else if (at - start) as i64 >= width && start < space {
            out.extend(&value[start..space]);
            out.extend(glue);
            space += 1;
            start = space;
        }
        at += 1;
    }
    out.extend(&value[start..]);
    Ok(out)
}

/// strcmp(), when the two texts differ in a byte: PHP gives what memcmp() of the C library does, and only its sign is
/// always the same. glibc gives -1 or 1 on arm64, and on x86-64 the distance of the bytes or another number, as the
/// processor and the length of the texts have it.
#[derive(Clone, Copy, Debug)]
pub struct OnlySign(pub i64);

impl std::fmt::Display for OnlySign {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("needs PHP (the size of what strcmp() gives, which depends on the machine)")
    }
}

impl std::error::Error for OnlySign {}

/// strcmp(). PHP itself gives 0 for the same text, and -1 or 1 when one is the start of the other.
fn byte_order(a: &[u8], b: &[u8]) -> Result<i64> {
    let order = a.cmp(b) as i64;
    if a.starts_with(b) || b.starts_with(a) { Ok(order) } else { Err(OnlySign(order).into()) }
}

/// Whether what an expression gives is a result without its size.
pub(super) fn only_sign<T>(value: &Result<T>) -> Option<OnlySign> {
    value.as_ref().err()?.downcast_ref().copied()
}

const UNSIZED: &str = " the result of strcmp()";

/// Such a result as a value, for a variable or for the next step. Who reads it gets the error again.
pub(super) fn unsized_value(only: OnlySign) -> Value {
    object(UNSIZED, vec![("sign".into(), Int(only.0))])
}

pub fn read_unsized(value: &Value) -> Option<OnlySign> {
    let Object(id) = value else { return None };
    STATE.with_borrow(|state| match state.objects.get(id.checked_sub(OBJECTS)? as usize)? {
        (class, parts) if class == UNSIZED => integer(&parts[0].1).map(OnlySign),
        _ => None,
    })
}

/// `strcmp($a, $b) < 0`: the answer when every size gives the same one.
pub(super) fn of_any_size(op: &'static str, only: OnlySign, other: &Value, is_left: bool) -> Result<Value> {
    // An answer changes only where the two are the same.
    let near = match other {
        Int(number) => number.saturating_abs(),
        Float(number) => float_to_int(number.abs()),
        Null | Bool(_) | Array(_) => 1,
        _ => return Err(only.into()),
    };
    let sizes = [1, near - 1, near, near + 1, i64::from(i32::MAX)].into_iter().filter(|size| (1..=i64::from(i32::MAX)).contains(size));
    let mut answers = sizes.map(|size| {
        let (size, other) = (Box::new(Expr::Literal(Int(only.0 * size))), Box::new(Expr::Literal(other.clone())));
        let (left, right) = if is_left { (size, other) } else { (other, size) };
        Scope { locals: Vec::new() }.eval(&Expr::Binary(op, left, right))
    });
    let first = answers.next().ok_or("a size")??;
    for answer in answers {
        if answer? != first {
            return Err(only.into());
        }
    }
    Ok(first)
}

/// What a matcher of Pest says of such a result, or None for what isn't one.
pub fn matches_unsized(value: &Value, matcher: &str, want: &Value) -> Result<Option<bool>> {
    let Some(only) = read_unsized(value) else {
        return if let Some(only) = read_unsized(want) { Err(only.into()) } else { Ok(None) };
    };
    let compared = |op: &'static str| Ok(Some(of_any_size(op, only, want, true)?.truthy()));
    Ok(match matcher {
        "toBe" => return compared("==="),
        "toBeGreaterThan" => return compared(">"),
        "toBeGreaterThanOrEqual" => return compared(">="),
        "toBeLessThan" => return compared("<"),
        "toBeLessThanOrEqual" => return compared("<="),
        "toBeInt" | "toBeNumeric" | "toBeScalar" | "toBeTruthy" => Some(true),
        "toBeNull" | "toBeTrue" | "toBeFalse" | "toBeFalsy" | "toBeEmpty" | "toBeString" | "toBeFloat" | "toBeBool" | "toBeArray" | "toBeObject" | "toBeIterable" => Some(false),
        _ => return Err(only.into()),
    })
}

/// strnatcmp(), as PHP's strnatcmp.c compares: numbers by their value, and no spaces.
fn natural(a: &[u8], b: &[u8], caseless: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    if a.is_empty() || b.is_empty() {
        return a.len().cmp(&b.len());
    }
    let at = |text: &[u8], index: usize| text.get(index).copied().unwrap_or(0);
    let start = |text: &[u8]| (0..).find(|&index| at(text, index) != b'0' || !at(text, index + 1).is_ascii_digit()).unwrap_or(0);
    let (mut i, mut j) = (start(a), start(b));
    loop {
        let space = |byte: u8| matches!(byte, b' ' | 9..=13);
        while space(at(a, i)) {
            i += 1;
        }
        while space(at(b, j)) {
            j += 1;
        }
        if at(a, i).is_ascii_digit() && at(b, j).is_ascii_digit() {
            // After a zero the first digit that differs decides; otherwise the longer number, and then that digit.
            let fraction = at(a, i) == b'0' || at(b, j) == b'0';
            let mut first = Equal;
            loop {
                let (one, other) = (at(a, i), at(b, j));
                match (one.is_ascii_digit(), other.is_ascii_digit()) {
                    (true, true) => first = first.then(one.cmp(&other)),
                    (false, false) => break,
                    (longer, _) => return if longer { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less },
                }
                if fraction && first != Equal {
                    return first;
                }
                (i, j) = (i + 1, j + 1);
            }
            let ends = (i >= a.len()).cmp(&(j >= b.len())).reverse();
            if first != Equal || ends != Equal || i >= a.len() {
                return first.then(ends);
            }
        }
        let folded = |byte: u8| if caseless { byte.to_ascii_uppercase() } else { byte };
        let order = folded(at(a, i)).cmp(&folded(at(b, j)));
        (i, j) = (i + 1, j + 1);
        let ends = (i >= a.len()).cmp(&(j >= b.len())).reverse();
        if order != Equal || ends != Equal || i >= a.len() {
            return order.then(ends);
        }
    }
}

/// strcasecmp(): how far apart the first two letters that differ are, or 1 and -1 for the longer text.
fn caseless(a: &[u8], b: &[u8]) -> i64 {
    let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    match a.iter().zip(&b).find(|(a, b)| a != b) {
        Some((a, b)) => i64::from(*a) - i64::from(*b),
        None => a.len().cmp(&b.len()) as i64,
    }
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The blocks of MD5 and SHA-1: the message, a 1, zeros and its length in bits.
fn padded(data: &[u8], big: bool) -> Vec<u8> {
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    let bits = (data.len() as u64).wrapping_mul(8);
    message.extend(if big { bits.to_be_bytes() } else { bits.to_le_bytes() });
    message
}

thread_local! {
    /// The texts that the case hashed, by their md5.
    static HASHED: RefCell<HashMap<String, Vec<u8>>> = RefCell::default();
}

fn hashed(data: &[u8]) -> Value {
    let hash = md5_hex(data);
    HASHED.with_borrow_mut(|hashed| hashed.insert(hash.clone(), data.to_vec()));
    text(&hash)
}

/// The text that the case hashed with md5(). Laravel hides behind one the names that a test shares with it, such as
/// `md5($limiter.$key)` of a rate limiter, which the application in Rust writes in its own way.
pub fn text_of_md5(hash: &str) -> Option<String> {
    HASHED.with_borrow(|hashed| String::from_utf8(hashed.get(hash)?.clone()).ok())
}

pub fn forget_hashes() {
    HASHED.with_borrow_mut(HashMap::clear);
}

fn md5_hex(data: &[u8]) -> String {
    const SHIFTS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut state = [0x6745_2301_u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in padded(data, false).chunks(64) {
        let word = |index: usize| u32::from_le_bytes([block[index * 4], block[index * 4 + 1], block[index * 4 + 2], block[index * 4 + 3]]);
        let [mut a, mut b, mut c, mut d] = state;
        for step in 0..64_usize {
            let (mixed, index) = match step / 16 {
                0 => ((b & c) | (!b & d), step),
                1 => ((d & b) | (!d & c), (5 * step + 1) % 16),
                2 => (b ^ c ^ d, (3 * step + 5) % 16),
                _ => (c ^ (b | !d), (7 * step) % 16),
            };
            let sine = (((step + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
            let sum = a.wrapping_add(mixed).wrapping_add(sine).wrapping_add(word(index));
            (a, d, c, b) = (d, c, b, b.wrapping_add(sum.rotate_left(SHIFTS[step / 16][step % 4])));
        }
        for (total, part) in state.iter_mut().zip([a, b, c, d]) {
            *total = total.wrapping_add(part);
        }
    }
    hex_of(&state.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<_>>())
}

fn sha1_hex(data: &[u8]) -> String {
    let mut state = [0x6745_2301_u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    for block in padded(data, true).chunks(64) {
        let mut words: Vec<u32> = block.chunks(4).map(|word| u32::from_be_bytes([word[0], word[1], word[2], word[3]])).collect();
        for index in 16..80 {
            words.push((words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16]).rotate_left(1));
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (step, word) in words.iter().enumerate() {
            let (mixed, constant) = match step / 20 {
                0 => ((b & c) | (!b & d), 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6_u32),
            };
            let next = a.rotate_left(5).wrapping_add(mixed).wrapping_add(e).wrapping_add(constant).wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (total, part) in state.iter_mut().zip([a, b, c, d, e]) {
            *total = total.wrapping_add(part);
        }
    }
    hex_of(&state.iter().flat_map(|word| word.to_be_bytes()).collect::<Vec<_>>())
}

// --- Patterns ----------------------------------------------------------------------

/// The groups of a match as preg_match() lists them: PHP leaves out the last ones that didn't match.
fn groups(regex: &regex::bytes::Regex, captures: &regex::bytes::Captures) -> Value {
    let last = (0..captures.len()).rev().find(|index| captures.get(*index).is_some()).unwrap_or(0);
    let mut found = Vec::new();
    for (index, name) in regex.capture_names().enumerate().take(last + 1) {
        let group = Text(captures.get(index).map_or(Vec::new(), |group| group.as_bytes().to_vec()));
        if let Some(name) = name {
            found.push((text(name), group.clone()));
        }
        found.push((Int(index as i64), group));
    }
    Array(found)
}

/// The matches of a pattern, each one of some text: PCRE goes on after an empty one in its own way.
fn matches_of<'a>(regex: &regex::bytes::Regex, subject: &'a [u8]) -> Result<Vec<regex::bytes::Captures<'a>>> {
    let found: Vec<_> = regex.captures_iter(subject).collect();
    let empty = |start: usize| regex.find_at(subject, start).is_some_and(|next| next.is_empty() && next.start() == start);
    if found.iter().filter_map(|captures| captures.get(0)).any(|whole| whole.is_empty() || empty(whole.end())) {
        return Err("a pattern that matches an empty text".into());
    }
    Ok(found)
}

/// preg_match_all(): how many, and the groups by pattern or by match.
pub(super) fn match_all(pattern: &str, subject: &[u8], order: i64) -> Result<(Value, Value)> {
    let regex = pcre(pattern, subject)?;
    let found = matches_of(&regex, subject)?;
    let count = Int(found.len() as i64);
    if order == 2 {
        return Ok((count, list_of(found.iter().map(|captures| groups(&regex, captures)))));
    }
    if order != 1 {
        return Err(format!("preg_match_all() with the flags {order}").into());
    }
    let mut lists = Vec::new();
    for (index, name) in regex.capture_names().enumerate() {
        let list = list_of(found.iter().map(|captures| Text(captures.get(index).map_or(Vec::new(), |group| group.as_bytes().to_vec()))));
        if let Some(name) = name {
            lists.push((text(name), list.clone()));
        }
        lists.push((Int(index as i64), list));
    }
    Ok((count, Array(lists)))
}

fn preg_split(pattern: &str, subject: &[u8], limit: i64, flags: i64) -> Result<Value> {
    if flags & !3 != 0 {
        return Err("preg_split() with PREG_SPLIT_OFFSET_CAPTURE".into());
    }
    let (some, delimiters) = (flags & 1 != 0, flags & 2 != 0);
    // '//u': each character.
    if let (Some("" | "u"), -1 | 0, true) = (pattern.strip_prefix("//"), limit, some) {
        return Ok(match pattern {
            "//" => list_of(subject.iter().map(|byte| Text(vec![*byte]))),
            _ => list_of(std::str::from_utf8(subject).map_err(|_| "a text that isn't UTF-8")?.chars().map(|letter| text(&letter.to_string()))),
        });
    }
    let regex = pcre(pattern, subject)?;
    let mut parts = Vec::new();
    let mut start = 0;
    let mut left = if limit == 0 { -1 } else { limit };
    for captures in matches_of(&regex, subject)? {
        let Some(whole) = captures.get(0) else { continue };
        if left == 1 {
            break;
        }
        if !some || whole.start() > start {
            parts.push(Text(subject[start..whole.start()].to_vec()));
            left -= i64::from(left > 0);
        }
        if delimiters {
            // A group that took no part is empty, and after the last one that did there is none.
            let last = (1..captures.len()).rev().find(|index| captures.get(*index).is_some()).unwrap_or(0);
            for index in 1..=last {
                let group = captures.get(index).map(|group| group.as_bytes().to_vec()).unwrap_or_default();
                if !some || !group.is_empty() {
                    parts.push(Text(group));
                }
            }
        }
        start = whole.end();
    }
    if !some || start < subject.len() {
        parts.push(Text(subject[start..].to_vec()));
    }
    Ok(list_of(parts))
}

fn preg_quote(value: &[u8], delimiter: Option<u8>) -> Vec<u8> {
    let mut out = Vec::new();
    for byte in value {
        match byte {
            0 => out.extend(b"\\000"),
            byte if br".\+*?[^]$(){}=!<>|:-#".contains(byte) || Some(*byte) == delimiter => out.extend([b'\\', *byte]),
            byte => out.push(*byte),
        }
    }
    out
}

fn url_decoded(value: &[u8], plus: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < value.len() {
        let code = value.get(at + 1..at + 3).and_then(|code| std::str::from_utf8(code).ok()).filter(|code| code.bytes().all(|byte| byte.is_ascii_hexdigit())).and_then(|code| u8::from_str_radix(code, 16).ok());
        match (value[at], code) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
                continue;
            }
            (b'+', _) if plus => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        at += 1;
    }
    out
}

// --- expect() ----------------------------------------------------------------------

/// What `expect($value)` gives where the evaluator reads it: in a function or a class of the tests.
const EXPECTATION: &str = "Pest\\Expectation";

/// `sent` when the value is of a request whose values went as text.
pub(super) fn expect(value: &Value, negated: bool, sent: bool) -> Value {
    object(EXPECTATION, vec![("value".into(), value.clone()), ("negated".into(), Bool(negated)), ("sent".into(), Bool(sent))])
}

pub(super) fn is_expectation(target: &Value) -> bool {
    expected(target).is_some()
}

/// The value of an expectation, whether `not` came before, and whether the value was sent as text.
fn expected(target: &Value) -> Option<(Value, bool, bool)> {
    let (_, properties) = plain_object(target).filter(|(class, _)| class == EXPECTATION)?;
    let of = |name: &str| properties.iter().find(|(own, _)| own == name).map(|(_, value)| value.clone());
    Some((of("value")?, of("negated")? == Bool(true), of("sent")? == Bool(true)))
}

/// What could have been sent where an address or a form has this text: PHP writes a number and a boolean as it does.
pub(super) fn readings(sent: &Value) -> Vec<Value> {
    let mut could = vec![sent.clone()];
    let Text(bytes) = sent else { return could };
    let Ok(written) = std::str::from_utf8(bytes) else { return could };
    let numbers = [written.parse().ok().map(Int), written.parse().ok().filter(|number: &f64| number.is_finite()).map(Float)];
    could.extend(numbers.into_iter().flatten().filter(|number| string(number).is_ok_and(|number| number == written)));
    if matches!(written, "0" | "1") {
        could.push(Bool(written == "1"));
    }
    could
}

pub(super) fn lost_type(asked: &str) -> Box<dyn std::error::Error> {
    format!("needs PHP ({asked} of a value of an address, which has lost its type)").into()
}

/// Whether what was sent is the other value, as === tells it. None when that hangs on the type that it had.
pub(super) fn typeless(sent: &Value, other: &Value) -> Option<bool> {
    let (Array(items), Array(others)) = (sent, other) else {
        return if *sent != *other && readings(sent).contains(other) || *sent == *other && has_doubt(sent) { None } else { Some(sent == other) };
    };
    // An address has no null and no empty array.
    let unwritten = |value: &Value| matches!(value, Null) || matches!(value, Array(items) if items.is_empty());
    let written: Vec<_> = others.iter().filter(|(key, value)| !unwritten(value) || items.iter().any(|(own, _)| own == key)).collect();
    if items.len() != written.len() {
        return Some(false);
    }
    let mut same = (written.len() == others.len()).then_some(true);
    for ((own, item), (key, other)) in items.iter().zip(written) {
        match typeless(item, other) {
            _ if own != key => return Some(false),
            Some(false) => return Some(false),
            Some(true) => {}
            None => same = None,
        }
    }
    same
}

/// Whether a value that was sent, or one in it, could have had another type.
pub(super) fn has_doubt(sent: &Value) -> bool {
    match sent {
        Array(items) => items.iter().any(|(_, item)| has_doubt(item)),
        value => readings(value).len() > 1,
    }
}

/// Whether one of these is the same surely, or none could be.
pub(super) fn is_sure(mut answers: impl Iterator<Item = Option<bool>>) -> bool {
    let mut doubt = false;
    answers.any(|answer| {
        doubt |= answer.is_none();
        answer == Some(true)
    }) || !doubt
}

/// Whether a matcher says the same of a value that was sent, whichever type it had.
fn is_told(value: &Value, matcher: &str, want: &Value) -> bool {
    if let Array(items) = value {
        return match (matcher, want) {
            ("toBe", _) => typeless(value, want).is_some(),
            ("toContain", _) => is_sure(items.iter().map(|(_, item)| typeless(item, want))),
            ("toBeIn", Array(wants)) => is_sure(wants.iter().map(|(_, want)| typeless(value, want))),
            _ => true,
        };
    }
    // For == a number is as its text. A boolean is not, which stays as it is.
    let is_loose = matches!(matcher, "toEqual" | "toEqualCanonicalizing" | "toEqualWithDelta");
    let could: Vec<Value> = readings(value).into_iter().filter(|one| !is_loose || !matches!(one, Bool(_))).collect();
    if could.len() < 2 {
        return true;
    }
    let mut answers = could.iter().map(|one| one.holds(matcher, want).ok());
    let first = answers.next().flatten();
    answers.all(|answer| answer == first)
}

/// `expect($value)->not`, and `expect($value)->name`, which is what `$value->name` gives to it.
pub(super) fn expectation_property(target: &Value, name: &str) -> Result<Option<Value>> {
    let Some((value, negated, sent)) = expected(target) else { return Ok(None) };
    match name {
        "not" => Ok(Some(expect(&value, !negated, sent))),
        "value" => Ok(Some(value)),
        _ => Err(format!("needs PHP (->{name} of an expectation)").into()),
    }
}

pub(super) fn expectation_method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((value, negated, sent)) = expected(target) else { return Ok(None) };
    #[cfg(rust_data)]
    if !matches!(name, "not" | "and" | "toBeNull" | "toHaveCount" | "toHaveKey") {
        super::data::objects::told_apart(name, &value)?;
    }
    let wants: Vec<(&str, Value)> = match (name, args) {
        ("not", []) => return Ok(Some(expect(&value, !negated, sent))),
        ("and", [other]) => return Ok(Some(expect(other, false, false))),
        // Each text that follows is one more that it has to contain, and not a message.
        ("toContain", [_, ..]) => {
            if negated && args.len() > 1 {
                return Err("needs PHP (not->toContain() of several)".into());
            }
            args.iter().map(|want| (name, want.clone())).collect()
        }
        // The key, and then what is in it, which `==` compares.
        ("toHaveKey", [key, want, ..]) => {
            let Array(items) = &value else { return Err("needs PHP (a key of an object)".into()) };
            super::super::asserted();
            let same = match items.iter().find(|(own, _)| own == key) {
                Some((_, found)) => {
                    let could = if sent { readings(found) } else { Vec::new() };
                    let same = loosely_equal(want, found);
                    if could.iter().any(|one| !matches!(one, Bool(_)) && loosely_equal(want, one) != same) {
                        return Err(lost_type(name));
                    }
                    same.ok_or("needs PHP (a key with a value that PHP compares)")?
                }
                None if matches!(key, Text(key) if key.contains(&b'.')) => return Err("needs PHP (a key with dots)".into()),
                None => false,
            };
            if same == negated {
                let not = if negated { "not " } else { "" };
                return Err(Box::new(super::Failed(format!("{not}toHaveKey({}, {}): got {}", shown(key), shown(want), shown(&value)))));
            }
            return Ok(Some(expect(&value, false, sent)));
        }
        ("toEqualWithDelta", [want, delta, ..]) => vec![(name, list_of([want.clone(), delta.clone()]))],
        // What is left of the arguments is a message.
        _ => match super::super::Expectation::takes(name) {
            Some(0) => vec![(name, Null)],
            Some(1) if !args.is_empty() => vec![(name, args[0].clone())],
            _ => return Err(format!("needs PHP (expect()->{name}())").into()),
        },
    };
    for (matcher, want) in wants {
        if sent && !is_told(&value, matcher, &want) {
            return Err(lost_type(matcher));
        }
        super::super::asserted();
        let expectation = super::super::Expectation { value: value.clone(), negated };
        if let Some(why) = expectation.missed(matcher, &want)? {
            return Err(Box::new(super::Failed(why)));
        }
    }
    // The next matcher is of the same value, without the `not`.
    Ok(Some(expect(&value, false, sent)))
}

// --- Functions ---------------------------------------------------------------------

/// A function of PHP; None for one that isn't here.
pub(super) fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some(value) = of_streams(name, args)? {
        return Ok(Some(value));
    }
    let name = name.trim_start_matches('\\');
    match (name, args) {
        ("strtotime", [value]) => return seconds_of(&string(value)?).map(|seconds| Some(Int(seconds))),
        ("expect", [value]) => return Ok(Some(expect(value, false, false))),
        ("html_entity_decode", [value]) => return Ok(Some(text(&super::answers::entities_decoded(&string(value)?)?))),
        _ => {}
    }
    if let Some(value) = of_arrays(name, args)? {
        return Ok(Some(value));
    }
    if let Some(value) = of_texts(name, args)? {
        return Ok(Some(value));
    }
    of_values(name, args)
}

fn of_arrays(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("array_replace" | "array_replace_recursive", [Array(_), others @ ..]) => {
            fn replaced(target: &Value, with: &Value, deep: bool) -> Result<Value> {
                let mut out = target.clone();
                let Array(items) = with else { return Err("array_replace() of a value that is no array".into()) };
                for (key, item) in items {
                    let value = match out.plain_entry(key) {
                        Some(before @ Array(_)) if deep && matches!(item, Array(_)) => replaced(before, item, deep)?,
                        _ => item.clone(),
                    };
                    out.put(key.clone(), value)?;
                }
                Ok(out)
            }
            others.iter().try_fold(args[0].clone(), |target, with| replaced(&target, with, name.ends_with("recursive")))?
        }
        ("array_merge_recursive", arrays) => {
            fn merged(target: &mut Value, with: &Value) -> Result<()> {
                let Array(items) = with else { return Err("array_merge_recursive() of a value that is no array".into()) };
                for (key, item) in items {
                    if let Int(_) = key {
                        append(target, item.clone())?;
                        continue;
                    }
                    let value = match target.plain_entry(key) {
                        None => item.clone(),
                        Some(before) => {
                            let as_list = |value: &Value| match value {
                                Array(_) => value.clone(),
                                other => list![other.clone()],
                            };
                            let mut both = as_list(before);
                            match item {
                                Array(_) => merged(&mut both, item)?,
                                item => append(&mut both, item.clone())?,
                            }
                            both
                        }
                    };
                    target.put(key.clone(), value)?;
                }
                Ok(())
            }
            let mut out = Array(Vec::new());
            for array in arrays {
                merged(&mut out, array)?;
            }
            out
        }
        ("array_flip", [Array(items)]) => {
            let mut out = Array(Vec::new());
            for (key, item) in items {
                if !matches!(item, Int(_) | Text(_)) {
                    return Err("array_flip() of a value that can't be a key, which warns".into());
                }
                out.put(array_key(item)?, key.clone())?;
            }
            out
        }
        ("array_reverse", [Array(items), rest @ ..]) if rest.len() <= 1 => {
            let keep = rest.first().is_some_and(Value::truthy);
            let items = items.iter().rev().cloned();
            if keep { Array(items.collect()) } else { renumbered(items) }
        }
        ("array_slice", [Array(items), offset, rest @ ..]) if rest.len() <= 2 => {
            let (start, end) = window(items.len(), offset, rest.first())?;
            let keep = rest.get(1).is_some_and(Value::truthy);
            let items = items[start..end].iter().cloned();
            if keep { Array(items.collect()) } else { renumbered(items) }
        }
        ("array_combine", [Array(keys), Array(values)]) if keys.len() == values.len() => {
            let mut out = Array(Vec::new());
            for ((_, key), (_, value)) in keys.iter().zip(values) {
                out.put(array_key(&Text(bytes_of(key)?))?, value.clone())?;
            }
            out
        }
        ("array_chunk", [Array(items), Int(size @ 1..), rest @ ..]) if rest.len() <= 1 => {
            let keep = rest.first().is_some_and(Value::truthy);
            list_of(items.chunks(*size as usize).map(|part| if keep { Array(part.to_vec()) } else { list_of(part.iter().map(|(_, item)| item.clone())) }))
        }
        ("array_pad", [Array(items), Int(size), value]) => {
            let missing = vec![(Int(0), value.clone()); (size.unsigned_abs() as usize).saturating_sub(items.len())];
            if missing.is_empty() {
                return Ok(Some(args[0].clone()));
            }
            let items = items.iter().cloned();
            if *size < 0 { renumbered(missing.into_iter().chain(items)) } else { renumbered(items.chain(missing)) }
        }
        ("array_count_values", [Array(items)]) => {
            let mut out = Array(Vec::new());
            for (_, item) in items {
                if !matches!(item, Int(_) | Text(_)) {
                    return Err("array_count_values() of a value that can't be a key, which warns".into());
                }
                let key = array_key(item)?;
                let count = out.plain_entry(&key).map_or(Ok(0), int_of)?;
                out.put(key, Int(count + 1))?;
            }
            out
        }
        ("array_key_first", [Array(items)]) => items.first().map_or(Null, |(key, _)| key.clone()),
        ("array_key_last", [Array(items)]) => items.last().map_or(Null, |(key, _)| key.clone()),
        ("array_first", [Array(items)]) => items.first().map_or(Null, |(_, item)| item.clone()),
        ("array_last", [Array(items)]) => items.last().map_or(Null, |(_, item)| item.clone()),
        // The place of the array that PHP keeps isn't here, so only the functions that say it themselves.
        ("reset", [Array(items)]) => items.first().map_or(Bool(false), |(_, item)| item.clone()),
        ("end", [Array(items)]) => items.last().map_or(Bool(false), |(_, item)| item.clone()),
        ("array_is_list", [Array(_)]) => Bool(args[0].is_list()),
        ("key_exists", [key, Array(_)]) => Bool(entry(&args[1], key)?.is_some()),
        ("array_product", [Array(items)]) => items.iter().try_fold(Int(1), |product, (_, item)| -> Result<Value> {
            Ok(match (&product, item) {
                (Int(a), Int(b)) => Int(a.checked_mul(*b).ok_or("integer overflow")?),
                (a, b) => Float(a.number()? * b.number()?),
            })
        })?,
        ("array_reduce", [Array(items), function, rest @ ..]) if rest.len() <= 1 => items.iter().try_fold(rest.first().cloned().unwrap_or(Null), |carry, (_, item)| call(function, vec![carry, item.clone()]))?,
        ("array_map", [function, arrays @ ..]) if !arrays.is_empty() && arrays.iter().all(|array| matches!(array, Array(_))) => {
            let arrays: Vec<&Vec<(Value, Value)>> = arrays.iter().filter_map(|array| if let Array(items) = array { Some(items) } else { None }).collect();
            if let [items] = arrays.as_slice() {
                // One array keeps its keys.
                if *function == Null {
                    return Ok(Some(args[1].clone()));
                }
                return Ok(Some(Array(items.iter().map(|(key, item)| Ok((key.clone(), call(function, vec![item.clone()])?))).collect::<Result<_>>()?)));
            }
            let size = arrays.iter().map(|items| items.len()).max().unwrap_or(0);
            let mut out = Vec::new();
            for index in 0..size {
                let row: Vec<Value> = arrays.iter().map(|items| items.get(index).map_or(Null, |(_, item)| item.clone())).collect();
                out.push(if *function == Null { list_of(row) } else { call(function, row)? });
            }
            list_of(out)
        }
        ("array_filter", [Array(items), function, rest @ ..]) if rest.len() <= 1 => {
            let mode = rest.first().map_or(Ok(0), int_of)?;
            let mut out = Vec::new();
            for (key, item) in items {
                let keep = match mode {
                    _ if *function == Null => item.truthy(),
                    0 => call(function, vec![item.clone()])?.truthy(),
                    2 => call(function, vec![key.clone()])?.truthy(),
                    1 => call(function, vec![item.clone(), key.clone()])?.truthy(),
                    other => return Err(format!("array_filter() with the mode {other}").into()),
                };
                if keep {
                    out.push((key.clone(), item.clone()));
                }
            }
            Array(out)
        }
        ("array_find" | "array_find_key" | "array_any" | "array_all", [Array(items), function]) => {
            let mut found = None;
            for (key, item) in items {
                if call(function, vec![item.clone(), key.clone()])?.truthy() != (name == "array_all") {
                    found = Some((key, item));
                    break;
                }
            }
            match name {
                "array_find" => found.map_or(Null, |(_, item)| item.clone()),
                "array_find_key" => found.map_or(Null, |(key, _)| key.clone()),
                "array_any" => Bool(found.is_some()),
                _ => Bool(found.is_none()),
            }
        }
        // array_column($rows, 'name', 'id'), and null for the whole row.
        ("array_column", [Array(rows), column, rest @ ..]) if rest.len() <= 1 => {
            let mut out = Array(Vec::new());
            for (_, row) in rows {
                if !matches!(row, Array(_)) {
                    return Err("array_column() of rows that are no arrays".into());
                }
                let value = if *column == Null { Some(row.clone()) } else { entry(row, column)?.cloned() };
                let Some(value) = value else { continue };
                match rest.first().filter(|by| **by != Null).map(|by| entry(row, by)).transpose()?.flatten() {
                    Some(key) => out.put(array_key(key)?, value)?,
                    None => append(&mut out, value)?,
                }
            }
            out
        }
        ("array_diff_assoc" | "array_intersect_assoc", [Array(items), others @ ..]) if others.iter().all(|other| matches!(other, Array(_))) => {
            let mut out = Vec::new();
            for (key, item) in items {
                let mut among = 0;
                for other in others {
                    if let Some(found) = other.plain_entry(key) {
                        among += usize::from(bytes_of(found)? == bytes_of(item)?);
                    }
                }
                if if name == "array_diff_assoc" { among == 0 } else { among == others.len() } {
                    out.push((key.clone(), item.clone()));
                }
            }
            Array(out)
        }
        ("array_change_key_case", [Array(items), rest @ ..]) => {
            let mut out = Array(Vec::new());
            for (key, item) in items {
                let key = match key {
                    Text(bytes) if rest.first() == Some(&Int(1)) => Text(bytes.to_ascii_uppercase()),
                    Text(bytes) => Text(bytes.to_ascii_lowercase()),
                    key => key.clone(),
                };
                out.put(key, item.clone())?;
            }
            out
        }
        // PHP draws again for each item that the array had and has no more, which only a list is sure not to have.
        ("array_rand", [all @ Array(items)]) if !items.is_empty() && !all.is_list() && STATE.with_borrow(|state| state.twister.is_some()) => {
            return Err("needs PHP (array_rand() of an array with keys, after mt_srand())".into());
        }
        ("array_rand", [Array(items)]) if !items.is_empty() => items[drawn(0, items.len() as i64 - 1) as usize].0.clone(),
        // The largest or the smallest of some texts. Which one PHP gives of two that are equal and not the same isn't said here.
        ("max" | "min", [Array(items)]) if !items.is_empty() => {
            let found = sorted(items, name == "max")?;
            let best = &found[0].1;
            if found.iter().skip(1).any(|(_, item)| item != best && loosely_equal(item, best) != Some(false)) {
                return Err(format!("{name}() of equal values").into());
            }
            best.clone()
        }
        ("max" | "min", [_, _, ..]) => return function(name, &[list_of(args.iter().cloned())]),
        ("range", [Int(from), Int(to), Int(step)]) if *step != 0 => {
            if from < to && *step < 0 {
                return Err("range() of a negative step that goes up, which throws".into());
            }
            let step = step.unsigned_abs() as i64;
            if from != to && step.unsigned_abs() > from.abs_diff(*to) {
                return Err("range() with a step larger than it, which throws".into());
            }
            let size = from.abs_diff(*to) / step.unsigned_abs();
            list_of((0..=size as i64).map(|index| Int(if from <= to { from + index * step } else { from - index * step })))
        }
        ("range", [Text(from), Text(to), rest @ ..]) if from.len() == 1 && to.len() == 1 && !from[0].is_ascii_digit() && !to[0].is_ascii_digit() && rest.len() <= 1 => {
            let step = rest.first().map_or(Ok(1), int_of)?.unsigned_abs() as usize;
            if step == 0 {
                return Err("range() with a step of 0, which throws".into());
            }
            let (from, to) = (from[0], to[0]);
            let letters: Vec<u8> = if from <= to { (from..=to).step_by(step).collect() } else { (to..=from).rev().step_by(step).collect() };
            list_of(letters.into_iter().map(|letter| Text(vec![letter])))
        }
        ("count" | "sizeof", [Array(items)]) => Int(items.len() as i64),
        ("count", [Array(_), Int(1)]) => {
            fn all(value: &Value) -> i64 {
                if let Array(items) = value { items.iter().map(|(_, item)| 1 + all(item)).sum() } else { 0 }
            }
            Int(all(&args[0]))
        }
        ("iterator_to_array", [Array(items), rest @ ..]) => {
            if rest.first().is_none_or(Value::truthy) { args[0].clone() } else { list_of(items.iter().map(|(_, item)| item.clone())) }
        }
        ("head", [Array(items)]) => items.first().map_or(Bool(false), |(_, item)| item.clone()),
        ("last", [Array(items)]) => items.last().map_or(Bool(false), |(_, item)| item.clone()),
        _ => return Ok(None),
    }))
}

fn of_texts(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let bytes = |at: usize| bytes_of(&args[at]);
    let order = |ordering: std::cmp::Ordering| Int(ordering as i64);
    // How long each part of the text is.
    let size = |given: Option<&Value>, other: i64| -> Result<usize> {
        usize::try_from(given.map_or(Ok(other), int_of)?).ok().filter(|size| *size > 0).ok_or_else(|| format!("{name}() of this length, which throws").into())
    };
    // Where a part is, after an offset that counts from the end when it is negative.
    let position = |haystack: &[u8], needle: &[u8], offset: Option<&Value>| -> Result<Value> {
        let offset = offset.map_or(Ok(0), int_of)?;
        let start = if offset < 0 { haystack.len() as i64 + offset } else { offset };
        if start < 0 || start > haystack.len() as i64 {
            return Err(format!("{name}() with an offset outside of the text, which throws").into());
        }
        Ok(find_bytes(&haystack[start as usize..], needle).map_or(Bool(false), |at| Int(at as i64 + start)))
    };
    Ok(Some(match (name, args) {
        ("substr", [_, offset, rest @ ..]) if rest.len() <= 1 => {
            let value = bytes(0)?;
            let (start, end) = window(value.len(), offset, rest.first())?;
            Text(value[start..end].to_vec())
        }
        ("mb_substr", [value, offset, rest @ ..]) if rest.len() <= 1 => {
            let letters: Vec<char> = utf8(value)?.chars().collect();
            let (start, end) = window(letters.len(), offset, rest.first())?;
            text(&letters[start..end].iter().collect::<String>())
        }
        ("substr_replace", [Text(value), replacement, offset, rest @ ..]) if rest.len() <= 1 && !matches!(replacement, Array(_)) => {
            let (start, end) = window(value.len(), offset, rest.first())?;
            Text([&value[..start], &bytes_of(replacement)?, &value[end..]].concat())
        }
        ("strpos", [_, _, rest @ ..]) if rest.len() <= 1 => position(&bytes(0)?, &bytes(1)?, rest.first())?,
        ("stripos", [_, _, rest @ ..]) if rest.len() <= 1 => position(&bytes(0)?.to_ascii_lowercase(), &bytes(1)?.to_ascii_lowercase(), rest.first())?,
        ("strrpos", [_, _]) => {
            let (haystack, needle) = (bytes(0)?, bytes(1)?);
            if needle.is_empty() { Int(haystack.len() as i64) } else { haystack.windows(needle.len()).rposition(|part| part == needle).map_or(Bool(false), |at| Int(at as i64)) }
        }
        ("mb_strpos", [value, part]) => {
            let (value, part) = (utf8(value)?, utf8(part)?);
            value.find(&part).map_or(Bool(false), |at| Int(value[..at].chars().count() as i64))
        }
        ("strstr" | "stristr", [_, _, rest @ ..]) if rest.len() <= 1 => {
            let (value, part) = (bytes(0)?, bytes(1)?);
            let found = if name == "strstr" { find_bytes(&value, &part) } else { find_bytes(&value.to_ascii_lowercase(), &part.to_ascii_lowercase()) };
            match found {
                None => Bool(false),
                Some(at) if rest.first().is_some_and(Value::truthy) => Text(value[..at].to_vec()),
                Some(at) => Text(value[at..].to_vec()),
            }
        }
        ("strrchr", [_, _]) => {
            let (value, part) = (bytes(0)?, bytes(1)?);
            let letter = part.first().copied().unwrap_or(0);
            value.iter().rposition(|byte| *byte == letter).map_or(Bool(false), |at| Text(value[at..].to_vec()))
        }
        ("substr_count", [_, _]) => {
            let (value, part) = (bytes(0)?, bytes(1)?);
            if part.is_empty() {
                return Err("substr_count() of an empty text, which throws".into());
            }
            Int(split_bytes(&value, &part).len() as i64 - 1)
        }
        ("str_pad" | "mb_str_pad", [value, Int(size), rest @ ..]) if rest.len() <= 2 => {
            let glue = rest.first().map_or(Ok(b" ".to_vec()), bytes_of)?;
            let side = rest.get(1).map_or(Ok(1), int_of)?;
            // By bytes, or by characters.
            let pieces = |bytes: Vec<u8>| -> Result<Vec<Vec<u8>>> {
                Ok(if name == "str_pad" { bytes.into_iter().map(|byte| vec![byte]).collect() } else { utf8(&Text(bytes))?.chars().map(|letter| letter.to_string().into_bytes()).collect() })
            };
            let (value, glue) = (pieces(bytes_of(value)?)?, pieces(glue)?);
            if glue.is_empty() {
                return Err(format!("{name}() with an empty padding, which throws").into());
            }
            let missing = usize::try_from(*size).unwrap_or(0).saturating_sub(value.len());
            let before = match side {
                0 => missing,
                1 => 0,
                2 => missing / 2,
                other => return Err(format!("{name}() on the side {other}, which throws").into()),
            };
            let fill = |count: usize| glue.iter().cycle().take(count).flatten().copied().collect::<Vec<u8>>();
            Text([fill(before), value.concat(), fill(missing - before)].concat())
        }
        ("str_split", [_, rest @ ..]) if rest.len() <= 1 => {
            list_of(bytes(0)?.chunks(size(rest.first(), 1)?).map(|part| Text(part.to_vec())))
        }
        ("mb_str_split", [value, rest @ ..]) if rest.len() <= 1 => {
            list_of(utf8(value)?.chars().collect::<Vec<_>>().chunks(size(rest.first(), 1)?).map(|part| text(&part.iter().collect::<String>())))
        }
        ("chunk_split", [_, rest @ ..]) if rest.len() <= 2 => {
            let size = size(rest.first(), 76)?;
            let end = rest.get(1).map_or(Ok(b"\r\n".to_vec()), bytes_of)?;
            let value = bytes(0)?;
            if value.is_empty() {
                return Ok(Some(Text(end)));
            }
            Text(value.chunks(size).flat_map(|part| [part, &end].concat()).collect())
        }
        ("wordwrap", [_, rest @ ..]) if rest.len() <= 3 => {
            let value = bytes(0)?;
            if value.is_empty() {
                return Ok(Some(text("")));
            }
            Text(wordwrap(&value, rest.first().map_or(Ok(75), int_of)?, &rest.get(1).map_or(Ok(b"\n".to_vec()), bytes_of)?, rest.get(2).is_some_and(Value::truthy))?)
        }
        ("lcfirst", [_]) => {
            let mut value = bytes(0)?;
            if let Some(first) = value.first_mut() {
                first.make_ascii_lowercase();
            }
            Text(value)
        }
        ("ucwords", [_, rest @ ..]) if rest.len() <= 1 => {
            let ends = rest.first().map_or(Ok(b" \t\r\n\x0c\x0b".to_vec()), bytes_of)?;
            let mut start = true;
            Text(
                bytes(0)?
                    .into_iter()
                    .map(|byte| {
                        let written = if start { byte.to_ascii_uppercase() } else { byte };
                        // PHP looks for the separator in what it has written.
                        start = ends.contains(&written);
                        written
                    })
                    .collect(),
            )
        }
        ("strrev", [_]) => Text(bytes(0)?.into_iter().rev().collect()),
        ("strip_tags", [_] | [_, Null]) => Text(without_tags(&bytes(0)?)),
        ("nl2br", [_]) => {
            let value = bytes(0)?;
            let (mut out, mut at) = (Vec::new(), 0);
            while at < value.len() {
                if matches!(value[at], b'\n' | b'\r') {
                    out.extend(b"<br />");
                    out.push(value[at]);
                    // "\r\n" and "\n\r" are one break.
                    if value.get(at + 1).is_some_and(|next| matches!(next, b'\n' | b'\r') && *next != value[at]) {
                        at += 1;
                        out.push(value[at]);
                    }
                } else {
                    out.push(value[at]);
                }
                at += 1;
            }
            Text(out)
        }
        ("strcmp", [_, _]) => Int(byte_order(&bytes(0)?, &bytes(1)?)?),
        ("strcasecmp", [_, _]) => Int(caseless(&bytes(0)?, &bytes(1)?)),
        ("strncmp" | "strncasecmp", [_, _, Int(size @ 0..)]) => {
            let cut = |at: usize| -> Result<Vec<u8>> {
                let mut value = bytes(at)?;
                value.truncate(*size as usize);
                Ok(value)
            };
            let (a, b) = (cut(0)?, cut(1)?);
            Int(if name == "strncmp" { byte_order(&a, &b)? } else { caseless(&a, &b) })
        }
        ("strnatcmp" | "strnatcasecmp", [_, _]) => order(natural(&bytes(0)?, &bytes(1)?, name == "strnatcasecmp")),
        ("substr_compare", [_, _, Int(offset), rest @ ..]) if rest.len() <= 2 => {
            let (whole, mut b) = (bytes(0)?, bytes(1)?);
            let start = if *offset < 0 { (whole.len() as i64 + offset).max(0) } else { *offset } as usize;
            let mut a = whole.get(start..).ok_or("substr_compare() from past the end, which throws")?.to_vec();
            match rest.first() {
                None | Some(Null) => {}
                Some(Int(size @ 0..)) => {
                    a.truncate(*size as usize);
                    b.truncate(*size as usize);
                }
                Some(_) => return Err("substr_compare() of a negative length, which throws".into()),
            }
            Int(if rest.get(1).is_some_and(Value::truthy) { caseless(&a, &b) } else { byte_order(&a, &b)? })
        }
        ("str_ireplace", [search, replace, _]) if !matches!(search, Array(_)) && !matches!(replace, Array(_)) => {
            let (search, replace, value) = (bytes(0)?.to_ascii_lowercase(), bytes(1)?, bytes(2)?);
            if search.is_empty() {
                return Ok(Some(Text(value)));
            }
            let lower = value.to_ascii_lowercase();
            let (mut out, mut at) = (Vec::new(), 0);
            while let Some(found) = find_bytes(&lower[at..], &search) {
                out.extend(&value[at..at + found]);
                out.extend(&replace);
                at += found + search.len();
            }
            out.extend(&value[at..]);
            Text(out)
        }
        // Each search of a list, in every text of another one.
        ("str_replace" | "str_ireplace", [search, replace, Array(subjects)]) if !subjects.iter().any(|(_, subject)| matches!(subject, Array(_))) => Array(subjects.iter().map(|(key, subject)| Ok((key.clone(), super::function(name, vec![search.clone(), replace.clone(), subject.clone()])?))).collect::<Result<_>>()?),
        // Each search of a list, one after another, with its replacement.
        ("str_ireplace" | "preg_replace", [Array(searches), replace, subject]) => {
            let mut subject = subject.clone();
            for (index, (_, search)) in searches.iter().enumerate() {
                let replacement = match replace {
                    Array(replacements) => replacements.get(index).map_or_else(|| text(""), |(_, value)| value.clone()),
                    other => other.clone(),
                };
                subject = super::function(name, vec![search.clone(), replacement, subject])?;
            }
            subject
        }
        ("explode", [separator, _, Int(limit)]) => {
            let (separator, value) = (bytes_of(separator)?, bytes(1)?);
            if separator.is_empty() {
                return Err("explode() with an empty separator, which throws".into());
            }
            let mut parts: Vec<Vec<u8>> = split_bytes(&value, &separator).into_iter().map(<[u8]>::to_vec).collect();
            match *limit {
                // Without the last ones.
                limit if limit < 0 => parts.truncate(parts.len().saturating_sub(limit.unsigned_abs() as usize)),
                // The last one has the rest.
                limit => {
                    let keep = (limit.max(1) as usize - 1).min(parts.len() - 1);
                    let rest = parts.split_off(keep).join(&separator[..]);
                    parts.push(rest);
                }
            }
            list_of(parts.into_iter().map(Text))
        }
        ("implode" | "join", [Array(items)]) => super::function("implode", vec![text(""), Array(items.clone())])?,
        ("implode" | "join", [Array(_), glue @ Text(_)]) => super::function("implode", vec![glue.clone(), args[0].clone()])?,
        ("join", [_, Array(_)]) => super::function("implode", args.to_vec())?,
        ("chop", rest) => super::function("rtrim", rest.to_vec())?,
        ("sprintf", [format, values @ ..]) => Text(formatted(&bytes_of(format)?, values)?),
        ("vsprintf", [format, Array(values)]) => Text(formatted(&bytes_of(format)?, &values.iter().map(|(_, value)| value.clone()).collect::<Vec<_>>())?),
        ("number_format", [number, rest @ ..]) if rest.len() <= 3 => {
            let glue = |at: usize, other: &str| rest.get(at).filter(|glue| **glue != Null).map_or(Ok(other.to_owned()), string);
            text(&number_format(number.number()?, rest.first().map_or(Ok(0), int_of)?, &glue(1, ".")?, &glue(2, ",")?)?)
        }
        ("bcadd" | "bcsub" | "bcmul" | "bcdiv" | "bcmod", [one, other, rest @ ..]) if matches!(rest, [] | [Null | Int(_)]) => text(&exact(name, &string(one)?, &string(other)?, scale_of(rest)?)?),
        ("bccomp", [one, other, rest @ ..]) if matches!(rest, [] | [Null | Int(_)]) => {
            let scale = scale_of(rest)?;
            let (one, other) = (Exact::read(&string(one)?)?.cut(scale), Exact::read(&string(other)?)?.cut(scale));
            Int(one.against(&other) as i64)
        }
        ("escapeshellarg", [value]) => {
            let value = utf8(value)?;
            if value.contains('\0') {
                return Err("escapeshellarg() of a null byte, which throws".into());
            }
            text(&format!("'{}'", value.replace('\'', "'\\''")))
        }
        ("var_export", [value, Bool(true)]) => Text(super::answers::exported(value, 0)?),
        ("pack", [codes, values @ ..]) => Text(packed(&string(codes)?, values)?),
        ("str_getcsv", [line, rest @ ..]) => match row_of_csv(&bytes_of(line)?, 0, &marks_of_csv(rest)?) {
            (Some(row), end) if end >= bytes_of(line)?.len() => row,
            // PHP leaves the line break in the last field.
            _ => return Err("needs PHP (str_getcsv() of more than a line)".into()),
        },
        ("sha1" | "md5", [value, Bool(binary)]) => match function(name, std::slice::from_ref(value))?.ok_or("a hash")? {
            hash if *binary => function("hex2bin", &[hash])?.ok_or("hex2bin()")?,
            hash => hash,
        },
        ("iterator_count", [items @ Array(_)]) => super::function("count", vec![items.clone()])?,
        ("md5", [_]) => hashed(&bytes(0)?),
        ("sha1", [_]) => text(&sha1_hex(&bytes(0)?)),
        ("hash", [algorithm, value]) => match string(algorithm)?.as_str() {
            "md5" => hashed(&bytes_of(value)?),
            "sha1" => text(&sha1_hex(&bytes_of(value)?)),
            "xxh128" => match xxh128(&bytes_of(value)?) {
                Some(hash) => text(&format!("{hash:032x}")),
                None => return Err("needs PHP (hash('xxh128') of more than 240 bytes)".into()),
            },
            "crc32b" => text(&format!("{:08x}", crc32(&bytes_of(value)?))),
            other => return Err(format!("hash() with {other}").into()),
        },
        ("hash_equals", [Text(a), Text(b)]) => Bool(a == b),
        ("bin2hex", [_]) => text(&hex_of(&bytes(0)?)),
        ("hex2bin", [_]) => {
            let value = bytes(0)?;
            if value.len() % 2 != 0 || !value.iter().all(u8::is_ascii_hexdigit) {
                return Err("hex2bin() of a text that is no hexadecimal, which warns".into());
            }
            Text(value.chunks(2).filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect())
        }
        ("dechex", [Int(number)]) => text(&format!("{number:x}")),
        ("decbin", [Int(number)]) => text(&format!("{number:b}")),
        ("decoct", [Int(number)]) => text(&format!("{number:o}")),
        ("hexdec" | "bindec" | "octdec", [_]) => {
            let value = string(&args[0])?;
            let radix = match name { "hexdec" => 16, "bindec" => 2, _ => 8 };
            Int(if value.is_empty() { 0 } else { i64::from_str_radix(&value, radix).map_err(|_| format!("{name}() of {value:?}"))? })
        }
        ("ord", [_]) => Int(i64::from(bytes(0)?.first().copied().unwrap_or(0))),
        ("chr", [Int(number)]) => Text(vec![number.rem_euclid(256) as u8]),
        ("addslashes", [_]) => Text(bytes(0)?.into_iter().flat_map(|byte| match byte { 0 => b"\\0".to_vec(), b'\'' | b'"' | b'\\' => vec![b'\\', byte], byte => vec![byte] }).collect()),
        ("addcslashes", [_, _]) => {
            let listed = in_a_mask(name, &bytes(1)?)?;
            Text(bytes(0)?.into_iter().flat_map(|byte| match byte {
                _ if !listed.contains(&byte) => vec![byte],
                7..=13 => vec![b'\\', b"abtnvfr"[usize::from(byte - 7)]],
                32..=126 => vec![b'\\', byte],
                _ => format!("\\{byte:03o}").into_bytes(),
            }).collect())
        }
        ("htmlspecialchars", [value, Int(flags), rest @ ..])
            if flags & !(3 | 8 | 48) == 0 && flags & 3 != 1 && rest.first().is_none_or(|kind| *kind == Null || string(kind).is_ok_and(|kind| kind.eq_ignore_ascii_case("utf-8"))) && rest.get(1).is_none_or(|again| *again == Bool(true)) =>
        {
            let mut escaped = utf8(value)?.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            if flags & 2 != 0 {
                escaped = escaped.replace('"', "&quot;");
            }
            // HTML 4.01 has no name for this one.
            if flags & 1 != 0 {
                escaped = escaped.replace('\'', if flags & 48 == 0 { "&#039;" } else { "&apos;" });
            }
            text(&escaped)
        }
        ("mb_trim" | "mb_ltrim" | "mb_rtrim", [value]) => {
            let blank = |letter: char| matches!(letter, ' ' | '\u{c}' | '\n' | '\r' | '\t' | '\u{b}' | '\0' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{85}' | '\u{180e}');
            let value = utf8(value)?;
            text(match name {
                "mb_ltrim" => value.trim_start_matches(blank),
                "mb_rtrim" => value.trim_end_matches(blank),
                _ => value.trim_matches(blank),
            })
        }
        ("hash", [algorithm, value, Bool(binary)]) => match super::function("hash", vec![algorithm.clone(), value.clone()])? {
            hash if *binary => function("hex2bin", &[hash])?.ok_or("hex2bin()")?,
            hash => hash,
        },
        ("htmlspecialchars", [_]) => super::function("e", args.to_vec())?,
        ("htmlspecialchars_decode", [_]) => text(&utf8(&args[0])?.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#039;", "'").replace("&#39;", "'").replace("&amp;", "&")),
        ("urldecode" | "rawurldecode", [_]) => Text(url_decoded(&bytes(0)?, name == "urldecode")),
        ("strspn" | "strcspn", [_, set]) => {
            let set = bytes_of(set)?;
            Int(bytes(0)?.iter().take_while(|byte| set.contains(byte) == (name == "strspn")).count() as i64)
        }
        ("ctype_digit" | "ctype_alpha" | "ctype_alnum" | "ctype_upper" | "ctype_lower" | "ctype_space" | "ctype_xdigit" | "ctype_punct", [Text(value)]) if value.is_ascii() => {
            let is = |byte: &u8| match name {
                "ctype_digit" => byte.is_ascii_digit(),
                "ctype_alpha" => byte.is_ascii_alphabetic(),
                "ctype_alnum" => byte.is_ascii_alphanumeric(),
                "ctype_upper" => byte.is_ascii_uppercase(),
                "ctype_lower" => byte.is_ascii_lowercase(),
                "ctype_space" => matches!(byte, b' ' | b'\t'..=b'\r'),
                "ctype_xdigit" => byte.is_ascii_hexdigit(),
                _ => byte.is_ascii_punctuation(),
            };
            Bool(!value.is_empty() && value.iter().all(is))
        }
        // FILTER_VALIDATE_INT, _BOOL and _EMAIL, with FILTER_NULL_ON_FAILURE.
        ("filter_var", [Text(_) | Int(_) | Float(_) | Bool(_) | Null, Int(filter @ (257 | 258 | 274)), rest @ ..]) if matches!(rest, [] | [Int(0 | 134_217_728)]) => {
            let or_null = matches!(rest, [Int(134_217_728)]);
            let value = string(&args[0])?;
            // PHP leaves these letters out before it looks, but for an address.
            let trimmed = value.trim_matches([' ', '\t', '\n', '\r', '\u{b}', '\0']);
            let found = match filter {
                257 => {
                    let digits = trimmed.strip_prefix(['-', '+']).unwrap_or(trimmed);
                    let is_whole = digits == "0" || (!digits.starts_with('0') && !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit()));
                    if is_whole { trimmed.parse().ok().map(Int) } else { None }
                }
                258 => match trimmed.to_ascii_lowercase().as_str() {
                    "1" | "true" | "on" | "yes" => Some(Bool(true)),
                    "0" | "false" | "off" | "no" | "" => Some(Bool(false)),
                    _ => None,
                },
                _ if value.contains(['"', '[']) => return Err("needs PHP (filter_var() of an address with a quoted part or an IP)".into()),
                _ => is_address(&value).then(|| text(&value)),
            };
            found.unwrap_or(if or_null { Null } else { Bool(false) })
        }
        // FILTER_VALIDATE_IP, with FILTER_FLAG_IPV4, _IPV6, _NO_PRIV_RANGE and _NO_RES_RANGE.
        ("filter_var", [Text(_), Int(275), rest @ ..]) if matches!(rest, [] | [Int(_)]) => {
            let flags = if let [Int(flags)] = rest { *flags } else { 0 };
            let has = |flag: i64| flags & flag != 0;
            let (v4, v6, no_private, no_reserved) = (has(1 << 20), has(1 << 21), has(1 << 23), has(1 << 22));
            if flags & !(0b1111 << 20) != 0 {
                return Err("needs PHP (filter_var() with other flags)".into());
            }
            let value = string(&args[0])?;
            let is_one = match value.parse::<std::net::IpAddr>() {
                Err(_) => false,
                Ok(std::net::IpAddr::V4(address)) => {
                    let first = address.octets()[0];
                    let is_reserved = first == 0 || first >= 240 || address.is_loopback() || address.is_link_local();
                    (v4 || !v6) && !(no_private && address.is_private()) && !(no_reserved && is_reserved)
                }
                Ok(std::net::IpAddr::V6(_)) if no_reserved && (v6 || !v4) => return Err("needs PHP (filter_var() of the ranges of IPv6)".into()),
                Ok(std::net::IpAddr::V6(address)) => (v6 || !v4) && !(no_private && address.octets()[0] & 0xfe == 0xfc),
            };
            if is_one { text(&value) } else { Bool(false) }
        }
        ("mb_strlen", [value]) => Int(utf8(value)?.chars().count() as i64),
        ("mb_check_encoding", [value, rest @ ..]) if rest.first().is_none_or(|kind| string(kind).is_ok_and(|kind| kind.eq_ignore_ascii_case("utf-8"))) => Bool(std::str::from_utf8(&bytes_of(value)?).is_ok()),
        ("mb_strtoupper" | "mb_strtolower" | "mb_strlen" | "mb_substr_count", [value, kind]) if string(kind)?.eq_ignore_ascii_case("utf-8") => super::function(name, vec![value.clone()])?,
        ("mb_convert_encoding", [value @ Text(_), to @ Text(_), from @ ..]) if matches!(from, [] | [Null | Text(_)]) => {
            let from = if let [from @ Text(_)] = from { string(from)? } else { "UTF-8".to_owned() };
            encoded(&bytes_of(value)?, &string(to)?, &from)?
        }
        ("mb_substr_count", [value, part]) if *part != text("") => Int(utf8(value)?.matches(&utf8(part)?).count() as i64),
        ("trim" | "ltrim" | "rtrim", [_, set]) => {
            let all = in_a_mask(name, &bytes_of(set)?)?;
            let value = bytes(0)?;
            let start = if name == "rtrim" { 0 } else { value.iter().take_while(|byte| all.contains(byte)).count() };
            let end = if name == "ltrim" { 0 } else { value[start..].iter().rev().take_while(|byte| all.contains(byte)).count() };
            Text(value[start..value.len() - end].to_vec())
        }
        ("levenshtein", [_, _]) => {
            let (from, to) = (bytes(0)?, bytes(1)?);
            let mut row: Vec<i64> = (0..=to.len() as i64).collect();
            for (index, a) in from.iter().enumerate() {
                let mut corner = std::mem::replace(&mut row[0], index as i64 + 1);
                for (at, b) in to.iter().enumerate() {
                    let next = (corner + i64::from(a != b)).min(row[at] + 1).min(row[at + 1] + 1);
                    corner = std::mem::replace(&mut row[at + 1], next);
                }
            }
            Int(row[to.len()])
        }
        ("preg_quote", [_, rest @ ..]) if rest.len() <= 1 => Text(preg_quote(&bytes(0)?, rest.first().filter(|mark| **mark != Null).map(bytes_of).transpose()?.and_then(|mark| mark.first().copied()))),
        ("preg_split", [pattern, _, rest @ ..]) if rest.len() <= 2 => preg_split(&string(pattern)?, &bytes(1)?, rest.first().filter(|limit| **limit != Null).map_or(Ok(-1), int_of)?, rest.get(1).map_or(Ok(0), int_of)?)?,
        ("preg_match_all", [pattern, _]) => match_all(&string(pattern)?, &bytes(1)?, 1)?.0,
        ("preg_grep", [pattern, Array(items)]) => {
            let mut out = Vec::new();
            for (key, item) in items {
                if preg_match(&string(pattern)?, &bytes_of(item)?)?.is_some() {
                    out.push((key.clone(), item.clone()));
                }
            }
            Array(out)
        }
        ("preg_replace_callback", [pattern, function, subject]) if !matches!(pattern, Array(_)) && !matches!(subject, Array(_)) => {
            let subject = bytes_of(subject)?;
            let regex = pcre(&string(pattern)?, &subject)?;
            let (mut out, mut at) = (Vec::new(), 0);
            for captures in matches_of(&regex, &subject)? {
                let Some(whole) = captures.get(0) else { continue };
                out.extend(&subject[at..whole.start()]);
                out.extend(bytes_of(&call(function, vec![groups(&regex, &captures)])?)?);
                at = whole.end();
            }
            out.extend(&subject[at..]);
            Text(out)
        }
        _ => return Ok(None),
    }))
}

pub(super) fn of_values(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let numeric = |value: &Value| -> Result<f64> {
        match value {
            Int(_) | Float(_) => value.number(),
            Bool(flag) => Ok(f64::from(u8::from(*flag))),
            Text(bytes) => Number::read(bytes).map(|number| number.float).ok_or_else(|| format!("{name}() of a text that is no number").into()),
            other => Err(format!("{name}() of {}", shown(other)).into()),
        }
    };
    Ok(Some(match (name, args) {
        ("floor", [value]) => Float(numeric(value)?.floor()),
        ("ceil", [value]) => Float(numeric(value)?.ceil()),
        ("round", [value, rest @ ..]) if rest.len() <= 1 => {
            let (number, places) = (numeric(value)?, rest.first().map_or(Ok(0), int_of)?);
            // Up to PHP 8.3 a number of so many digits stays as it is.
            if number.fract() != 0.0 && places > 0 && number.abs().log10() + places as f64 >= 15.0 {
                return Err("round() to more than 15 digits, which depends on the version of PHP".into());
            }
            Float(rounded(number, places))
        }
        ("sqrt", [value]) => Float(numeric(value)?.sqrt()),
        ("dirname", [path, Int(levels)]) if *levels > 0 => {
            let mut path = utf8(path)?;
            for _ in 0..*levels {
                let kept = path.trim_end_matches('/');
                path = match kept.rfind('/') {
                    _ if kept.is_empty() => if path.is_empty() { String::new() } else { "/".into() },
                    None => ".".into(),
                    Some(at) => match kept[..at].trim_end_matches('/') {
                        "" => "/".into(),
                        folder => folder.to_owned(),
                    },
                };
            }
            text(&path)
        }
        ("pi", []) => Float(std::f64::consts::PI),
        ("fmod", [a, b]) => Float(numeric(a)? % numeric(b)?),
        ("fdiv", [a, b]) => Float(numeric(a)? / numeric(b)?),
        ("intdiv", [Int(a), Int(b)]) => Int(a.checked_div(*b).ok_or("intdiv() by zero, which throws")?),
        ("pow", [a, b]) => power(a, b)?,
        ("is_nan", [Int(_) | Float(_)]) => Bool(args[0].number()?.is_nan()),
        ("is_finite", [Int(_) | Float(_)]) => Bool(args[0].number()?.is_finite()),
        ("is_infinite", [Int(_) | Float(_)]) => Bool(args[0].number()?.is_infinite()),
        ("rand" | "mt_rand", [Int(from), Int(to)]) if from <= to => Int(drawn(*from, *to)),
        ("rand" | "mt_rand", []) => Int(drawn(0, i64::from(u32::MAX)) >> 1),
        ("mt_getrandmax" | "getrandmax", []) => Int(i64::from(i32::MAX)),
        ("mt_srand" | "srand", [Int(seed)]) => {
            STATE.with_borrow_mut(|state| state.twister = Some(Twister::new(*seed as u32)));
            Null
        }
        ("random_int", [Int(from), Int(to)]) if from <= to => Int((i128::from(*from) + i128::from(next_random()) % (i128::from(*to) - i128::from(*from) + 1)) as i64),
        ("floatval" | "doubleval", [value]) => super::function("(float)", vec![value.clone()])?,
        ("boolval", [value]) => Bool(value.truthy()),
        ("is_integer" | "is_long", [value]) => Bool(matches!(value, Int(_))),
        ("is_double", [value]) => Bool(matches!(value, Float(_))),
        ("is_scalar", [value @ (Null | Bool(_) | Int(_) | Float(_) | Text(_) | Array(_))]) => Bool(!matches!(value, Null | Array(_))),
        ("is_iterable" | "is_countable", [value @ (Null | Bool(_) | Int(_) | Float(_) | Text(_) | Array(_))]) => Bool(matches!(value, Array(_))),
        ("gettype", [value]) => text(match value {
            Null => "NULL",
            Bool(_) => "boolean",
            Int(_) => "integer",
            Float(_) => "double",
            Text(_) => "string",
            Array(_) => "array",
            _ => "object",
        }),
        ("get_debug_type", [value @ (Null | Bool(_) | Int(_) | Float(_) | Text(_) | Array(_))]) => text(match value {
            Null => "null",
            Bool(_) => "bool",
            Int(_) => "int",
            Float(_) => "float",
            Text(_) => "string",
            _ => "array",
        }),
        ("str", [value]) => stringable_of(text(&string(value)?)),
        // An exception that PHP threw here keeps the class that it is of.
        ("get_class" | "get_debug_type", [value @ Object(_)]) if thrown_class(value).is_some() => thrown_class(value).unwrap_or(Null),
        ("get_class" | "get_debug_type", [value @ Object(_)]) => match model(value).map(|found| found.class).or_else(|| plain_object(value).map(|(class, _)| class)) {
            Some(class) if !class.contains('#') => text(class.trim_start_matches('\\')),
            _ => return Ok(None),
        },
        ("get_object_vars", [value @ Object(_)]) => match plain_object(value) {
            // PHP's array turns the names that are whole numbers into integers.
            Some((class, properties)) if class == "stdClass" => Array(properties.into_iter().map(|(name, value)| Ok((array_key(&text(&name))?, value))).collect::<Result<_>>()?),
            // The properties of a data object are the public ones.
            Some((class, properties)) if super::laravel_data::class_of(&class).is_some() => Array(properties.into_iter().map(|(name, value)| (text(&name), value)).collect()),
            _ => return Ok(None),
        },
        // A name that isn't of an enum of the application says nothing here.
        ("enum_exists", [name, ..]) if crate::factories::ENUMS.iter().any(|(owner, ..)| *name == text(owner) && !crate::factories::CONSTANTS.contains(owner)) => Bool(true),
        ("spl_object_id", [Object(id)]) => Int(*id as i64),
        ("call_user_func", [function, rest @ ..]) => call(function, rest.to_vec())?,
        ("call_user_func_array", [function, Array(rest)]) if rest.iter().all(|(key, _)| matches!(key, Int(_))) => call(function, rest.iter().map(|(_, value)| value.clone()).collect())?,
        ("value", [function @ Callback(_), rest @ ..]) => call(function, rest.to_vec())?,
        ("value", [value, ..]) => value.clone(),
        // with($value), with($value, fn): what the function gives of it.
        ("with", [value]) => value.clone(),
        ("with", [value, function @ Callback(_)]) => call(function, vec![value.clone()])?,
        ("transform", [value, function @ Callback(_), rest @ ..]) if rest.len() <= 1 => {
            // Laravel's filled(): not null, not a blank text and not an empty array.
            if blank(value)? {
                match rest.first() {
                    Some(function @ Callback(_)) => call(function, vec![value.clone()])?,
                    other => other.cloned().unwrap_or(Null),
                }
            } else {
                call(function, vec![value.clone()])?
            }
        }
        ("blank", [value]) => Bool(blank(value)?),
        ("filled", [value]) => Bool(!blank(value)?),
        ("usleep", [Int(time @ 0..)]) => {
            std::thread::sleep(std::time::Duration::from_micros(*time as u64));
            Null
        }
        ("sleep", [Int(time @ 0..)]) => {
            std::thread::sleep(std::time::Duration::from_secs(*time as u64));
            Int(0)
        }
        ("hrtime", [flag]) if flag.truthy() => Int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos() as i64),
        ("json_validate", [json]) => Bool(parse_json(&bytes_of(json)?).is_some()),
        ("mb_convert_case", [value, Int(2)]) => {
            let mut out = String::new();
            let mut within = false;
            for letter in utf8(value)?.chars() {
                // These have rules of their own, or nobody has asked for them.
                if matches!(letter, 'ß' | '\u{130}' | '\u{1c4}'..='\u{1cc}' | '\u{1f1}'..='\u{1f3}') || letter >= '\u{250}' && !matches!(letter, '\u{2018}' | '\u{2019}' | '\u{3041}'..='\u{3096}' | '\u{4e00}'..='\u{9fff}' | '\u{1f300}'..='\u{1f3fa}' | '\u{1f400}'..='\u{1f64f}') {
                    return Err(format!("the title case of {letter:?}").into());
                }
                if within { out.extend(letter.to_lowercase()) } else { out.extend(letter.to_uppercase()) }
                // An apostrophe and the like are within a word.
                if !matches!(letter, '\'' | '.' | ':' | '^' | '`' | '¨' | '\u{ad}' | '¯' | '´' | '·' | '¸' | '\u{2018}' | '\u{2019}') {
                    within = letter.is_lowercase() || letter.is_uppercase();
                }
            }
            text(&out)
        }
        ("microtime", [flag]) if flag.truthy() => Float(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs_f64()),
        ("gc_collect_cycles", []) => Int(0),
        ("checkdate", [Int(month), Int(day), Int(year)]) => {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let days = match month {
                2 => 28 + i64::from(leap),
                4 | 6 | 9 | 11 => 30,
                1..=12 => 31,
                _ => 0,
            };
            Bool((1..=32767).contains(year) && (1..=days).contains(day))
        }
        // date($format): the clock of the test, unless it says a time.
        ("date" | "gmdate", [format, rest @ ..]) if rest.len() <= 1 => {
            let time = match rest.first() {
                None | Some(Null) => std::time::SystemTime::now().try_into()?,
                Some(time) => laravel::time::Timestamp::from_second(int_of(time)?)?,
            };
            let time = if name == "date" { clock(time) } else { time.to_zoned_datetime(laravel::time::tz::TimeZone::UTC) };
            text(&time.strftime(&strftime_of(&string(format)?)?).to_string())
        }
        _ => return Ok(None),
    }))
}

/// strtotime(): a relative time is from the clock of the machine, which no test moves, and `UTC` is the zone of its text.
fn seconds_of(value: &str) -> Result<i64> {
    let value = value.trim();
    let (moment, is_utc) = value.strip_suffix(" UTC").map_or((value, false), |moment| (moment.trim_end(), true));
    let has_year = moment.get(..5).is_some_and(|year| year.ends_with('-') && year[..4].bytes().all(|byte| byte.is_ascii_digit()));
    if let Some(time) = if has_year { None } else { time_from(std::time::SystemTime::now().try_into()?, moment) } {
        if is_utc && !moment.eq_ignore_ascii_case("now") {
            return Err("needs PHP (strtotime() of a relative time in UTC)".into());
        }
        return Ok(time.as_second());
    }
    Ok(match (is_utc, moment.len()) {
        (true, 10) => parse_time(&format!("{moment}T00:00:00Z")),
        (true, _) => parse_time(&format!("{moment}Z")),
        (false, _) => parse_time(moment),
    }?
    .as_second())
}

/// Laravel's blank(): null, a text of spaces and an empty array.
fn blank(value: &Value) -> Result<bool> {
    Ok(match value {
        Null => true,
        Text(bytes) => crate::trim_bytes("trim", bytes, b" \n\r\t\x0b\0").is_empty(),
        Array(items) => items.is_empty(),
        Bool(_) | Int(_) | Float(_) => false,
        other => return Err(format!("blank() of {}", shown(other)).into()),
    })
}

// --- Laravel's Arr, Str and Number ----------------------------------------------------

/// What an array has at `a.b` as Arr reads it: the whole key first, and then each part, where `*` is a key as any other.
fn entry_at<'a>(target: &'a Value, path: &Value) -> Result<Option<&'a Value>> {
    if !matches!(path, Int(_) | Text(_)) {
        return Err(format!("needs PHP (the key {} of an array)", shown(path)).into());
    }
    if let Some(found) = target.plain_entry(&array_key(path)?) {
        return Ok(Some(found));
    }
    let mut found = target;
    for key in string(path)?.split('.') {
        match found.plain_entry(&array_key(&text(key))?) {
            Some(next) if matches!(found, Array(_)) => found = next,
            _ => return Ok(None),
        }
    }
    Ok(Some(found))
}

/// A static method of Laravel's helpers that needs no application.
pub(super) fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let has = |target: &Value, path: &Value| -> Result<bool> { Ok(entry_at(target, path)?.is_some()) };
    // As `(array) $keys` reads them.
    let listed_keys = |keys: &Value| match keys {
        Array(keys) => keys.iter().map(|(_, key)| key.clone()).collect(),
        Null => Vec::new(),
        key => vec![key.clone()],
    };
    Ok(Some(match (class, name, args) {
        ("Arr", "has", [target @ Array(items), keys]) => {
            let keys = listed_keys(keys);
            if items.is_empty() || keys.is_empty() {
                return Ok(Some(Bool(false)));
            }
            Bool(keys.iter().try_fold(true, |all, key| -> Result<bool> { Ok(all && has(target, key)?) })?)
        }
        ("Arr", "hasAny", [target @ Array(_), keys]) => Bool(listed_keys(keys).iter().try_fold(false, |any, key| -> Result<bool> { Ok(any || has(target, key)?) })?),
        ("Arr", "except", [target @ Array(_), keys]) => listed_keys(keys).iter().try_fold(target.clone(), |target, key| match key {
            Int(_) | Text(_) => forgotten(&target, &string(key)?),
            key => Err(format!("needs PHP (except() with the key {})", shown(key)).into()),
        })?,
        ("Arr", "only", [Array(items), keys]) => {
            let keys = listed_keys(keys);
            // array_flip() leaves out the others with a warning, which Laravel throws.
            if let Some(key) = keys.iter().find(|key| !matches!(key, Int(_) | Text(_))) {
                return Err(format!("needs PHP (only() with the key {})", shown(key)).into());
            }
            let keys = keys.iter().map(array_key).collect::<Result<Vec<_>>>()?;
            Array(items.iter().filter(|(key, _)| keys.contains(key)).cloned().collect())
        }
        ("Arr", "get", [Array(_), Null, rest @ ..]) if rest.len() <= 1 => args[0].clone(),
        ("Arr", "get", [target, path, rest @ ..]) if rest.len() <= 1 => {
            if matches!(target, Array(_)) {
                if let Some(found) = entry_at(target, path)? {
                    return Ok(Some(found.clone()));
                }
            }
            return super::function("value", vec![rest.first().cloned().unwrap_or(Null)]).map(Some);
        }
        // Arr::get() that refuses a value of another type.
        ("Arr", "array" | "integer" | "string" | "float" | "boolean", [Array(_), key, ..]) if args.len() <= 3 => {
            let found = static_call("Arr", "get", args)?.unwrap_or(Null);
            let is_own = |value: &Value| matches!((name, value), ("array", Array(_)) | ("string", Text(_)) | ("integer", Int(_)) | ("float", Float(_)) | ("boolean", Bool(_)) | (_, Null | Callback(_)));
            if !args[2..].iter().all(is_own) {
                return Err(format!("needs PHP (Arr::{name}() with a default of another type)").into());
            }
            let is = match (name, &found) {
                ("array", Array(_)) | ("integer", Int(_)) | ("string", Text(_)) | ("float", Float(_)) | ("boolean", Bool(_)) => return Ok(Some(found)),
                (_, Null) => "NULL",
                (_, Array(_)) => "array",
                (_, Int(_)) => "integer",
                (_, Text(_)) => "string",
                (_, Float(_)) => "double",
                (_, Bool(_)) => "boolean",
                _ => return Ok(None),
            };
            let article = if matches!(name, "array" | "integer") { "an" } else { "a" };
            let message = format!("Array value for key [{}] must be {article} {name}, {is} found.", string(key)?);
            return Err(thrown(&exception("InvalidArgumentException", &[text(&message)]).ok_or("an exception")??)?);
        }
        ("Arr", "wrap", [value]) => match value {
            Null => list![],
            Array(_) => value.clone(),
            other => list![other.clone()],
        },
        ("Arr", "undot", [value]) => undot(value)?,
        ("Arr", "dot", [value @ Array(_), rest @ ..]) if rest.is_empty() => {
            fn dotted(value: &Value, before: &str, out: &mut Value) -> Result<()> {
                for (key, item) in array_items(value.clone()) {
                    let name = format!("{before}{}", string(&key)?);
                    match &item {
                        Array(items) if !items.is_empty() => dotted(&item, &format!("{name}."), out)?,
                        _ => put_key(out, text(&name), item)?,
                    }
                }
                Ok(())
            }
            let mut out = list![];
            dotted(value, "", &mut out)?;
            out
        }
        ("Arr", "first" | "last", [Array(items)]) => if name == "first" { items.first() } else { items.last() }.map_or(Null, |(_, item)| item.clone()),
        ("Arr", "first" | "last", [Array(items), function @ Callback(_), rest @ ..]) if rest.len() <= 1 => {
            let ordered: Vec<&(Value, Value)> = if name == "first" { items.iter().collect() } else { items.iter().rev().collect() };
            for (key, item) in ordered {
                if call(function, vec![item.clone(), key.clone()])?.truthy() {
                    return Ok(Some(item.clone()));
                }
            }
            return super::function("value", vec![rest.first().cloned().unwrap_or(Null)]).map(Some);
        }
        ("Arr", "flatten", [Array(items), levels @ ..]) => collected(items, "flatten", levels)?.ok_or("a list")?,
        ("Arr", "collapse", [Array(items)]) => collected(items, "collapse", &[])?.ok_or("a list")?,
        ("Arr", "pluck", [Array(items), rest @ ..]) => match rest {
            [path, by] => collected(items, "pluck", &[path.clone(), by.clone()])?.ok_or("a list")?,
            [path] => list_of(items.iter().map(|(_, item)| super::function("data_get", vec![item.clone(), path.clone()])).collect::<Result<Vec<_>>>()?),
            _ => return Ok(None),
        },
        ("Arr", "where", [items, function]) => super::function("array_filter", vec![items.clone(), function.clone(), Int(1)])?,
        ("Arr", "map", [Array(items), function]) => Array(items.iter().map(|(key, item)| Ok((key.clone(), call(function, vec![item.clone(), key.clone()])?))).collect::<Result<_>>()?),
        ("Arr", "isAssoc", [value @ Array(_)]) => Bool(!value.is_list()),
        ("Arr", "isList", [value @ Array(_)]) => Bool(value.is_list()),
        ("Arr", "exists", [value @ Array(_), key]) => Bool(entry(value, key)?.is_some()),
        ("DB", "raw", [sql @ Text(_)]) => super::object(EXPRESSION, vec![("value".into(), sql.clone())]),
        ("Str", "of", [value]) => stringable_of(text(&string(value)?)),
        // It takes a line break for a space, and what isn't seen away.
        ("Str", "ascii", [value]) if utf8(value)?.contains(|letter: char| letter.is_control()) => return Err("needs PHP (Str::ascii() of a letter that isn't seen)".into()),
        ("Str", "ascii", [value]) => text(&plain_letters(&utf8(value)?).ok_or("needs PHP (Str::ascii() of a letter that some languages write otherwise)")?),
        // Another alphabet needs the tables of its package.
        ("Str", "transliterate", [value]) if bytes_of(value)?.iter().all(|byte| matches!(byte, b' '..=b'~')) => text(&utf8(value)?),
        ("Str", "slug", [value, rest @ ..]) if rest.len() <= 1 => {
            let separator = rest.first().map_or(Ok("-".to_owned()), string)?;
            text(&slug(&string(value)?, &separator).ok_or("Str::slug() of letters that PHP transliterates")?)
        }
        ("Collection", "make" | "wrap", [value @ Array(_)]) => value.clone(),
        ("Collection", "make" | "empty", []) => list![],
        ("Collection", "range", [from, to]) => super::function("range", vec![from.clone(), to.clone()])?,
        ("Collection", "times", [Int(count), rest @ ..]) if rest.len() <= 1 => {
            let numbers = (1..=*count).map(Int);
            match rest.first() {
                None | Some(Null) => list_of(numbers),
                Some(function) => list_of(numbers.map(|number| call(function, vec![number])).collect::<Result<Vec<_>>>()?),
            }
        }
        ("Str", "contains", [value, needles, rest @ ..]) if rest.len() <= 1 => {
            let fold = rest.first().is_some_and(Value::truthy);
            let read = |value: &Value| -> Result<String> { Ok(if fold { utf8(value)?.to_lowercase() } else { utf8(value)? }) };
            let value = read(value)?;
            let mut found = false;
            for needle in each_of(needles) {
                let needle = read(&needle)?;
                found |= !needle.is_empty() && value.contains(&needle);
            }
            Bool(found)
        }
        ("Str", "startsWith" | "endsWith", [value, needles]) => {
            let value = bytes_of(value)?;
            let mut found = false;
            for needle in each_of(needles) {
                let needle = bytes_of(&needle)?;
                found |= !needle.is_empty() && if name == "startsWith" { value.starts_with(&needle) } else { value.ends_with(&needle) };
            }
            Bool(found)
        }
        // Its end is cut of its spaces, and the mark isn't counted.
        ("Str", "limit", [given, rest @ ..]) if rest.len() <= 2 => {
            let value = utf8(given)?;
            // Laravel counts the columns of a terminal, where some letters take two.
            if !value.chars().all(|letter| (letter as u32) < 0x300) {
                return Err("Str::limit() of letters that may be two columns wide".into());
            }
            let limit = usize::try_from(rest.first().map_or(Ok(100), int_of)?).map_err(|_| "Str::limit() of a negative number")?;
            // What it leaves as it was has its type too: a number, or null.
            if value.chars().count() <= limit {
                return Ok(Some(given.clone()));
            }
            let cut: String = value.chars().take(limit).collect();
            text(&format!("{}{}", cut.trim_end_matches([' ', '\t', '\n', '\r', '\0', '\x0b']), rest.get(1).map_or(Ok("...".to_owned()), string)?))
        }
        ("Str", "after" | "before" | "afterLast" | "beforeLast", [given, mark]) => {
            let (value, mark) = (utf8(given)?, utf8(mark)?);
            let at = if name.ends_with("Last") { value.rfind(&mark) } else { value.find(&mark) };
            if mark.is_empty() || at.is_none() && name != "after" {
                return Ok(Some(given.clone()));
            }
            text(match at {
                None => &value,
                Some(at) if name.starts_with("after") => &value[at + mark.len()..],
                Some(at) => &value[..at],
            })
        }
        ("Str", "length", [value]) => Int(utf8(value)?.chars().count() as i64),
        ("Str", "substr", [value, rest @ ..]) => super::function("mb_substr", std::iter::once(value.clone()).chain(rest.iter().cloned()).collect())?,
        ("Str", "ucfirst", [value]) => {
            let value = utf8(value)?;
            let mut letters = value.chars();
            text(&letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>()).unwrap_or_default())
        }
        ("Str", "replace", [search, replace, subject]) => super::function("str_replace", vec![search.clone(), replace.clone(), subject.clone()])?,
        ("Str", "repeat", [value, times]) if *value != Null => super::function("str_repeat", vec![value.clone(), times.clone()])?,
        ("Str", "trim", [value]) if has_plain_spaces(&utf8(value)?) => text(utf8(value)?.trim_matches([' ', '\n', '\r', '\t', '\x0b', '\0'])),
        ("Str", "squish", [value]) if has_plain_spaces(&utf8(value)?) => text(&utf8(value)?.split_ascii_whitespace().collect::<Vec<_>>().join(" ")),
        ("Str", "start", [value, prefix]) => {
            let (value, prefix) = (utf8(value)?, utf8(prefix)?);
            if prefix.is_empty() {
                return Err("Str::start() of nothing".into());
            }
            text(&format!("{prefix}{}", value.trim_start_matches(prefix.as_str())))
        }
        ("Str", "finish", [value, end]) => {
            let (value, end) = (utf8(value)?, utf8(end)?);
            if end.is_empty() {
                return Err("Str::finish() of nothing".into());
            }
            text(&format!("{}{end}", value.trim_end_matches(end.as_str())))
        }
        // The form of an English word.
        ("Str", "plural", [Text(_)] | [Text(_), Int(_) | Array(_)]) | ("Str", "singular", [Text(_)]) => {
            let word = utf8(&args[0])?;
            let count = match args.get(1) {
                Some(Int(count)) => count.unsigned_abs(),
                Some(Array(items)) => items.len() as u64,
                _ => 2,
            };
            use laravel::str::Str;
            let (one, many) = (word.as_str().singular(), word.as_str().plural());
            if name == "plural" && (count == 1 || matches!(word.to_ascii_lowercase().as_str(), "recommended" | "related")) {
                return Ok(Some(args[0].clone()));
            }
            // Doctrine's rules go on with a word that has the form already (childrens, focu), and these don't.
            let has_it = if name == "plural" { one != word } else { one == word && word.ends_with(['s', 'S']) || word.to_ascii_lowercase().ends_with("are") || word.to_ascii_lowercase().ends_with("ice") };
            let last = word.rsplit([' ', '-', '_']).next().unwrap_or_default();
            if has_it || word.contains('\n') || last.len() < 2 || !last.bytes().all(|letter| letter.is_ascii_alphabetic()) {
                return Err(format!("Str::{name}() of {word:?}").into());
            }
            let made = text(if name == "plural" { &many } else { &one });
            // In the case that the word has.
            for of_case in ["mb_strtolower", "mb_strtoupper", "ucfirst", "ucwords"] {
                if super::function(of_case, vec![args[0].clone()])? == args[0] {
                    return super::function(of_case, vec![made]).map(Some);
                }
            }
            made
        }
        ("Str", "isUuid", [Text(value)]) => {
            let bytes = value.as_slice();
            Bool(bytes.len() == 36 && bytes.iter().enumerate().all(|(at, byte)| if matches!(at, 8 | 13 | 18 | 23) { *byte == b'-' } else { byte.is_ascii_hexdigit() }))
        }
        ("Str", "padLeft" | "padRight" | "padBoth", [value, size, rest @ ..]) if rest.len() <= 1 => {
            let side = match name { "padLeft" => 0, "padRight" => 1, _ => 2 };
            super::function("mb_str_pad", vec![value.clone(), size.clone(), rest.first().cloned().unwrap_or_else(|| text(" ")), Int(side)])?
        }
        _ => return Ok(None),
    }))
}

/// Whether the spaces of a text are those of ASCII: Laravel takes out others, and letters that nobody sees.
fn has_plain_spaces(value: &str) -> bool {
    value.chars().all(|letter| letter.is_ascii() || letter < '\u{250}' && letter.is_alphanumeric())
}

/// `\R` of a pattern, any line break, in the words of the regex crate.
pub(super) fn line_breaks(pattern: &str, unicode: bool) -> String {
    let more = if unicode { "\\x{85}\\x{2028}\\x{2029}" } else { "\\x85" };
    let mut out = String::new();
    let mut letters = pattern.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            out.push(letter);
            continue;
        }
        match letters.next() {
            Some('R') => out.push_str(&format!("(?:\\r\\n|[\\n\\x0b\\x0c\\r{more}])")),
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

// --- JSON ----------------------------------------------------------------------------

/// json_decode() with what follows the text: arrays when it says so, and stdClass objects otherwise.
pub(super) fn decoded(json: &[u8], rest: &[Value]) -> Result<Option<Value>> {
    let depth = usize::try_from(rest.get(1).map_or(Ok(512), int_of)?).ok().filter(|depth| *depth > 0).ok_or("needs PHP (json_decode() with a depth of less than 1)")?;
    let flags = rest.get(2).map_or(Ok(0), int_of)?;
    // JSON_INVALID_UTF8_IGNORE and JSON_INVALID_UTF8_SUBSTITUTE
    if flags & (1 << 20 | 1 << 21) != 0 && std::str::from_utf8(json).is_err() {
        return Err("needs PHP (json_decode() of bytes that are no UTF-8, with a flag for them)".into());
    }
    // JSON_BIGINT_AS_STRING
    let is_big_text = flags & 2 != 0;
    let found = crate::parse_json_with(json, depth, is_big_text);
    if rest.first().is_some_and(Value::truthy) || flags & 1 != 0 && rest.first().is_none_or(|given| *given == Null) {
        return Ok(found);
    }
    // What the parser refuses is no JSON. One without an object is the same in both ways.
    if found.is_none() || !json.contains(&b'{') {
        return Ok(found);
    }
    if is_big_text && found != crate::parse_json_with(json, depth, false) {
        return Err("needs PHP (json_decode() of an object with a number that is too big)".into());
    }
    const NAMELESS: &str = "a property that starts with \\0";
    struct Seen;
    impl<'de> serde::de::DeserializeSeed<'de> for Seen {
        type Value = Value;
        fn deserialize<D: serde::Deserializer<'de>>(self, given: D) -> std::result::Result<Value, D::Error> {
            given.deserialize_any(self)
        }
    }
    impl<'de> serde::de::Visitor<'de> for Seen {
        type Value = Value;
        fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
            out.write_str("JSON")
        }
        fn visit_unit<E>(self) -> std::result::Result<Value, E> {
            Ok(Null)
        }
        fn visit_bool<E>(self, value: bool) -> std::result::Result<Value, E> {
            Ok(Bool(value))
        }
        fn visit_i64<E>(self, value: i64) -> std::result::Result<Value, E> {
            Ok(Int(value))
        }
        // A number that PHP's int doesn't hold is a float.
        fn visit_u64<E>(self, value: u64) -> std::result::Result<Value, E> {
            Ok(i64::try_from(value).map_or(Float(value as f64), Int))
        }
        fn visit_f64<E>(self, value: f64) -> std::result::Result<Value, E> {
            Ok(Float(value))
        }
        fn visit_str<E>(self, value: &str) -> std::result::Result<Value, E> {
            Ok(text(value))
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut items: A) -> std::result::Result<Value, A::Error> {
            let mut found = Vec::new();
            while let Some(item) = items.next_element_seed(Seen)? {
                found.push(item);
            }
            Ok(list_of(found))
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut items: A) -> std::result::Result<Value, A::Error> {
            let mut found: Vec<(String, Value)> = Vec::new();
            while let Some(name) = items.next_key::<String>()? {
                // PHP has no property with such a name, and gives null for the whole.
                if name.starts_with('\0') {
                    return Err(serde::de::Error::custom(NAMELESS));
                }
                let value = items.next_value_seed(Seen)?;
                match found.iter_mut().find(|(known, _)| *known == name) {
                    Some((_, before)) => *before = value,
                    None => found.push((name, value)),
                }
            }
            Ok(object("stdClass", found))
        }
    }
    use serde::de::DeserializeSeed as _;
    match Seen.deserialize(&mut serde_json::Deserializer::from_slice(json)) {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.to_string().starts_with(NAMELESS) => Ok(None),
        // A number that no float holds, or too many levels.
        Err(error) => Err(format!("needs PHP (json_decode(): {error})").into()),
    }
}

pub(super) const JSON_FORCE_OBJECT: i64 = 16;
const JSON_PRETTY_PRINT: i64 = 128;
/// Those that laid_out() and php_json() do: the four JSON_HEX_*, JSON_FORCE_OBJECT and JSON_PRETTY_PRINT.
pub(super) const JSON_FLAGS: i64 = 1 | 2 | 4 | 8 | JSON_FORCE_OBJECT | JSON_PRETTY_PRINT;

/// What json_encode() wrote, with the flags that change only how it looks.
pub(super) fn laid_out(json: &str, flags: i64) -> String {
    if flags & (JSON_FLAGS & !JSON_FORCE_OBJECT) == 0 {
        return json.to_owned();
    }
    let pretty = flags & JSON_PRETTY_PRINT != 0;
    let mut out = String::new();
    let mut depth = 0;
    let mut quoted = false;
    let mut letters = json.chars().peekable();
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"    ".repeat(depth));
    };
    while let Some(letter) = letters.next() {
        match letter {
            '\\' if quoted => {
                let next = letters.next().unwrap_or_default();
                if next == '"' && flags & 8 != 0 {
                    out.push_str("\\u0022");
                } else {
                    out.push('\\');
                    out.push(next);
                }
            }
            '<' if quoted && flags & 1 != 0 => out.push_str("\\u003C"),
            '>' if quoted && flags & 1 != 0 => out.push_str("\\u003E"),
            '&' if quoted && flags & 2 != 0 => out.push_str("\\u0026"),
            '\'' if quoted && flags & 4 != 0 => out.push_str("\\u0027"),
            '"' => {
                quoted = !quoted;
                out.push('"');
            }
            '[' | '{' if !quoted && pretty => {
                out.push(letter);
                // An empty one stays on its line.
                if let Some(end) = letters.next_if(|next| matches!(next, ']' | '}')) {
                    out.push(end);
                } else {
                    depth += 1;
                    line(&mut out, depth);
                }
            }
            ']' | '}' if !quoted && pretty => {
                depth -= 1;
                line(&mut out, depth);
                out.push(letter);
            }
            ',' if !quoted && pretty => {
                out.push(',');
                line(&mut out, depth);
            }
            ':' if !quoted && pretty => out.push_str(": "),
            other => out.push(other),
        }
    }
    out
}

// --- What a tool of laravel/mcp is asked, and what it answers ------------------------------

/// `app(CreateTask::class)->handle(new Request([...]))->content()`: the tool is the application's, so a helper of the
/// project answers for it (`CreateTask->handle`), with `tools::answer()`.
pub mod tools {
    use super::*;

    pub const REQUEST: &str = "Laravel\\Mcp\\Request";
    pub const RESPONSE: &str = "Laravel\\Mcp\\Response";
    pub const RESPONSES: &str = "Laravel\\Mcp\\ResponseFactory";
    pub const TEXT: &str = "Laravel\\Mcp\\Server\\Content\\Text";
    pub const STRUCTURED: &str = "Laravel\\Mcp\\Server\\Content\\StructuredContentText";

    fn property(properties: &[(String, Value)], name: &str) -> Value {
        properties.iter().find(|(known, _)| known == name).map_or(Null, |(_, value)| value.clone())
    }

    /// `Response::text($said)`, or `Response::error($said)`.
    pub fn answer(said: &str, is_error: bool) -> Value {
        response(TEXT, text(said), is_error)
    }

    fn response(content: &str, said: Value, is_error: bool) -> Value {
        object(RESPONSE, vec![("content".into(), object(content, vec![("text".into(), said)])), ("isError".into(), Bool(is_error))])
    }

    /// Laravel's flags: JSON_UNESCAPED_SLASHES and JSON_UNESCAPED_UNICODE.
    fn json(value: &Value) -> Result<Value> {
        match super::super::rust_backend::function("json_encode", vec![value.clone(), Int(64 | 256)])? {
            said @ Text(_) => Ok(said),
            _ => Err("needs PHP (an answer of a tool that JSON can't tell)".into()),
        }
    }

    pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
        if class != RESPONSE {
            return Ok(None);
        }
        Ok(Some(match (name, args) {
            ("text" | "error", [said @ Text(_)]) => response(TEXT, said.clone(), name == "error"),
            ("json", [content]) => response(TEXT, json(content)?, false),
            ("structured", [given @ Array(items)]) if !items.is_empty() => {
                object(RESPONSES, vec![("responses".into(), list![response(STRUCTURED, json(given)?, false)]), ("structured".into(), given.clone())])
            }
            ("make", [one]) if plain_object(one).is_some_and(|(class, _)| class == RESPONSE) => object(RESPONSES, vec![("responses".into(), list![one.clone()]), ("structured".into(), Null)]),
            _ => return Err(format!("needs PHP (Response::{name}() of a tool)").into()),
        }))
    }

    pub fn method(class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
        let has = |name: &str| property(properties, name);
        Ok(Some(match (class, name, args) {
            (RESPONSE, "content", []) => has("content"),
            (RESPONSE, "isError", []) => has("isError"),
            (RESPONSE, "isNotification", []) => Bool(false),
            (RESPONSES, "responses", []) => has("responses"),
            (RESPONSES, "getStructuredContent", []) => has("structured"),
            (TEXT | STRUCTURED, "__toString", []) => has("text"),
            (TEXT | STRUCTURED, "toArray", []) => Array(vec![(text("type"), text("text")), (text("text"), has("text"))]),
            (REQUEST, "all" | "toArray", []) => has("arguments"),
            (REQUEST, "get", [key @ Text(_), rest @ ..]) if rest.len() <= 1 => {
                super::super::rust_backend::function("data_get", [&[has("arguments"), key.clone()], rest].concat())?
            }
            (RESPONSE | RESPONSES | TEXT | STRUCTURED | REQUEST, ..) => return Err(format!("needs PHP (->{name}() of what a tool of laravel/mcp is asked or answers)").into()),
            _ => return Ok(None),
        }))
    }
}

// --- Str::of() -----------------------------------------------------------------------

const STRINGABLE: &str = "Illuminate\\Support\\Stringable";
const HTML: &str = "Illuminate\\Support\\HtmlString";

/// The bytes of a list of letters, where 'a..z' goes from one byte to another.
fn in_a_mask(name: &str, set: &[u8]) -> Result<Vec<u8>> {
    let (mut all, mut at) = (Vec::new(), 0);
    while at < set.len() {
        match (set.get(at + 1..at + 3), set.get(at + 3)) {
            (Some(b".."), Some(end)) if *end >= set[at] => {
                all.extend(set[at]..=*end);
                at += 4;
            }
            (Some(b".."), _) => return Err(format!("{name}() with an incomplete range, which warns").into()),
            _ => {
                all.push(set[at]);
                at += 1;
            }
        }
    }
    Ok(all)
}

/// The text of `str('...')`, of Str::of() and of an HtmlString.
pub(super) fn stringable(value: &Value) -> Option<Value> {
    if let Some(text) = super::xml::simple_text(value) {
        return Some(text);
    }
    plain_object(value).filter(|(class, _)| class == STRINGABLE || class == HTML || class == REFLECTED_TYPE || class == tools::TEXT || class == tools::STRUCTURED).map(|(_, parts)| parts[0].1.clone())
}

pub(super) fn is_html(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == HTML)
}

fn stringable_of(value: Value) -> Value {
    object(STRINGABLE, vec![("value".into(), value)])
}

fn of_stringable(value: &Value, name: &str, args: &[Value]) -> Result<Value> {
    // Where the function of Str has the text: after what it looks for, and what takes its place.
    let whole = |name: &str| {
        let at = match name {
            "is" | "isMatch" | "test" | "match" | "matchAll" | "remove" | "swap" => 1,
            name if name.starts_with("replace") => 2,
            _ => 0,
        };
        let mut given = args.to_vec();
        given.insert(at.min(args.len()), value.clone());
        given
    };
    Ok(match (name, args) {
        ("toString" | "value" | "__toString" | "jsonSerialize", []) => value.clone(),
        ("toHtmlString", []) => object(HTML, vec![("html".into(), value.clone())]),
        ("append", parts) => stringable_of(text(&parts.iter().try_fold(string(value)?, |all, part| -> Result<String> { Ok(all + &string(part)?) })?)),
        ("prepend", parts) => stringable_of(text(&(parts.iter().map(string).collect::<Result<String>>()? + &string(value)?))),
        ("explode", [mark]) => super::function("explode", vec![mark.clone(), value.clone()])?,
        ("isEmpty", []) => Bool(string(value)?.is_empty()),
        ("isNotEmpty", []) => Bool(!string(value)?.is_empty()),
        ("exactly", [other @ (Text(_) | Object(_))]) => Bool(string(value)? == string(other)?),
        ("exactly", [_]) => Bool(false),
        ("toInteger", []) => super::function("intval", vec![value.clone()])?,
        ("pipe", [function @ Callback(_)]) => stringable_of(text(&string(&super::invoke(function, vec![stringable_of(value.clone())])?)?)),
        _ => match super::static_call("Illuminate\\Support\\Str", name, whole(name))? {
            made @ Text(_) if !matches!(name, "charAt" | "excerpt" | "when" | "unless") => stringable_of(made),
            other => other,
        },
    })
}

/// Str::ascii() of letters that it writes the same in any language, or None.
fn plain_letters(value: &str) -> Option<String> {
    let mut plain = String::new();
    for letter in value.chars() {
        plain.push_str(match letter {
            letter if letter.is_ascii() => {
                plain.push(letter);
                continue;
            }
            'á' | 'à' | 'â' | 'ã' => "a",
            'Á' | 'À' | 'Â' | 'Ã' => "A",
            'é' | 'è' | 'ê' | 'ë' => "e",
            'É' | 'È' | 'Ê' | 'Ë' => "E",
            'í' | 'ì' | 'î' | 'ï' => "i",
            'Í' | 'Ì' | 'Î' | 'Ï' => "I",
            'ó' | 'ò' | 'ô' | 'õ' => "o",
            'Ó' | 'Ò' | 'Ô' | 'Õ' => "O",
            'ú' | 'ù' | 'û' => "u",
            'Ú' | 'Ù' | 'Û' => "U",
            'ñ' => "n",
            'Ñ' => "N",
            'ç' => "c",
            'Ç' => "C",
            _ => return None,
        });
    }
    Some(plain)
}

/// Str::slug() of such a text, or None.
fn slug(value: &str, separator: &str) -> Option<String> {
    let plain = plain_letters(value)?;
    // The other separator becomes this one, `@` its word, and what is no letter, number or space goes.
    let other = if separator == "-" { '_' } else { '-' };
    let mark = separator.chars().next()?;
    // Laravel's pattern reads a longer separator, or one with letters, as the letters that it has.
    if separator.chars().count() > 1 || mark.is_alphanumeric() {
        return None;
    }
    let words = plain.replace(other, separator).replace('@', &format!("{separator}at{separator}")).to_lowercase();
    let kept: String = words.chars().filter(|letter| *letter == mark || letter.is_ascii_alphanumeric() || letter.is_ascii_whitespace()).collect();
    Some(kept.split(|letter: char| letter == mark || letter.is_ascii_whitespace()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(separator))
}

/// What Windows-1252 has from 0x80 to 0x9F; five of them are no letter, and PHP leaves those as they are.
const OF_WINDOWS: [u32; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161,
    0x203A, 0x0153, 0, 0x017E, 0x0178,
];

/// `mb_convert_encoding()` between UTF-8, ISO-8859-1, Windows-1252, ASCII and UTF-16. A letter that the other one lacks is `?`.
fn encoded(bytes: &[u8], to: &str, from: &str) -> Result<Value> {
    let unknown = |name: &str| -> Box<dyn std::error::Error> { format!("needs PHP (mb_convert_encoding() with {name})").into() };
    let short = |name: &str| match name.to_ascii_lowercase().as_str() {
        "utf-8" | "utf8" => Some("utf-8"),
        "iso-8859-1" | "iso8859-1" | "latin1" => Some("latin1"),
        "windows-1252" | "cp1252" => Some("windows"),
        "ascii" | "us-ascii" => Some("ascii"),
        "utf-16le" => Some("utf-16le"),
        "utf-16be" | "utf-16" => Some("utf-16be"),
        _ => None,
    };
    let (source, target) = (short(from).ok_or_else(|| unknown(from))?, short(to).ok_or_else(|| unknown(to))?);
    // PHP writes a `?` for each mistake in the bytes, and what one is depends on the encoding.
    let broken = || -> Box<dyn std::error::Error> { format!("needs PHP (mb_convert_encoding() of bytes that aren't {from})").into() };
    let letters: Vec<char> = match source {
        "utf-8" => std::str::from_utf8(bytes).map_err(|_| broken())?.chars().collect(),
        "latin1" => bytes.iter().map(|byte| char::from(*byte)).collect(),
        "windows" => bytes
            .iter()
            .map(|byte| match byte {
                0x80..=0x9F => char::from_u32(OF_WINDOWS[usize::from(byte - 0x80)]).filter(|letter| *letter != '\0').unwrap_or(char::from(*byte)),
                byte => char::from(*byte),
            })
            .collect(),
        "ascii" if bytes.is_ascii() => bytes.iter().map(|byte| char::from(*byte)).collect(),
        "utf-16le" | "utf-16be" if bytes.len() % 2 == 0 && !(from.eq_ignore_ascii_case("utf-16") && matches!(bytes, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..])) => {
            let units = bytes.chunks_exact(2).map(|pair| if source == "utf-16le" { u16::from_le_bytes([pair[0], pair[1]]) } else { u16::from_be_bytes([pair[0], pair[1]]) });
            char::decode_utf16(units).collect::<std::result::Result<_, _>>().map_err(|_| broken())?
        }
        _ => return Err(broken()),
    };
    let mut out = Vec::new();
    for letter in letters {
        let code = u32::from(letter);
        match target {
            "utf-8" => out.extend(letter.encode_utf8(&mut [0; 4]).bytes()),
            "utf-16le" => out.extend(letter.encode_utf16(&mut [0; 2]).iter().flat_map(|unit| unit.to_le_bytes())),
            "utf-16be" => out.extend(letter.encode_utf16(&mut [0; 2]).iter().flat_map(|unit| unit.to_be_bytes())),
            "windows" if (0x80..0xA0).contains(&code) => return Err(unknown("a control character")),
            "windows" if OF_WINDOWS.contains(&code) && code != 0 => out.push(0x80 + OF_WINDOWS.iter().position(|known| *known == code).unwrap_or_default() as u8),
            _ => out.push(u8::try_from(code).ok().filter(|byte| target != "ascii" || byte.is_ascii()).unwrap_or(b'?')),
        }
    }
    Ok(Text(out))
}

// --- In the words of PHP ------------------------------------------------------------------

/// What Laravel and Carbon do in a few words of PHP, which the evaluator reads as it reads a step. A parameter has its
/// type where PHP or Laravel would do another thing with a value of another one.
pub(super) fn in_php(class: &str, name: &str) -> Option<&'static str> {
    Some(match (class, name) {
        ("", "array_keys") => {
            "function (array $array, $wanted, bool $strict = false) { $all = []; foreach ($array as $key => $value) { if ($strict ? $value === $wanted : $value == $wanted) { $all[] = $key; } } return $all; }"
        }
        // From one that can't start a word to one that can't end it.
        ("", "str_word_count") | ("Str", "wordCount") => "fn (string $text) => preg_match_all('/[A-Za-z\\'\\-]+/', preg_replace('/^[\\'\\-]|-$/', '', $text))",
        ("", "rescue") => "function (callable $callback, $rescue = null, $report = true) { try { return $callback(); } catch (\\Throwable $thrown) { if (value($report, $thrown)) { report($thrown); } return value($rescue, $thrown); } }",
        ("", "when") => "function ($given, $then, $else = null) { $given = value($given); return $given ? value($then, $given) : value($else, $given); }",
        ("Str", "basename") => "fn (string $text, string $end = '') => basename($text, $end)",
        ("Str", "between") => "fn (string $text, string $from, string $to) => $from === '' || $to === '' ? $text : Str::beforeLast(Str::after($text, $from), $to)",
        ("Str", "betweenFirst") => "fn (string $text, string $from, string $to) => $from === '' || $to === '' ? $text : Str::before(Str::after($text, $from), $to)",
        ("Str", "camel") => "fn (string $text) => Str::lcfirst(Str::studly($text))",
        ("Str", "charAt") => "fn (string $text, int $at) => ($at < 0 ? $at < -mb_strlen($text) : $at > mb_strlen($text) - 1) ? false : mb_substr($text, $at, 1)",
        ("Str", "chopEnd") => {
            "function (string $text, $ends) { foreach ((array) $ends as $end) { if ($end !== '' && str_ends_with($text, $end)) { return mb_substr($text, 0, -mb_strlen($end)); } } return $text; }"
        }
        ("Str", "chopStart") => {
            "function (string $text, $starts) { foreach ((array) $starts as $start) { if ($start !== '' && str_starts_with($text, $start)) { return mb_substr($text, mb_strlen($start)); } } return $text; }"
        }
        ("Str", "classBasename") => "fn (string $text) => class_basename($text)",
        ("Str", "containsAll") => {
            "function (string $text, array $needles, bool $fold = false) { foreach ($needles as $needle) { if (!Str::contains($text, $needle, $fold)) { return false; } } return $needles !== []; }"
        }
        ("Str", "deduplicate") => "fn (string $text, string $letters = ' ') => preg_replace('/'.preg_quote($letters, '/').'+/u', $letters, $text)",
        ("Str", "doesntContain") => "fn (string $text, $needles, bool $fold = false) => !Str::contains($text, $needles, $fold)",
        ("Str", "doesntEndWith") => "fn (string $text, $needles) => !Str::endsWith($text, $needles)",
        ("Str", "doesntStartWith") => "fn (string $text, $needles) => !Str::startsWith($text, $needles)",
        ("Str", "headline") => {
            "function (string $text) { $words = preg_split('/\\s+/u', $text, -1, PREG_SPLIT_NO_EMPTY); $words = count($words) > 1 ? $words : Str::ucsplit(implode('_', $words)); $all = str_replace(['-', '_', ' '], '_', implode('_', array_map(fn ($word) => Str::title($word), $words))); return implode(' ', array_filter(explode('_', $all))); }"
        }
        ("Str", "initials") => {
            "function (string $text, bool $upper = false) { $all = implode('', array_map(fn ($word) => mb_substr($word, 0, 1), preg_split('/\\s+/u', $text, -1, PREG_SPLIT_NO_EMPTY))); return $upper ? mb_strtoupper($all) : $all; }"
        }
        ("Str", "isAscii") => "fn (string $text) => strlen($text) === mb_strlen($text)",
        ("Str", "isJson") => "fn ($text) => is_string($text) && json_validate($text)",
        ("Str", "isMatch" | "test") => "function ($patterns, string $text) { foreach ((array) $patterns as $pattern) { if (preg_match($pattern, $text) === 1) { return true; } } return false; }",
        ("Str", "kebab") => "fn (string $text) => Str::snake($text, '-')",
        ("Str", "lcfirst") => "fn (string $text) => mb_strtolower(mb_substr($text, 0, 1)).mb_substr($text, 1)",
        ("Str", "ltrim") => "fn (string $text, string $letters) => ltrim($text, $letters)",
        ("Str", "mask") => {
            "function (string $text, string $letter, int $from, ?int $length = null) { $hidden = mb_substr($text, $from, $length); if ($letter === '' || $hidden === '') { return $text; } $size = mb_strlen($text); $start = $from < 0 ? max($size + $from, 0) : $from; return mb_substr($text, 0, $start).str_repeat(mb_substr($letter, 0, 1), mb_strlen($hidden)).mb_substr($text, $start + mb_strlen($hidden)); }"
        }
        ("Str", "match") => "function (string $pattern, string $text) { return preg_match($pattern, $text, $found) ? $found[1] ?? $found[0] : ''; }",
        ("Str", "matchAll") => "function (string $pattern, string $text) { return preg_match_all($pattern, $text, $found) ? collect($found[1] ?? $found[0]) : collect(); }",
        ("Str", "numbers") => "fn (string $text) => preg_replace('/[^0-9]/', '', $text)",
        // One of each kind while they fit, and the order of chance.
        ("Str", "password") => {
            "function (int $length = 32, bool $letters = true, bool $numbers = true, bool $symbols = true, bool $spaces = false) { $kinds = array_filter([$letters ? 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ' : '', $numbers ? '0123456789' : '', $symbols ? '~!#$%^&*()-_.,<>?/\\\\{}[]|:;' : '', $spaces ? ' ' : '']); if ($kinds === []) { throw new \\InvalidArgumentException('At least one character pool must be enabled.'); } $all = implode('', $kinds); $made = []; foreach (collect($kinds)->shuffle()->take(max(0, $length)) as $kind) { $made[] = substr($kind, random_int(0, strlen($kind) - 1), 1); } while (count($made) < $length) { $made[] = substr($all, random_int(0, strlen($all) - 1), 1); } return collect($made)->shuffle()->implode(''); }"
        }
        ("Str", "pascal") => "fn (string $text) => Str::studly($text)",
        ("Str", "position") => "fn (string $text, string $needle) => mb_strpos($text, $needle)",
        ("Str", "remove") => "fn ($search, $text) => str_replace($search, '', $text)",
        ("Str", "replaceArray") => {
            "function (string $search, array $with, string $text) { $parts = explode($search, $text); $all = array_shift($parts); foreach ($parts as $part) { $all .= (array_shift($with) ?? $search).$part; } return $all; }"
        }
        ("Str", "replaceEnd") => "fn (string $search, string $with, string $text) => $search !== '' && str_ends_with($text, $search) ? substr($text, 0, -strlen($search)).$with : $text",
        ("Str", "replaceFirst") => {
            "function (string $search, string $with, string $text) { $at = $search === '' ? false : strpos($text, $search); return $at === false ? $text : substr($text, 0, $at).$with.substr($text, $at + strlen($search)); }"
        }
        ("Str", "replaceLast") => {
            "function (string $search, string $with, string $text) { $at = $search === '' ? false : strrpos($text, $search); return $at === false ? $text : substr($text, 0, $at).$with.substr($text, $at + strlen($search)); }"
        }
        ("Str", "replaceMatches") => {
            "fn ($pattern, $with, string $text) => $with instanceof Closure ? preg_replace_callback($pattern, $with, $text) : preg_replace($pattern, $with, $text)"
        }
        ("Str", "replaceStart") => "fn (string $search, string $with, string $text) => $search !== '' && str_starts_with($text, $search) ? $with.substr($text, strlen($search)) : $text",
        ("Str", "reverse") => "fn (string $text) => implode('', array_reverse(mb_str_split($text)))",
        ("Str", "rtrim") => "fn (string $text, string $letters) => rtrim($text, $letters)",
        ("Str", "snake") => {
            "function (string $text, string $mark = '_') { if (ctype_lower($text)) { return $text; } $text = preg_replace('/\\s+/u', '', ucwords($text)); return mb_strtolower(mb_substr($text, 0, 1).preg_replace_callback('/[A-Z]/u', fn ($found) => $mark.$found[0], mb_substr($text, 1))); }"
        }
        ("Str", "split") => "fn (string $text, $by) => is_int($by) ? mb_str_split($text, $by) : preg_split($by, $text)",
        ("Str", "studly") => "fn (string $text) => implode('', array_map(fn ($word) => Str::ucfirst($word), preg_split('/\\s+/u', str_replace(['-', '_'], ' ', $text), -1, PREG_SPLIT_NO_EMPTY)))",
        ("Str", "substrCount") => "fn (string $text, string $needle, int $from = 0, ?int $length = null) => substr_count(mb_substr($text, $from, $length), $needle)",
        ("Str", "swap") => "fn (array $map, string $text) => strtr($text, $map)",
        ("Str", "take") => "fn (string $text, int $limit) => $limit < 0 ? mb_substr($text, $limit) : mb_substr($text, 0, $limit)",
        ("Str", "title") => "fn (string $text) => mb_convert_case($text, 2)",
        ("Str", "toBase64") => "fn (string $text) => base64_encode($text)",
        ("Str", "toBoolean") => "fn (string $text) => in_array(strtolower(trim($text)), ['1', 'true', 'on', 'yes'], true)",
        ("Str", "trim") => "fn (string $text, string $letters) => trim($text, $letters)",
        ("Str", "ucsplit") => "function (string $text) { preg_match_all('/\\p{Lu}\\P{Lu}*|\\P{Lu}+/u', $text, $found); return $found[0]; }",
        ("Str", "unless") => "fn (string $text, $given, $then, $else = null) => str($text)->when(!($given instanceof Closure ? $given(str($text)) : $given), $then, $else)",
        ("Str", "unwrap") => {
            "function (string $text, string $before, ?string $after = null) { $after ??= $before; $text = Str::startsWith($text, $before) ? mb_substr($text, mb_strlen($before)) : $text; return Str::endsWith($text, $after) ? mb_substr($text, 0, -mb_strlen($after)) : $text; }"
        }
        ("Str", "when") => {
            "function (string $text, $given, $then, $else = null) { $text = str($text); $given = $given instanceof Closure ? $given($text) : $given; $chosen = $given ? $then : $else; return $chosen ? $chosen($text, $given) ?? $text : $text; }"
        }
        ("Str", "words") => {
            "function (string $text, int $words = 100, string $end = '...') { if (!preg_match('/^\\s*(?:\\S+\\s*){1,'.$words.'}/u', $text, $found) || mb_strlen($text) === mb_strlen($found[0])) { return $text; } return rtrim($found[0]).$end; }"
        }
        ("Str", "wrap") => "fn (string $text, string $before, ?string $after = null) => $before.$text.($after ?? $before)",
        ("Arr", "accessible") => "fn ($value) => is_array($value) || $value instanceof \\Illuminate\\Support\\Collection",
        ("Arr", "add") => "function (array $array, $key, $value) { if (is_null(Arr::get($array, $key))) { Arr::set($array, $key, $value); } return $array; }",
        ("Arr", "crossJoin") => {
            "function (...$arrays) { $all = [[]]; foreach ($arrays as $index => $array) { $next = []; foreach ($all as $row) { foreach ($array as $item) { $row[$index] = $item; $next[] = $row; } } $all = $next; } return $all; }"
        }
        ("Arr", "every") => "function (array $array, $function) { foreach ($array as $key => $value) { if (!$function($value, $key)) { return false; } } return true; }",
        ("Arr", "from") => "fn (array $items) => $items",
        ("Arr", "hasAll") => "function (array $array, $keys) { $keys = (array) $keys; foreach ($keys as $key) { if (!Arr::has($array, $key)) { return false; } } return $array && $keys; }",
        ("Arr", "join") => {
            "function (array $array, string $glue, string $last = '') { if ($last === '' || count($array) < 2) { return count($array) === 1 && $last !== '' ? array_values($array)[0] : implode($glue, $array); } $item = array_pop($array); return implode($glue, $array).$last.$item; }"
        }
        ("Arr", "keyBy") => "fn (array $array, $by) => collect($array)->keyBy($by)->all()",
        ("Arr", "partition") => "fn (array $array, $function) => [Arr::where($array, $function), Arr::reject($array, $function)]",
        ("Arr", "prepend") => "function (array $array, $value, ...$key) { if ($key) { return [$key[0] => $value] + $array; } array_unshift($array, $value); return $array; }",
        ("Arr", "reject") => "fn (array $array, $function) => Arr::where($array, fn ($value, $key) => !$function($value, $key))",
        ("Arr", "select") => {
            "fn (array $array, $keys) => Arr::map($array, function ($item) use ($keys) { $all = []; foreach (Arr::wrap($keys) as $key) { if (is_array($item) && array_key_exists($key, $item)) { $all[$key] = $item[$key]; } } return $all; })"
        }
        ("Arr", "some") => "function (array $array, $function) { foreach ($array as $key => $value) { if ($function($value, $key)) { return true; } } return false; }",
        ("Arr", "sort") => "fn (array $array, $by = null) => collect($array)->sortBy($by)->all()",
        ("Arr", "sortDesc") => "fn (array $array, $by = null) => collect($array)->sortByDesc($by)->all()",
        ("Arr", "take") => "fn (array $array, int $limit) => $limit < 0 ? array_slice($array, $limit, abs($limit)) : array_slice($array, 0, $limit)",
        ("Arr", "toCssClasses") => {
            "function ($classes) { $all = []; foreach (Arr::wrap($classes) as $class => $given) { if (is_numeric($class)) { $all[] = $given; } elseif ($given) { $all[] = $class; } } return implode(' ', $all); }"
        }
        ("Arr", "whereNotNull") => "fn (array $array) => Arr::where($array, fn ($value) => !is_null($value))",
        // The first one of these is the array of the collection.
        ("Collection", "chunkWhile") => {
            "function (array $items, $function) { $all = []; $chunk = []; foreach ($items as $key => $value) { if ($chunk && !$function($value, $key, collect($chunk))) { $all[] = $chunk; $chunk = []; } $chunk[$key] = $value; } if ($chunk) { $all[] = $chunk; } return $all; }"
        }
        ("Collection", "containsOneItem" | "hasSole") => "fn (array $items, $function = null) => count($function ? array_filter($items, $function, ARRAY_FILTER_USE_BOTH) : $items) === 1",
        ("Collection", "containsManyItems") => "fn (array $items) => count($items) > 1",
        ("Collection", "crossJoin") => "fn (array $items, ...$lists) => Arr::crossJoin($items, ...$lists)",
        ("Collection", "dot") => "fn (array $items) => Arr::dot($items)",
        ("Collection", "duplicates") => {
            "function (array $items, $by = null) { $values = collect($items)->map(fn ($item, $key) => $by === null ? $item : ($by instanceof Closure ? $by($item, $key) : data_get($item, $by)))->all(); $once = collect($values)->unique()->values()->all(); $all = []; foreach ($values as $key => $value) { if ($once && $value == $once[0]) { array_shift($once); } else { $all[$key] = $value; } } return $all; }"
        }
        ("Collection", "first") => "fn (array $items, $function, $default = null) => Arr::first($items, $function, $default)",
        ("Collection", "groupBy") => {
            "function (array $items, $by, bool $keep = false) { $next = []; if (is_array($by)) { $next = $by; $by = array_shift($next); } $all = []; foreach ($items as $key => $value) { $groups = $by instanceof Closure ? $by($value, $key) : data_get($value, $by); $groups = is_array($groups) ? $groups : [$groups]; foreach ($groups as $group) { $group = is_bool($group) ? (int) $group : ($group ?? ''); if ($keep) { $all[$group][$key] = $value; } else { $all[$group][] = $value; } } } return $next ? array_map(fn ($rows) => collect($rows)->groupBy($next, $keep)->all(), $all) : $all; }"
        }
        ("Collection", "join") => "fn (array $items, string $glue, string $last = '') => Arr::join($items, $glue, $last)",
        ("Collection", "last") => "fn (array $items, $function, $default = null) => Arr::last($items, $function, $default)",
        ("Collection", "mapSpread") => "function (array $items, $function) { foreach ($items as $key => $item) { $item[] = $key; $items[$key] = $function(...$item); } return $items; }",
        ("Collection", "median") => {
            "function (array $items, $by = null) { $values = collect($by === null ? $items : collect($items)->pluck($by)->all())->reject(fn ($item) => is_null($item))->sort()->values()->all(); $count = count($values); $middle = intdiv($count, 2); return $count === 0 ? null : ($count % 2 ? $values[$middle] : collect([$values[$middle - 1], $values[$middle]])->avg()); }"
        }
        ("Collection", "multiply") => "function (array $items, int $times) { $all = []; for ($time = 0; $time < $times; $time++) { $named = false; foreach ($items as $key => $item) { if ($named && is_int($key)) { throw new Error('Cannot use positional argument after named argument during unpacking'); } $named = is_string($key); $all[] = $item; } } return $all; }",
        ("Collection", "percentage") => "fn (array $items, $function, int $digits = 2) => $items === [] ? null : round(count(array_filter($items, $function, ARRAY_FILTER_USE_BOTH)) / count($items) * 100, $digits)",
        ("Collection", "select") => "fn (array $items, ...$keys) => is_null($keys[0]) ? $items : Arr::select($items, is_array($keys[0]) ? $keys[0] : $keys)",
        ("Collection", "shuffle") | ("Arr", "shuffle") => {
            // Laravel's has numbers of its own, which mt_srand() doesn't say.
            "function (array $items) { $items = array_values($items); for ($at = count($items) - 1; $at > 0; $at--) { $other = random_int(0, $at); [$items[$at], $items[$other]] = [$items[$other], $items[$at]]; } return $items; }"
        }
        ("Collection", "sliding") => {
            "function (array $items, int $size = 2, int $step = 1) { if ($size < 1 || $step < 1) { throw new \\InvalidArgumentException(($size < 1 ? 'Size' : 'Step').' value must be at least 1.'); } $all = []; for ($at = 0; $at + $size <= count($items); $at += $step) { $all[] = array_slice($items, $at, $size, true); } return $all; }"
        }
        ("Collection", "split") => {
            "function (array $items, int $groups) { if ($groups < 1) { throw new \\InvalidArgumentException('Number of groups must be at least 1.'); } $all = []; $start = 0; $size = intdiv(count($items), $groups); for ($group = 0; $group < $groups; $group++) { $next = $size + ($group < count($items) % $groups ? 1 : 0); if ($next) { $all[] = array_slice($items, $start, $next); } $start += $next; } return $all; }"
        }
        ("Collection", "splitIn") => {
            "function (array $items, int $groups) { if ($groups < 1) { throw new \\InvalidArgumentException('Number of groups must be at least 1.'); } return $items === [] ? [] : collect($items)->chunk((int) ceil(count($items) / $groups))->all(); }"
        }
        ("Collection", "toJson") => "fn (array $items, int $flags) => json_encode($items, $flags)",
        ("Collection", "uniqueStrict") => {
            "function (array $items, $by = null) { $seen = []; $all = []; foreach ($items as $key => $item) { $value = $by === null ? $item : ($by instanceof Closure ? $by($item, $key) : data_get($item, $by)); if (!in_array($value, $seen, true)) { $seen[] = $value; $all[$key] = $item; } } return $all; }"
        }
        ("Collection", "whereBetween") => "fn (array $items, string $by, array $ends) => collect($items)->where($by, '>=', array_values($ends)[0])->where($by, '<=', array_values($ends)[count($ends) - 1])->all()",
        ("Collection", "wrap") => "fn ($value) => Arr::wrap($value)",
        ("Collection", "zip") => {
            "function (array $items, ...$lists) { $all = []; $lists = array_map(fn ($list) => array_values($list), [$items, ...$lists]); $most = max(array_map(fn ($list) => count($list), $lists)); for ($at = 0; $at < $most; $at++) { $all[] = array_map(fn ($list) => $list[$at] ?? null, $lists); } return $all; }"
        }
        // The first one of these is the date.
        // They leave out the part of a second.
        ("Date", "addWeekdays" | "addWeekday") => {
            "function ($date, int $days = 1) { $date = $date->copy()->startOfSecond(); if ($days < 0) { return $date->subWeekdays(-$days); } while ($days > 0) { $date = $date->copy()->addDays(1); $days -= $date->isWeekend() ? 0 : 1; } return $date; }"
        }
        ("Date", "subWeekdays" | "subWeekday") => {
            "function ($date, int $days = 1) { $date = $date->copy()->startOfSecond(); if ($days < 0) { return $date->addWeekdays(-$days); } while ($days > 0) { $date = $date->copy()->subDays(1); $days -= $date->isWeekend() ? 0 : 1; } return $date; }"
        }
        ("Date", "age") => "fn ($date) => (int) $date->diffInYears()",
        // In English: call_in_php() asks for the language.
        // The factory's own, called on a date: it reads nothing of it.
        ("Date", "parse") => "fn ($date, $text, $zone = null) => $zone === null ? \\Carbon\\Carbon::parse($text ?? 'now') : \\Carbon\\Carbon::parse($text ?? 'now', $zone)",
        ("Date", "dayName" | "englishDayOfWeek") => "fn ($date) => $date->format('l')",
        ("Date", "shortDayName") => "fn ($date) => $date->format('D')",
        ("Date", "monthName" | "englishMonth") => "fn ($date) => $date->format('F')",
        ("Date", "shortMonthName") => "fn ($date) => $date->format('M')",
        ("Date", "diffForHumans") => {
            "function ($date, $other = null) { $from = $other === null ? now() : \\Carbon\\Carbon::parse($other); $is_past = $date < $from; $ends = $other === null ? ['from now', 'ago'] : ['after', 'before']; $first = $is_past ? $date : $from; $last = $is_past ? $from : $date; $seconds = (int) $first->diffInSeconds($last); $months = ($last->year - $first->year) * 12 + $last->month - $first->month; if ($months > 0 && $first->day > 28 && $first->day > $last->day) { return $date->diffForHumans($other, 'from a day that some months lack'); } $months -= $months > 0 && $first->copy()->addMonths($months) > $last ? 1 : 0; foreach (['year' => intdiv($months, 12), 'month' => $months, 'week' => intdiv($seconds, 604800), 'day' => intdiv($seconds, 86400), 'hour' => intdiv($seconds, 3600), 'minute' => intdiv($seconds, 60), 'second' => $seconds] as $unit => $count) { if ($count > 0) { return $count.' '.$unit.($count === 1 ? ' ' : 's ').$ends[$is_past ? 1 : 0]; } } return '0 seconds '.$ends[$date > $from ? 0 : 1]; }"
        }
        // The months that passed whole, and the part of the next one that its days make.
        ("Date", "diffInMonths") => {
            "function ($date, $other = null, bool $absolute = false) { $other = $other === null ? now() : \\Carbon\\Carbon::parse($other); $first = $date <= $other ? $date : $other; $last = $date <= $other ? $other : $date; $count = ($last->year - $first->year) * 12 + $last->month - $first->month; $count -= $count > 0 && $first->format('dHisu') > $last->format('dHisu') ? 1 : 0; $from = $first->copy()->addMonths($count); $sign = $absolute || $date <= $other ? 1 : -1; if ($from >= $last) { return (float) ($sign * $count); } $to = $first->copy()->addMonths($count + 1); $before = $from->diffInDays($last); return $sign * ($count + $before / ($last->diffInDays($to) + $before)); }"
        }
        ("Date", "diffInQuarters") => "fn ($date, $other = null, bool $absolute = false) => $date->diffInMonths($other, $absolute) / 3",
        ("Date", "diffInYears") => {
            "function ($date, $other = null, bool $absolute = false) { $other = $other === null ? now() : \\Carbon\\Carbon::parse($other); $first = $date <= $other ? $date : $other; $last = $date <= $other ? $other : $date; $count = $last->year - $first->year - ($last->format('mdHisu') < $first->format('mdHisu') ? 1 : 0); $count -= $first->copy()->addYears($count) > $last ? 1 : 0; $from = $first->copy()->addYears($count); $sign = $absolute || $date <= $other ? 1 : -1; if ($from >= $last) { return (float) ($sign * $count); } $to = $first->copy()->addYears($count + 1); $before = $from->diffInDays($last); return $sign * ($count + $before / ($last->diffInDays($to) + $before)); }"
        }
        ("Date", "day" | "setDay") => "fn ($date, int $day) => $date->copy()->setDate($date->year, $date->month, $day)",
        ("Date", "month" | "setMonth") => "fn ($date, int $month) => $date->copy()->setDate($date->year, $month, $date->day)",
        ("Date", "year" | "setYear") => "fn ($date, int $year) => $date->copy()->setDate($year, $date->month, $date->day)",
        ("Date", "hour" | "setHour") => "fn ($date, int $hour) => $date->copy()->setTime($hour, $date->minute, $date->second, $date->micro)",
        ("Date", "minute" | "setMinute") => "fn ($date, int $minute) => $date->copy()->setTime($date->hour, $minute, $date->second, $date->micro)",
        ("Date", "second" | "setSecond") => "fn ($date, int $second) => $date->copy()->setTime($date->hour, $date->minute, $second, $date->micro)",
        ("Date", "firstOfMonth") => "fn ($date) => $date->copy()->startOfMonth()",
        ("Date", "firstOfQuarter") => "fn ($date) => $date->copy()->startOfQuarter()",
        ("Date", "firstOfYear") => "fn ($date) => $date->copy()->startOfYear()",
        ("Date", "lastOfMonth") => "fn ($date) => $date->copy()->startOfDay()->setDate($date->year, $date->month, $date->daysInMonth)",
        ("Date", "lastOfYear") => "fn ($date) => $date->copy()->startOfDay()->setDate($date->year, 12, 31)",
        ("Date", "endOfHour") => "fn ($date) => $date->copy()->startOfHour()->addHour()->subSecond()",
        ("Date", "endOfMinute") => "fn ($date) => $date->copy()->startOfMinute()->addMinute()->subSecond()",
        ("Date", "isCurrentDay") => "fn ($date) => $date->isSameDay(now())",
        ("Date", "isCurrentMonth") => "fn ($date) => $date->isSameMonth(now())",
        ("Date", "isCurrentYear") => "fn ($date) => $date->isSameYear(now())",
        ("Date", "isMonday") => "fn ($date) => $date->dayOfWeek === 1",
        ("Date", "isTuesday") => "fn ($date) => $date->dayOfWeek === 2",
        ("Date", "isWednesday") => "fn ($date) => $date->dayOfWeek === 3",
        ("Date", "isThursday") => "fn ($date) => $date->dayOfWeek === 4",
        ("Date", "isFriday") => "fn ($date) => $date->dayOfWeek === 5",
        ("Date", "isSaturday") => "fn ($date) => $date->dayOfWeek === 6",
        ("Date", "isSunday") => "fn ($date) => $date->dayOfWeek === 0",
        ("Date", "isLeapYear") => "fn ($date) => $date->year % 4 === 0 && ($date->year % 100 !== 0 || $date->year % 400 === 0)",
        ("Date", "isStartOfDay") => "fn ($date) => $date->format('H:i:s') === '00:00:00'",
        ("Date", "isoWeek" | "weekOfYear") => "fn ($date) => (int) $date->format('W')",
        ("Date", "next") => "fn ($date, $day = null) => $date->copy()->modify('next '.(is_string($day) ? $day : ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'][$day ?? $date->dayOfWeek]))",
        ("Date", "previous") => "fn ($date, $day = null) => $date->copy()->modify('last '.(is_string($day) ? $day : ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'][$day ?? $date->dayOfWeek]))",
        ("Date", "translatedFormat") => "fn ($date, string $format) => $date->format($format)",
        ("Date", "setTimeFromTimeString") => "function ($date, string $time) { $parts = explode(':', $time); return $date->copy()->setTime((int) $parts[0], (int) ($parts[1] ?? 0), (int) ($parts[2] ?? 0)); }",
        _ => return None,
    })
}

// --- Dates ---------------------------------------------------------------------------

type Time = laravel::time::Timestamp;

/// The date as the steps keep it, with its fraction of a second when it has one.
fn time_text(time: Time) -> Value {
    if time.subsec_nanosecond() == 0 { text(&format_time(time)) } else { text(&clock(time).strftime("%Y-%m-%d %H:%M:%S%.6f").to_string()) }
}

/// A year has four digits here, so this many units are too far from any date.
pub(super) fn within_the_years(unit: &str, amount: i64) -> Result<()> {
    let unit = unit.to_ascii_lowercase();
    let thousand_years = [("year", 1_000), ("quarter", 4_000), ("month", 12_000), ("week", 52_000), ("day", 365_000), ("hour", 8_760_000), ("minute", 525_600_000), ("second", 31_536_000_000)];
    let most = thousand_years.iter().find(|(name, _)| unit.starts_with(name)).map_or(1 << 50, |(_, most)| *most);
    if amount.unsigned_abs() > most { Err(format!("a date {amount} {unit} away").into()) } else { Ok(()) }
}

/// So many units later. None for what is no unit.
fn moved(time: Time, unit: &str, amount: i64) -> Result<Option<Time>> {
    use laravel::time::ToSpan;
    within_the_years(unit, amount)?;
    let unit = unit.to_ascii_lowercase();
    let (unit, clips) = match unit.strip_suffix("nooverflow").or_else(|| unit.strip_suffix("withoutoverflow")) {
        Some(unit) => (unit.to_owned(), true),
        None => (unit.trim_end_matches("withoverflow").to_owned(), false),
    };
    let calendar = |span: laravel::time::Span| -> Result<Time> { if clips { Ok(clock(time).checked_add(span)?.timestamp()) } else { on_the_calendar(time, span) } };
    Ok(Some(match unit.trim_end_matches('s') {
        "microsecond" | "micro" => time.checked_add(laravel::time::SignedDuration::from_micros(amount))?,
        "millisecond" | "milli" => time.checked_add(laravel::time::SignedDuration::from_millis(amount))?,
        "second" => time.checked_add(laravel::time::SignedDuration::from_secs(amount))?,
        "minute" => time.checked_add(laravel::time::SignedDuration::from_mins(amount))?,
        "hour" => time.checked_add(laravel::time::SignedDuration::from_hours(amount))?,
        "day" => clock(time).checked_add(amount.days())?.timestamp(),
        "week" => clock(time).checked_add(amount.weeks())?.timestamp(),
        "month" => calendar(amount.months())?,
        "quarter" => calendar((amount * 3).months())?,
        "year" => calendar(amount.years())?,
        _ => return Ok(None),
    }))
}

/// `$from->diffInDays($to)` when the clocks change between them: the days of the calendar that passed, and the part of the
/// next one, which has 23 or 25 hours when it is that day.
fn days_between(from: Time, to: Time) -> Result<f64> {
    let (start, end) = if to < from { (to, from) } else { (from, to) };
    let (first, last) = (clock(start).datetime(), clock(end).datetime());
    let days = i64::from(first.date().until(last.date())?.get_days()) - i64::from(last.time() < first.time());
    let after = |days: i64| -> Result<Time> { moved(start, "day", days)?.ok_or_else(|| "a day".into()) };
    let whole: Time = after(days)?;
    let other = days + if whole <= end { 1 } else { -1 };
    let next: Time = after(other)?;
    let micros = |from: Time, to: Time| (to.as_microsecond() - from.as_microsecond()) as f64;
    let (between, passed) = (micros(whole, next), micros(whole, end));
    let found = (days as f64 * (between - passed) + other as f64 * passed) / between;
    Ok(if to < from { -found } else { found })
}

/// The first moment of the unit that a time is in.
fn start_of(time: Time, unit: &str) -> Result<Option<Time>> {
    use laravel::time::ToSpan;
    let day = clock(time).start_of_day()?;
    let from = |days: i64| -> Result<Time> { Ok(day.checked_sub(days.days())?.timestamp()) };
    Ok(Some(match unit {
        // Carbon's weeks start on Monday.
        "Week" => from(i64::from(day.weekday().to_monday_zero_offset()))?,
        "Month" => from(i64::from(day.day()) - 1)?,
        "Quarter" => day.with().day(1).month((day.month() - 1) / 3 * 3 + 1).build()?.timestamp(),
        "Year" => from(i64::from(day.day_of_year()) - 1)?,
        "Day" => day.timestamp(),
        _ => return Ok(None),
    }))
}

/// `Carbon::createFromFormat()` with numbers: what the format leaves out is as it is now, or zero when it has an hour.
pub(super) fn from_format(format: &str, value: &str) -> Result<Value> {
    let whole = format;
    let other = || format!("Carbon::createFromFormat({whole:?}, {value:?})");
    let (format, start) = match format.strip_prefix('!') {
        Some(rest) => (rest, "1970-01-01 00:00:00".to_owned()),
        None => (format, now()),
    };
    let part = |from: usize, to: usize| start[from..to].parse::<i64>();
    let mut parts = [part(0, 4)?, part(5, 7)?, part(8, 10)?, part(11, 13)?, part(14, 16)?, part(17, 19)?];
    if format.contains(['H', 'G', 'i', 's']) {
        parts[3..].fill(0);
    }
    let mut rest = value;
    for letter in format.chars() {
        let (index, digits) = match letter {
            '!' | '|' => return Err(other().into()),
            'Y' => (0, 4),
            'm' | 'n' => (1, 2),
            'd' | 'j' => (2, 2),
            'H' | 'G' => (3, 2),
            'i' => (4, 2),
            's' => (5, 2),
            mark if !mark.is_ascii_alphanumeric() && !matches!(mark, '\\' | '?' | '*' | '+' | '#') => {
                rest = rest.strip_prefix(mark).ok_or_else(other)?;
                continue;
            }
            _ => return Err(other().into()),
        };
        let end = rest.bytes().take(digits).take_while(u8::is_ascii_digit).count();
        if end == 0 || matches!(letter, 'Y' | 'i' | 's') && end != digits {
            return Err(other().into());
        }
        parts[index] = rest[..end].parse()?;
        rest = &rest[end..];
    }
    let [year, month, day, hour, minute, second] = parts;
    let small = |number: i64| i8::try_from(number).map_err(|_| other());
    // PHP goes on to the next month for a day that a month lacks.
    laravel::time::civil::DateTime::new(i16::try_from(year)?, small(month)?, small(day)?, small(hour)?, small(minute)?, small(second)?, 0).map_err(|_| other())?;
    if !rest.is_empty() {
        return Err(other().into());
    }
    Ok(text(&format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")))
}

/// Notes a timezone whose clocks change.
pub fn note_clocks(zone: &laravel::time::tz::TimeZone) {
    if zone.to_fixed_offset().is_err() {
        STATE.with_borrow_mut(|state| state.clocks_change = true);
    }
}

/// `->subHours(3)` of a date at an offset that never changes, by whole units of a known length. None for another one.
fn moved_there(date: &str, time: Time, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if STATE.with_borrow(|state| state.clocks_change) {
        return Ok(None);
    }
    let Some((sign, unit)) = name.strip_prefix("add").map(|unit| (1, unit)).or_else(|| name.strip_prefix("sub").map(|unit| (-1, unit))) else { return Ok(None) };
    let length = match unit.strip_suffix('s').unwrap_or(unit) {
        "Second" => 1,
        "Minute" => 60,
        "Hour" => 3600,
        "Day" => 86400,
        "Week" => 604_800,
        _ => return Ok(None),
    };
    let count = match args {
        [] => 1,
        [Int(count)] => *count,
        _ => return Ok(None),
    };
    let seconds = count.checked_mul(sign * length).ok_or("a date that far")?;
    let time = time.checked_add(laravel::time::SignedDuration::from_secs(seconds)).map_err(|_| "a date that far")?;
    Ok(Some(text(&there(date, time)?.strftime("%Y-%m-%d %H:%M:%S%:z").to_string())))
}

/// A moment as the clocks of a timezone tell it: with its offset, when they aren't those of the application.
pub fn told_in(time: Time, name: &str) -> Result<Value> {
    // PHP reads the name in any case, and gives it as its list has it.
    let other = laravel::time::tz::TimeZone::get(name).map_err(|_| format!("needs PHP (the timezone {name})"))?;
    if other.iana_name() == zone().iana_name() {
        return Ok(time_text(time));
    }
    note_clocks(&other);
    if time.subsec_nanosecond() != 0 {
        return Err("needs PHP (a date of another timezone with a fraction)".into());
    }
    if other.to_offset(time).seconds() % 60 != 0 {
        return Err("needs PHP (a date of a timezone from before its offset was of whole minutes)".into());
    }
    let named = other.iana_name().ok_or("a timezone without a name")?.to_owned();
    Ok(told(&time.to_zoned_datetime(other).strftime("%Y-%m-%d %H:%M:%S%:z").to_string(), &named))
}

/// Keeps which timezone a date is of, as its text has only the offset.
pub fn told(date: &str, named: &str) -> Value {
    let known = (date.to_owned(), named.to_owned());
    STATE.with_borrow_mut(|state| {
        if !state.zones.contains(&known) {
            state.zones.push(known);
        }
    });
    text(date)
}

/// The name of the timezone of a date that `told()` made. Two timezones may tell a moment with one text.
fn zone_told(date: &str) -> Option<String> {
    let date = &date.replace(".999999", "");
    STATE.with_borrow(|state| {
        let mut named = state.zones.iter().filter(|(known, _)| known == date).map(|(_, named)| named);
        named.next().filter(|_| named.next().is_none()).cloned()
    })
}

/// The first or the last second of the day of a date, by the clocks of its timezone.
fn end_of_its_day(date: &str, time: Time, last: bool) -> Result<Option<Value>> {
    let Some(named) = zone_told(date) else { return Ok(None) };
    let there = there(date, time)?;
    // `+09:00` and `Z` are no names of the list: their clocks never change.
    let fixed = named == "Z" || named.starts_with(['+', '-']);
    let zone = if fixed { there.time_zone().clone() } else { laravel::time::tz::TimeZone::get(&named)? };
    let local = if last { there.date().at(23, 59, 59, 0) } else { there.date().at(0, 0, 0, 0) };
    let found = zone.to_ambiguous_timestamp(local);
    if matches!(found.offset(), laravel::time::tz::AmbiguousOffset::Fold { .. }) {
        return Err("needs PHP (an hour that the change of the clocks repeats in another timezone)".into());
    }
    let written = found.compatible()?.to_zoned_datetime(zone).strftime("%Y-%m-%d %H:%M:%S%:z").to_string();
    // As a text it has no more than its seconds: what reads the rest finds it here.
    STATE.with_borrow_mut(|state| {
        if last && !state.day_ends.contains(&written) {
            state.day_ends.push(written.clone());
        }
    });
    Ok(Some(told(&written, &named)))
}

/// What a date has that is told with the offset of its clocks: what these say, and what is the same moment anywhere.
/// What goes over a change of the clocks needs PHP.
pub fn elsewhere(written: &str, name: &str, args: &[Value]) -> Result<Value> {
    let is_end = STATE.with_borrow(|state| state.day_ends.iter().any(|end| end == written));
    let written = &if is_end { [&written[..19], ".999999", &written[19..]].concat() } else { written.to_owned() };
    let time = parse_time(written)?;
    let refused = || format!("needs PHP (->{name}() of a date of another timezone)");
    match (name, args) {
        ("setTimezone" | "timezone" | "tz", [to]) => told_in(time, &zone_name(to)?),
        ("utc", []) => told_in(time, "UTC"),
        ("getTimestamp", []) => Ok(Int(time.as_second())),
        ("getTimezone", []) => zone_told(written).map(|named| zone_of_php(&named)).ok_or_else(|| refused().into()),
        ("startOfDay" | "endOfDay", []) => end_of_its_day(written, time, name == "endOfDay")?.ok_or_else(|| refused().into()),
        // The same moment wherever it is told.
        ("toJSON" | "toISOString" | "toIsoString" | "jsonSerialize" | "toIso8601ZuluString" | "isPast" | "isFuture" | "isValid", [])
        | ("eq" | "equalTo" | "ne" | "notEqualTo" | "gt" | "greaterThan" | "gte" | "greaterThanOrEqualTo" | "lt" | "lessThan" | "lte" | "lessThanOrEqualTo" | "isBefore" | "isAfter", [_]) => {
            super::rust_backend::call_method(&time_text(time), name, args.to_vec())
        }
        _ => match of_offset(written, time, name, args)? {
            Some(value) => Ok(value),
            None if name.starts_with("add") || name.starts_with("sub") => moved_there(written, time, name, args)?.ok_or_else(|| refused().into()),
            None if args.is_empty() => part_of_clock(&there(written, time)?, name).ok_or_else(|| refused().into()),
            None => Err(refused().into()),
        },
    }
}

/// `new DateTimeZone('UTC')`.
const PHP_ZONE: &str = "DateTimeZone";

pub fn zone_of_php(name: &str) -> Value {
    object(PHP_ZONE, vec![("timezone".into(), text(name))])
}

/// The timezone that a method of a date takes: its name, or PHP's object of it.
pub fn zone_name(value: &Value) -> Result<String> {
    match plain_object(value) {
        Some((class, properties)) if class == PHP_ZONE => properties.first().map_or_else(|| Err("a timezone".into()), |(_, name)| string(name)),
        None if matches!(value, Text(_)) => string(value),
        _ => Err(format!("{} as a timezone", shown(value)).into()),
    }
}

fn is_php_date(class: &str) -> bool {
    matches!(class.trim_start_matches('\\'), "DateTime" | "DateTimeImmutable")
}

/// A date of PHP's own as the steps have those of Carbon.
pub fn date_of(value: &Value) -> Option<Value> {
    plain_object(value).filter(|(class, _)| is_php_date(class)).and_then(|(_, properties)| properties.into_iter().next()).map(|(_, date)| date)
}

/// `new DateTime('2026-01-31')`, `new DateTimeImmutable($day.' +10 days', new DateTimeZone('UTC'))`: an object of PHP,
/// which no text of a date is. PHP reads one that doesn't say its day from the clock of the machine, and travel()
/// doesn't move that.
pub fn new_date(class: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    if let (EXPRESSION, [sql @ Text(_)]) = (class, args) {
        return Ok(Some(super::object(EXPRESSION, vec![("value".into(), sql.clone())])));
    }
    if class == PHP_ZONE {
        let [name @ Text(_)] = args else { return Ok(None) };
        let name = string(name)?;
        laravel::time::tz::TimeZone::get(&name).map_err(|_| format!("needs PHP (the timezone {name})"))?;
        return Ok(Some(zone_of_php(&name)));
    }
    let (true, [Text(_), rest @ ..]) = (is_php_date(class), args) else { return Ok(None) };
    let written = string(&args[0])?;
    let day = written.get(..10).filter(|day| day.bytes().enumerate().all(|(index, byte)| if matches!(index, 4 | 7) { byte == b'-' } else { byte.is_ascii_digit() }));
    if day.is_none() {
        return Err(format!("needs PHP (new {class}({written:?}))").into());
    }
    let change = [" +", " -"].iter().filter_map(|sign| written.find(sign)).min().filter(|at| written[at + 2..].contains(|letter: char| letter.is_ascii_alphabetic()));
    let (date, change) = written.split_at(change.unwrap_or(written.len()));
    let mut given = vec![text(date)];
    match rest {
        [] | [Null] => {}
        [zone] => given.push(text(&zone_name(zone)?)),
        _ => return Ok(None),
    }
    let mut date = static_date(given)?;
    if !change.is_empty() {
        date = super::rust_backend::call_method(&date, "modify", vec![text(change.trim())])?;
    }
    Ok(Some(object(class, vec![("date".into(), date)])))
}

fn static_date(given: Vec<Value>) -> Result<Value> {
    super::rust_backend::static_call("\\Carbon\\Carbon", "parse", given)
}

/// The methods of PHP's own dates and timezones. A DateTime changes, and a DateTimeImmutable gives another one.
pub fn date_method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, _)) = plain_object(target) else { return Ok(None) };
    if class == PHP_ZONE {
        return if name == "getName" && args.is_empty() { zone_name(target).map(|name| Some(text(&name))) } else { Err(format!("needs PHP ({class}->{name}())").into()) };
    }
    let Some(date) = date_of(target) else { return Ok(None) };
    match name {
        "format" | "getTimestamp" | "getTimezone" => super::rust_backend::call_method(&date, name, args.to_vec()).map(Some),
        "modify" | "setTime" | "setDate" | "setTimezone" => {
            let date = super::rust_backend::call_method(&date, name, args.to_vec())?;
            if class == "DateTimeImmutable" {
                return Ok(Some(object(&class, vec![("date".into(), date)])));
            }
            set_property(target, "date", date);
            Ok(Some(target.clone()))
        }
        _ => Err(format!("needs PHP ({class}->{name}())").into()),
    }
}

/// The methods of a date that time_method() lacks.
pub(super) fn of_time(time: Time, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let formatted = |format: &str| -> Result<Value> { Ok(text(&clock(time).strftime(&strftime_of(format)?).to_string())) };
    let utc = |format: &str| text(&time.strftime(format).to_string());
    let other = |value: &Value| parse_time(&string(value)?);
    let sign = if name.starts_with("sub") { -1 } else { 1 };
    if let Some(unit) = name.strip_prefix("add").or_else(|| name.strip_prefix("sub")).filter(|unit| !unit.is_empty()) {
        let small = unit.starts_with("Milli") || unit.starts_with("Micro") || unit.ends_with("Overflow") || unit.starts_with("Quarter");
        let amount = match args {
            [] => Some(1),
            [Int(amount)] => Some(*amount),
            _ => None,
        };
        return match amount {
            Some(amount) if small || time.subsec_nanosecond() != 0 => Ok(moved(time, unit, sign * amount)?.map(time_text)),
            _ => Ok(None),
        };
    }
    if let Some(unit) = name.strip_prefix("startOf").filter(|_| args.is_empty()) {
        return Ok(start_of(time, unit)?.map(time_text));
    }
    // The steps keep seconds, so a unit ends in the last one.
    if let Some(unit) = name.strip_prefix("endOf").filter(|unit| args.is_empty() && *unit != "Day") {
        let Some(start) = start_of(time, unit)? else { return Ok(None) };
        let next = moved(start, unit, 1)?.ok_or("a unit of time")?;
        return Ok(Some(time_text(next.checked_sub(laravel::time::SignedDuration::from_secs(1))?)));
    }
    if let Some(unit) = name.strip_prefix("diffIn") {
        // Carbon 3 gives the part of a unit too, and a date before this one as negative; Carbon 2, neither.
        let (from, absolute) = match args {
            [] | [Null] => (now(), false),
            [from] => (string(from)?, false),
            [from, Bool(absolute)] => (if *from == Null { now() } else { string(from)? }, *absolute),
            _ => return Ok(None),
        };
        let Some(Int(3)) = constant("the version of Carbon") else { return Ok(None) };
        let from = parse_time(&from)?;
        let micros = from.as_microsecond() - time.as_microsecond();
        // Days are counted on the calendar: these say as many when the clocks don't change between them.
        let even = clock(from).offset() == clock(time).offset();
        if let (false, "Day" | "Week") = (even, unit.trim_end_matches('s')) {
            let found = days_between(time, from)? / if unit.starts_with("Week") { 7.0 } else { 1.0 };
            return Ok(Some(Float(if absolute { found.abs() } else { found })));
        }
        // Carbon divides from one unit to the next, and each division rounds.
        let steps: &[f64] = match unit.trim_end_matches('s') {
            "Microsecond" => &[],
            "Millisecond" => &[1e3],
            "Second" => &[1e3, 1e3],
            "Minute" => &[1e3, 1e3, 60.0],
            "Hour" => &[1e3, 1e3, 60.0, 60.0],
            "Day" => &[8.64e10],
            "Week" => &[8.64e10, 7.0],
            _ => return Ok(None),
        };
        let found = steps.iter().fold(micros as f64, |found, step| found / step);
        return Ok(Some(Float(if absolute { found.abs() } else { found })));
    }
    Ok(Some(match (name, args) {
        ("modify", [change]) => time_text(time_from(time, &string(change)?).ok_or_else(|| format!("->modify({}) of a date", shown(change)))?),
        // add('2 hours'), sub('day', 3), sub(3, 'days').
        ("add" | "sub", [Text(_)]) => {
            let change = string(&args[0])?;
            let change = change.trim();
            let (amount, unit) = change.split_at(change.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(change.len()));
            let amount = if amount.is_empty() { 1 } else { amount.parse::<i64>()? };
            time_text(moved(time, unit.trim(), sign * amount)?.ok_or_else(|| format!("->{name}({change:?}) of a date"))?)
        }
        ("add" | "sub", [Text(unit), Int(amount)] | [Int(amount), Text(unit)]) => {
            let unit = String::from_utf8_lossy(unit);
            time_text(moved(time, &unit, sign * amount)?.ok_or_else(|| format!("->{name}() of a date by {unit:?}"))?)
        }
        ("toJSON" | "toISOString" | "jsonSerialize", []) => utc("%Y-%m-%dT%H:%M:%S%.6fZ"),
        ("toRfc7231String", []) => utc("%a, %d %b %Y %H:%M:%S GMT"),
        ("toRfc2822String" | "toRfc1123String" | "toRssString", []) => formatted("D, d M Y H:i:s O")?,
        ("toRfc3339String" | "toAtomString" | "toW3cString", [] | [Bool(false)]) => formatted("Y-m-d\\TH:i:sP")?,
        ("toRfc3339String", [Bool(true)]) => formatted("Y-m-d\\TH:i:s.vP")?,
        ("toCookieString", []) => formatted("l, d-M-Y H:i:s T")?,
        ("toTimeString", []) => formatted("H:i:s")?,
        ("toDateTimeLocalString", []) => formatted("Y-m-d\\TH:i:s")?,
        ("toFormattedDateString", []) => formatted("M j, Y")?,
        ("toDayDateTimeString", []) => formatted("D, M j, Y g:i A")?,
        ("rawFormat", [format]) => formatted(&string(format)?)?,
        ("getTimestampMs", []) => Int(rounded(time.as_microsecond() as f64 / 1e3, 0) as i64),
        ("getPreciseTimestamp", [] | [Int(0..=6)]) => {
            let digits = args.first().map_or(Ok(6), int_of)?;
            Float(rounded(time.as_microsecond() as f64 / 10f64.powi(6 - digits as i32), 0))
        }
        ("copy" | "clone" | "toImmutable" | "toMutable", []) if time.subsec_nanosecond() != 0 => time_text(time),
        ("isSameDay" | "isSameMonth" | "isSameYear", [with]) => {
            let end = match name { "isSameDay" => 10, "isSameMonth" => 7, _ => 4 };
            Bool(format_time(time)[..end] == format_time(other(with)?)[..end])
        }
        ("isYesterday" | "isTomorrow", []) => {
            let day = moved(parse_time(&now())?, "day", if name == "isYesterday" { -1 } else { 1 })?.ok_or("a day")?;
            Bool(format_time(time)[..10] == format_time(day)[..10])
        }
        ("isMonday" | "isTuesday" | "isWednesday" | "isThursday" | "isFriday" | "isSaturday" | "isSunday", []) => {
            let days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
            Bool(name.strip_prefix("is") == days.get(clock(time).weekday().to_monday_zero_offset() as usize).copied())
        }
        // Carbon takes only the year 0 for no date.
        ("isValid", []) => Bool(clock(time).year() != 0),
        ("isWeekend" | "isWeekday", []) => Bool((clock(time).weekday().to_monday_zero_offset() > 4) == (name == "isWeekend")),
        ("between" | "isBetween", [a, b]) => {
            let (a, b) = (other(a)?, other(b)?);
            Bool(a.min(b) <= time && time <= a.max(b))
        }
        ("min" | "minimum" | "max" | "maximum", [Text(with)]) if super::told_with_offset(with) => return Err(format!("needs PHP (->{name}() of a date and one of another timezone)").into()),
        ("min" | "minimum", [with]) => time_text(time.min(other(with)?)),
        ("max" | "maximum", [with]) => time_text(time.max(other(with)?)),
        ("setDate", [year, month, day]) => {
            // A month or a day past the last one runs into the next, as PHP counts them.
            let first = clock(time).with().day(1).month(1).year(i16::try_from(int_of(year)?)?).build()?.timestamp();
            let month = moved(first, "month", int_of(month)? - 1)?.ok_or("a month")?;
            time_text(moved(month, "day", int_of(day)? - 1)?.ok_or("a day")?)
        }
        _ => return Ok(None),
    }))
}

/// The hour that the clocks say in the place of a date `2026-10-28 23:30:00+01:00`.
fn there(date: &str, time: Time) -> Result<laravel::time::ZonedDateTime> {
    let offset = super::offset_of(date).ok_or("the offset of a date")?;
    Ok(time.to_zoned_datetime(offset.to_time_zone()))
}

/// What a date of another timezone says of itself. What moves it reads the changes of the clocks there, which the
/// offset doesn't tell.
pub(super) fn of_offset(date: &str, time: Time, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let there = there(date, time)?;
    let format = match (name, args) {
        ("format" | "rawFormat", [format]) => string(format)?,
        ("toDateTimeString", []) => "Y-m-d H:i:s".to_owned(),
        ("toDateString", []) => "Y-m-d".to_owned(),
        ("toTimeString", []) => "H:i:s".to_owned(),
        ("toDateTimeLocalString", []) => "Y-m-d\\TH:i:s".to_owned(),
        ("toIso8601String" | "toAtomString" | "toW3cString" | "toRfc3339String", []) => "Y-m-d\\TH:i:sP".to_owned(),
        ("toRfc2822String" | "toRfc1123String" | "toRssString", []) => "D, d M Y H:i:s O".to_owned(),
        ("toFormattedDateString", []) => "M j, Y".to_owned(),
        ("isMonday" | "isTuesday" | "isWednesday" | "isThursday" | "isFriday" | "isSaturday" | "isSunday", []) => return Ok(Some(Bool(there.strftime("is%A").to_string() == name))),
        ("toRfc7231String" | "toIso8601ZuluString" | "getTimestampMs", _) => return super::time_method(&format_time(time), name, args).map(Some),
        ("isWeekend" | "isWeekday", []) => return Ok(Some(Bool((there.weekday().to_monday_one_offset() > 5) == (name == "isWeekend")))),
        _ => return Ok(None),
    };
    // The name of the timezone, as `\\T` isn't.
    let mut letters = format.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => drop(letters.next()),
            'e' | 'T' | 'I' => return Err(format!("needs PHP (->format({format:?}) of a date of another timezone)").into()),
            _ => {}
        }
    }
    Ok(Some(text(&there.strftime(&strftime_of(&format)?).to_string())))
}

pub(super) fn part_of_time(time: Time, name: &str) -> Option<Value> {
    part_of_clock(&clock(time), name)
}

fn part_of_clock(clock: &laravel::time::ZonedDateTime, name: &str) -> Option<Value> {
    Some(Int(match name {
        "year" => clock.year().into(),
        "month" => clock.month().into(),
        "day" => clock.day().into(),
        "hour" => clock.hour().into(),
        "minute" => clock.minute().into(),
        "second" => clock.second().into(),
        "milli" | "millisecond" => clock.millisecond().into(),
        "micro" | "microsecond" => i64::from(clock.millisecond()) * 1000 + i64::from(clock.microsecond()),
        "dayOfWeek" => clock.weekday().to_sunday_zero_offset().into(),
        "dayOfWeekIso" => clock.weekday().to_monday_one_offset().into(),
        "dayOfYear" => clock.day_of_year().into(),
        "daysInMonth" => clock.days_in_month().into(),
        "quarter" => ((clock.month() - 1) / 3 + 1).into(),
        _ => return None,
    }))
}

// --- Collections ---------------------------------------------------------------------

/// The methods of a collection that collected() lacks.
pub(super) fn of_collection(items: &[(Value, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    let whole = || Array(items.to_vec());
    let php = |name: &str, args: Vec<Value>| super::function(name, args);
    let of = |function: &Value, (key, item): &(Value, Value)| invoke(function, vec![item.clone(), key.clone()]);
    let same = |a: &Value, b: &Value| loosely_equal(a, b).unwrap_or(a == b);
    let part = |by: &Value, entry: &(Value, Value)| -> Result<Value> {
        match by {
            Callback(_) => of(by, entry),
            Null => Ok(entry.1.clone()),
            path => model_path(&entry.1, &string(path)?.split('.').collect::<Vec<_>>()),
        }
    };
    Ok(Some(match (name, args) {
        ("search", [wanted, rest @ ..]) if rest.len() <= 1 => {
            let strict = rest.first().is_some_and(Value::truthy);
            for entry in items {
                let found = match wanted {
                    Callback(_) => of(wanted, entry)?.truthy(),
                    wanted if strict => entry.1 == *wanted,
                    wanted => same(&entry.1, wanted),
                };
                if found {
                    return Ok(Some(entry.0.clone()));
                }
            }
            Bool(false)
        }
        ("countBy", [] | [_]) => {
            let mut found: Vec<(Value, Value)> = Vec::new();
            for entry in items {
                let key = array_key(&part(args.first().unwrap_or(&Null), entry)?)?;
                match found.iter_mut().find(|(known, _)| *known == key) {
                    Some((_, Int(count))) => *count += 1,
                    _ => found.push((key, Int(1))),
                }
            }
            Array(found)
        }
        ("slice", [_, ..]) if args.len() <= 2 => php("array_slice", vec![whole(), args[0].clone(), args.get(1).cloned().unwrap_or(Null), Bool(true)])?,
        ("take", [Int(count)]) => php("array_slice", vec![whole(), Int(*count), Null, Bool(true)])?,
        ("skip", [count]) => php("array_slice", vec![whole(), count.clone(), Null, Bool(true)])?,
        ("modelKeys", []) => list_of(items.iter().map(|(_, item)| super::key(item)).collect::<Result<Vec<_>>>()?),
        ("reduce", [function @ Callback(_), rest @ ..]) if rest.len() <= 1 => {
            items.iter().try_fold(rest.first().cloned().unwrap_or(Null), |carry, (key, item)| invoke(function, vec![carry, item.clone(), key.clone()]))?
        }
        ("chunk", [Int(size)]) if *size > 0 => list_of(items.chunks(*size as usize).map(|chunk| Array(chunk.to_vec()))),
        ("forPage", [Int(page), Int(size)]) => php("array_slice", vec![whole(), Int(((page - 1) * size).max(0)), Int(*size), Bool(true)])?,
        ("nth", [Int(step), rest @ ..]) if *step > 0 && rest.len() <= 1 => {
            let from = rest.first().map_or(Ok(0), int_of)?;
            list_of(items.iter().skip(usize::try_from(from)?).step_by(*step as usize).map(|(_, item)| item.clone()))
        }
        ("partition", [by, rest @ ..]) if rest.is_empty() => {
            let (mut passed, mut failed) = (Vec::new(), Vec::new());
            for entry in items {
                if part(by, entry)?.truthy() { passed.push(entry.clone()) } else { failed.push(entry.clone()) }
            }
            list_of([Array(passed), Array(failed)])
        }
        ("sort", [function @ Callback(_)]) => Array(sorted_by(items, function, |item| &item.1)?),
        ("avg" | "average", [] | [_]) => {
            let mut values = Vec::new();
            for entry in items {
                let value = match args.first() {
                    Some(function @ Callback(_)) => invoke(function, vec![entry.1.clone()])?,
                    by => part(by.unwrap_or(&Null), entry)?,
                };
                if value != Null {
                    values.push((Int(values.len() as i64), value));
                }
            }
            if values.is_empty() {
                return Ok(Some(Null));
            }
            // PHP divides two integers to one when nothing is left.
            let count = values.len() as i64;
            match collected(&values, "sum", &[])?.ok_or("a sum")? {
                Int(whole) if whole % count == 0 => Int(whole / count),
                whole => Float(whole.number()? / count as f64),
            }
        }
        ("tap", [function @ Callback(_)]) => {
            invoke(function, vec![whole()])?;
            whole()
        }
        ("pipe", [function @ Callback(_)]) => invoke(function, vec![whole()])?,
        ("when" | "unless", [given, function @ Callback(_), rest @ ..]) if rest.len() <= 1 => {
            let given = &asked(given, &whole())?;
            let chosen = if given.truthy() == (name == "when") { Some(function) } else { rest.first().filter(|other| **other != Null) };
            match chosen.map(|chosen| invoke(chosen, vec![whole(), given.clone()])).transpose()? {
                None | Some(Null) => whole(),
                Some(made) => made,
            }
        }
        ("whenEmpty" | "whenNotEmpty", [function @ Callback(_)]) => {
            let made = if items.is_empty() == (name == "whenEmpty") { invoke(function, vec![whole()])? } else { Null };
            if made == Null { whole() } else { made }
        }
        ("skipWhile" | "skipUntil" | "takeWhile" | "takeUntil", [wanted]) => {
            let until = name.ends_with("Until");
            let mut at = items.len();
            for (index, entry) in items.iter().enumerate() {
                let holds = if matches!(wanted, Callback(_)) { of(wanted, entry)?.truthy() } else { entry.1 == *wanted };
                if holds == until {
                    at = index;
                    break;
                }
            }
            Array(if name.starts_with("take") { items[..at].to_vec() } else { items[at..].to_vec() })
        }
        ("whereStrict", [path, value]) => Array(items.iter().map(|entry| Ok((part(path, entry)? == *value, entry))).collect::<Result<Vec<_>>>()?.into_iter().filter(|(kept, _)| *kept).map(|(_, entry)| entry.clone()).collect()),
        ("containsStrict", [value]) if !matches!(value, Callback(_)) => Bool(items.iter().any(|(_, item)| item == value)),
        ("diffKeys", [Array(_)]) => php("array_diff_key", vec![whole(), args[0].clone()])?,
        ("diffAssoc", [Array(_)]) => php("array_diff_assoc", vec![whole(), args[0].clone()])?,
        ("intersectByKeys", [Array(_)]) => php("array_intersect_key", vec![whole(), args[0].clone()])?,
        ("replace", [Array(_)]) => php("array_replace", vec![whole(), args[0].clone()])?,
        ("union", [Array(_)]) => whole().binary("plus", args[0].clone())?,
        ("combine", [Array(_)]) => php("array_combine", vec![whole(), args[0].clone()])?,
        ("pad", [size, value]) => php("array_pad", vec![whole(), size.clone(), value.clone()])?,
        ("get", [key, default]) => match whole().plain_entry(&array_key(key)?) {
            Some(found) => found.clone(),
            None if matches!(default, Callback(_)) => call(default, Vec::new())?,
            None => default.clone(),
        },
        ("hasAny", [keys]) => {
            let keys = if let Array(keys) = keys { keys.iter().map(|(_, key)| key.clone()).collect() } else { vec![keys.clone()] };
            let keys: Vec<Value> = keys.iter().map(array_key).collect::<Result<_>>()?;
            Bool(items.iter().any(|(key, _)| keys.contains(key)))
        }
        ("has", keys) if !keys.is_empty() => {
            let keys = keys.iter().flat_map(|key| if let Array(keys) = key { keys.iter().map(|(_, key)| key.clone()).collect() } else { vec![key.clone()] });
            let keys: Vec<Value> = keys.map(|key| array_key(&key)).collect::<Result<_>>()?;
            Bool(keys.iter().all(|key| items.iter().any(|(known, _)| known == key)))
        }
        ("mapToGroups", [function @ Callback(_)]) => {
            let mut found: Vec<(Value, Vec<Value>)> = Vec::new();
            for entry in items {
                let Array(made) = of(function, entry)? else { return Ok(None) };
                let Some((key, value)) = made.into_iter().next() else { return Ok(None) };
                match found.iter_mut().find(|(known, _)| *known == key) {
                    Some((_, group)) => group.push(value),
                    None => found.push((key, vec![value])),
                }
            }
            Array(found.into_iter().map(|(key, group)| (key, list_of(group))).collect())
        }
        ("toJson", []) => php("json_encode", vec![whole()])?,
        ("collect" | "toBase" | "lazy", []) => whole(),
        _ => return Ok(None),
    }))
}

const REFLECTED_OBJECT: &str = "ReflectionClass";
const REFLECTED_PROPERTY: &str = "ReflectionProperty";
const REFLECTED_ENUM: &str = "ReflectionEnum";
const REFLECTED_CASE: &str = "ReflectionEnumBackedCase";
const REFLECTED_TYPE: &str = "ReflectionNamedType";

/// `new ReflectionProperty($job, 'event')`, `new ReflectionClass($job)`: a way to a private property of an object that the
/// test holds. About a class by its name they ask for its declaration, which is PHP.
pub fn reflection(class: &str, args: &[Value]) -> Option<Value> {
    match (class.trim_start_matches('\\'), args) {
        (REFLECTED_ENUM, [name @ Text(_)]) if !cases_of(name).is_empty() => Some(object(REFLECTED_ENUM, vec![("name".into(), text(string(name).ok()?.trim_start_matches('\\')))])),
        (REFLECTED_CASE | "ReflectionEnumUnitCase", [class @ Text(_), name @ Text(_)]) => reflected_case(class, name),
        (REFLECTED_PROPERTY, [class @ Text(_), name @ Text(_)]) if declares(class, name) => {
            let class = text(string(class).ok()?.trim_start_matches('\\'));
            Some(object(REFLECTED_PROPERTY, vec![("name".into(), name.clone()), ("class".into(), class)]))
        }
        (REFLECTED_OBJECT, [target]) if plain_object(target).is_some() => Some(object(REFLECTED_OBJECT, vec![("object".into(), target.clone())])),
        (REFLECTED_PROPERTY, [target, name @ Text(_)]) if plain_object(target).is_some() => {
            Some(object(REFLECTED_PROPERTY, vec![("name".into(), name.clone())]))
        }
        _ => None,
    }
}

/// Whether a class is known to have a property: PHP throws for one that it doesn't have.
fn declares(class: &Value, name: &Value) -> bool {
    let (Ok(class), Ok(name)) = (string(class), string(name)) else { return false };
    let class = class.trim_start_matches('\\');
    let own = |found: &Arc<Class>| found.properties.iter().any(|(known, ..)| *known == name) || found.declared.iter().any(|member| member.name == name);
    crate::factories::METHODS.iter().any(|(known, members)| *known == class && members.iter().any(|member| member.strip_prefix('$') == Some(&*name)))
        || class_of(class).ok().flatten().and_then(|class| lineage(&class).ok()).is_some_and(|classes| classes.iter().any(own))
}

/// The cases of an enum of the application: the name and the value of each one, in their order.
fn cases_of(class: &Value) -> Vec<(&'static str, Value)> {
    let Ok(class) = string(class) else { return Vec::new() };
    let class = class.trim_start_matches('\\');
    if crate::factories::CONSTANTS.contains(&class) {
        return Vec::new();
    }
    crate::factories::ENUMS.iter().filter(|(owner, ..)| *owner == class).filter_map(|(_, case, value)| Some((*case, parse_json(value.as_bytes())?))).collect()
}

fn reflected_case(class: &Value, name: &Value) -> Option<Value> {
    let (case, _) = cases_of(class).into_iter().find(|(case, _)| text(case) == *name)?;
    Some(object(REFLECTED_CASE, vec![("name".into(), text(case)), ("class".into(), text(string(class).ok()?.trim_start_matches('\\')))]))
}

/// What `new ReflectionEnum(Status::class)` and its cases say. A case without a value has its name as its value here.
fn reflected_enum(class: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let cases = cases_of(class);
    let is_backed = crate::factories::UNIT_ENUMS.iter().all(|known| text(known) != *class);
    let whole = string(class)?;
    Ok(Some(match (name, args) {
        ("getName", []) => class.clone(),
        ("getShortName", []) => text(short(&whole)),
        ("getNamespaceName", []) => text(whole.rsplit_once('\\').map_or("", |(space, _)| space)),
        ("inNamespace", []) => Bool(whole.contains('\\')),
        ("isEnum" | "isFinal" | "isUserDefined", []) => Bool(true),
        ("isInterface" | "isTrait" | "isAbstract" | "isAnonymous" | "isInstantiable" | "isInternal" | "isCloneable", []) => Bool(false),
        ("isBacked", []) => Bool(is_backed),
        ("getBackingType", []) if !is_backed => Null,
        ("getBackingType", []) => object(REFLECTED_TYPE, vec![("name".into(), text(if matches!(cases.first(), Some((_, Int(_)))) { "int" } else { "string" }))]),
        ("hasCase" | "isCase", [case @ Text(_)]) => Bool(cases.iter().any(|(known, _)| text(known) == *case)),
        ("getCase", [case @ Text(_)]) => match reflected_case(class, case) {
            Some(case) => case,
            None => return Err(super::rust_backend::exception_of("ReflectionException", &format!("Case {whole}::{} does not exist", string(case)?))),
        },
        ("getCases", []) => list_of(cases.iter().filter_map(|(case, _)| reflected_case(class, &text(case)))),
        ("implementsInterface", [interface @ Text(_)]) if matches!(string(interface)?.trim_start_matches('\\'), "UnitEnum") => Bool(true),
        ("implementsInterface", [interface @ Text(_)]) if matches!(string(interface)?.trim_start_matches('\\'), "BackedEnum") => Bool(is_backed),
        _ => return Err(format!("needs PHP (ReflectionEnum->{name}() of {whole})").into()),
    }))
}

/// `$property->setValue($object, $value)` of a class of the tests. The state of an object of the application is in the
/// application in Rust, which no name of a property of PHP reaches.
fn set_reflected(name: &str, of: &Value, value: &Value) -> Result<Value> {
    let Some((class, _)) = plain_object(of) else { return Err(format!("needs PHP (ReflectionProperty->setValue() of {})", shown(of)).into()) };
    if class == "stdClass" {
        set_property(of, name, value.clone());
        return Ok(Null);
    }
    let Some(found) = class_of(&class)? else {
        return Err(format!("needs PHP (ReflectionProperty->setValue() of the property ${name} of a {}, whose state the application in Rust keeps)", short(&class)).into());
    };
    let above = outline_of(&found.name)?.map(|outline| outline.class);
    let classes = lineage(&found)?;
    let member = classes.iter().chain(&above).find_map(|class| class.declared.iter().find(|member| member.name == name));
    let Some(member) = member.filter(|member| !member.readonly) else {
        return Err(format!("needs PHP (ReflectionProperty->setValue() of ${name} of a {}, which {})", short(&class), if member.is_some() { "is readonly" } else { "its PHP here doesn't have" }).into());
    };
    let value = super::rust_backend::of_type(name, &member.kind, value.clone())?;
    set_property(of, name, value);
    Ok(Null)
}

pub fn reflected(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    if class == REFLECTED_ENUM {
        return reflected_enum(&property(&properties, "name").clone(), name, args);
    }
    if class == REFLECTED_CASE {
        let (of, case) = (property(&properties, "class").clone(), property(&properties, "name").clone());
        let value = cases_of(&of).into_iter().find(|(known, _)| text(known) == case).map(|(_, value)| value).ok_or("a case of an enum")?;
        return Ok(Some(match (name, args) {
            ("getName", []) => case,
            ("isCase" | "isPublic", []) => Bool(true),
            ("getEnum" | "getDeclaringClass", []) => object(REFLECTED_ENUM, vec![("name".into(), of)]),
            ("getBackingValue", []) if crate::factories::UNIT_ENUMS.iter().all(|known| text(known) != of) => value,
            ("getValue", []) => {
                #[cfg(rust_data)]
                super::data::objects::declares(name, &string(&of)?, &value);
                value
            }
            _ => return Err(format!("needs PHP (ReflectionEnumBackedCase->{name}())").into()),
        }));
    }
    if let (REFLECTED_TYPE, "getName" | "__toString" | "(string)", []) = (class.as_str(), name, args) {
        return Ok(Some(property(&properties, "name").clone()));
    }
    let held = |wanted: &str| property(&properties, wanted).clone();
    Ok(match (class.as_str(), name, args) {
        (REFLECTED_OBJECT, "getProperty", [property @ Text(_)]) => Some(object(REFLECTED_PROPERTY, vec![("name".into(), property.clone())])),
        (REFLECTED_PROPERTY, "setAccessible", [_]) => Some(Null),
        (REFLECTED_PROPERTY, "getName", []) => Some(held("name")),
        (REFLECTED_PROPERTY, "setValue", [of @ Object(_), value]) => Some(set_reflected(&string(&held("name"))?, of, value)?),
        // By the name of the class, which only asks what its objects have.
        (REFLECTED_OBJECT, "getProperty", [property @ Text(_)]) => Some(object(REFLECTED_PROPERTY, vec![("name".into(), property.clone()), ("class".into(), held("name"))])),
        (REFLECTED_OBJECT, "hasMethod", [method]) if plain_object(&held("object")).is_some() => {
            let class = plain_object(&held("object")).map_or_else(String::new, |(class, _)| class);
            Some(Bool(has_method(&class, &string(method)?)?.ok_or_else(|| format!("needs PHP (whether {} has the method {})", short(&class), shown(method)))?))
        }
        (REFLECTED_OBJECT, "hasProperty", [property @ Text(_)]) if plain_object(&held("object")).is_some() => {
            let class = plain_object(&held("object")).map_or_else(String::new, |(class, _)| class);
            let classes = whole_lineage(&class)?.ok_or_else(|| format!("needs PHP (the properties of a {})", short(&class)))?;
            let has = classes.iter().any(|class| class.properties.iter().map(|(name, ..)| name).chain(class.declared.iter().map(|member| &member.name)).any(|name| text(name) == *property));
            Some(Bool(has || plain_object(&held("object")).is_some_and(|(_, properties)| properties.iter().any(|(name, _)| text(name) == *property))))
        }
        (REFLECTED_OBJECT, "getName" | "getShortName", []) if plain_object(&held("object")).is_some_and(|(class, _)| !class.contains('#')) => {
            let class = plain_object(&held("object")).map_or_else(String::new, |(class, _)| class);
            Some(text(if name == "getName" { class.trim_start_matches('\\') } else { short(&class) }))
        }
        (REFLECTED_PROPERTY, "getValue", [of]) => {
            let property = string(&held("name"))?;
            let (class, properties) = plain_object(of).ok_or_else(|| format!("needs PHP (ReflectionProperty->getValue() of {}, which is no object of the test)", shown(of)))?;
            let value = properties.into_iter().find(|(name, _)| *name == property).map(|(_, value)| value);
            match value {
                Some(value) => {
                    // An array in PHP too, and no collection.
                    #[cfg(rust_data)]
                    if class_of(&class)?.is_some_and(|found| lineage(&found).is_ok_and(|classes| classes.iter().flat_map(|class| &class.declared).any(|member| member.name == property && matches!(member.kind.as_str(), "array" | "?array")))) {
                        super::data::objects::listed_by_helper(&value);
                    }
                    Some(value)
                }
                None => return Err(of_outlined(&class, &format!("${property}"))?.unwrap_or_else(|| format!("needs PHP (ReflectionProperty->getValue() of ${property} of a {}, which the object doesn't have here)", short(&class))).into()),
            }
        }
        // One about a class by its name, or a method of it: steps::method_of has them.
        (REFLECTED_OBJECT, ..) if held("object") == Null || name == "getMethod" => None,
        (REFLECTED_OBJECT | REFLECTED_PROPERTY, ..) => return Err(format!("needs PHP ({class}->{name}())").into()),
        _ => None,
    })
}

/// The columns that the name of Laravel's dynamic where has: `whereCodeAndKind` has `code` and `kind`.
pub fn columns_in_name(name: &str) -> Option<Vec<String>> {
    let capital = |rest: &str| rest.starts_with(|first: char| first.is_ascii_uppercase());
    let mut rest = name.strip_prefix("where").filter(|named| capital(named))?;
    let mut columns = vec![String::new()];
    while let Some(letter) = rest.chars().next() {
        if let Some(next) = rest.strip_prefix("And").filter(|next| capital(next)) {
            columns.push(String::new());
            rest = next;
            continue;
        }
        let column = columns.last_mut()?;
        if letter.is_ascii_uppercase() && !column.is_empty() {
            column.push('_');
        }
        column.push(letter.to_ascii_lowercase());
        rest = &rest[letter.len_utf8()..];
    }
    Some(columns)
}

// --- hash('xxh128') ---------------------------------------------------------------------------------

/// The secret of XXH3, in words of eight bytes.
const XXH3_SECRET: [u64; 24] = [
    0xbe4b_a423_396c_feb8, 0x1cad_21f7_2c81_017c, 0xdb97_9083_e96d_d4de, 0x1f67_b3b7_a4a4_4072,
    0x78e5_c0cc_4ee6_79cb, 0x2172_ffcc_7dd0_5a82, 0x8e24_43f7_7446_08b8, 0x4c26_3a81_e690_35e0,
    0xcb00_c391_bb52_283c, 0xa32e_531b_8b65_d088, 0x4ef9_0da2_9748_6471, 0xd8ac_dea9_46ef_1938,
    0x3f34_9ce3_3f76_faa8, 0x1d4f_0bc7_c7bb_dcf9, 0x3159_b4cd_4be0_518a, 0x6473_78d9_c97e_9fc8,
    0xc3eb_d334_83ac_c5ea, 0xeb63_13fa_ffa0_81c5, 0x49da_f0b7_51dd_0d17, 0x9e68_d429_2655_16d3,
    0xfca1_477d_58be_162b, 0xce31_d07a_d1b8_f88f, 0x2804_1695_8f3a_cb45, 0x7e40_4bbb_cafb_d7af,
];
const XXH_PRIME32_2: u64 = 0x85EB_CA77;
const XXH_PRIME64_1: u64 = 0x9E37_79B1_85EB_CA87;
const XXH_PRIME64_2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const XXH_PRIME64_3: u64 = 0x1656_67B1_9E37_79F9;
const XXH_PRIME64_4: u64 = 0x85EB_CA77_C2B2_AE63;

/// XXH3 of 128 bits without a seed, of up to 240 bytes: longer texts take another way.
fn xxh128(data: &[u8]) -> Option<u128> {
    let secret: Vec<u8> = XXH3_SECRET.iter().flat_map(|word| word.to_le_bytes()).collect();
    let word = |bytes: &[u8], at: usize| (0..8).fold(0, |word, i| word | u64::from(bytes[at + i]) << (8 * i));
    let half = |bytes: &[u8], at: usize| (0..4).fold(0, |half, i| half | u64::from(bytes[at + i]) << (8 * i));
    let keys = |at: usize| word(&secret, at) ^ word(&secret, at + 8);
    let product = |a: u64, b: u64| {
        let product = u128::from(a) * u128::from(b);
        (product as u64, (product >> 64) as u64)
    };
    let stir = |mut hash: u64| {
        hash = (hash ^ hash >> 37).wrapping_mul(0x1656_6791_9E37_79F9);
        hash ^ hash >> 32
    };
    let stir_as_64 = |mut hash: u64| {
        hash = (hash ^ hash >> 33).wrapping_mul(XXH_PRIME64_2);
        hash = (hash ^ hash >> 29).wrapping_mul(XXH_PRIME64_3);
        hash ^ hash >> 32
    };
    let size = data.len();
    let length = size as u64;
    let (low, high) = match size {
        0 => (stir_as_64(keys(64)), stir_as_64(keys(80))),
        1..=3 => {
            let low = u32::from(data[0]) << 16 | u32::from(data[size / 2]) << 24 | u32::from(data[size - 1]) | (size as u32) << 8;
            let high = low.swap_bytes().rotate_left(13);
            (stir_as_64(u64::from(low) ^ half(&secret, 0) ^ half(&secret, 4)), stir_as_64(u64::from(high) ^ half(&secret, 8) ^ half(&secret, 12)))
        }
        4..=8 => {
            let keyed = (half(data, 0) | half(data, size - 4) << 32) ^ keys(16);
            let (mut low, mut high) = product(keyed, XXH_PRIME64_1.wrapping_add(length << 2));
            high = high.wrapping_add(low << 1);
            low ^= high >> 3;
            low = (low ^ low >> 35).wrapping_mul(0x9FB2_1C65_1E98_DF25);
            (low ^ low >> 28, stir(high))
        }
        9..=16 => {
            let (first, last) = (word(data, 0), word(data, size - 8));
            let (mut low, mut high) = product(first ^ last ^ keys(32), XXH_PRIME64_1);
            low = low.wrapping_add((length - 1) << 54);
            let last = last ^ keys(48);
            high = high.wrapping_add(last).wrapping_add((last & 0xFFFF_FFFF) * (XXH_PRIME32_2 - 1));
            low ^= high.swap_bytes();
            let (mixed, over) = product(low, XXH_PRIME64_2);
            (stir(mixed), stir(over.wrapping_add(high.wrapping_mul(XXH_PRIME64_2))))
        }
        17..=240 => {
            let folded = |at: usize, key: usize| {
                let (low, high) = product(word(data, at) ^ word(&secret, key), word(data, at + 8) ^ word(&secret, key + 8));
                low ^ high
            };
            let sum = |at: usize| word(data, at).wrapping_add(word(data, at + 8));
            let mix = |(low, high): (u64, u64), one: usize, other: usize, key: usize| (low.wrapping_add(folded(one, key)) ^ sum(other), high.wrapping_add(folded(other, key + 16)) ^ sum(one));
            let mut state = (length.wrapping_mul(XXH_PRIME64_1), 0);
            if size <= 128 {
                for part in (0..(size - 1) / 32 + 1).rev() {
                    state = mix(state, 16 * part, size - 16 * (part + 1), 32 * part);
                }
            } else {
                for part in 0..4 {
                    state = mix(state, 32 * part, 32 * part + 16, 32 * part);
                }
                state = (stir(state.0), stir(state.1));
                for part in 4..size / 32 {
                    state = mix(state, 32 * part, 32 * part + 16, 32 * (part - 4) + 3);
                }
                state = mix(state, size - 16, size - 32, 103);
            }
            let high = state.0.wrapping_mul(XXH_PRIME64_1).wrapping_add(state.1.wrapping_mul(XXH_PRIME64_4)).wrapping_add(length.wrapping_mul(XXH_PRIME64_2));
            (stir(state.0.wrapping_add(state.1)), stir(high).wrapping_neg())
        }
        _ => return None,
    };
    Some(u128::from(high) << 64 | u128::from(low))
}

/// An address as FILTER_VALIDATE_EMAIL takes it, but for a quoted local part and an IP in place of the domain.
fn is_address(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else { return false };
    let atom = |part: &str| !part.is_empty() && part.bytes().all(|letter| letter.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~-".contains(&letter));
    let label = |part: &str| part.len() < 64 && !part.is_empty() && !part.starts_with('-') && !part.ends_with('-') && part.bytes().all(|letter| letter.is_ascii_alphanumeric() || letter == b'-');
    let labels: Vec<&str> = domain.split('.').collect();
    value.len() <= 254 && local.len() <= 64 && local.split('.').all(atom) && labels.len() > 1 && labels.iter().all(|part| label(part)) && labels.last().is_some_and(|last| last.starts_with(|letter: char| letter.is_ascii_alphabetic()))
}

// --- Numbers of any length ------------------------------------------------------------

/// A number of BCMath: its digits, the last ones of which are decimals.
#[derive(Clone)]
struct Exact {
    negative: bool,
    digits: Vec<u8>,
    decimals: usize,
}

fn scale_of(rest: &[Value]) -> Result<usize> {
    match rest {
        [Int(scale)] => usize::try_from(*scale).map_err(|_| "a scale below 0, which throws".into()),
        // The ini `bcmath.scale`, which is 0.
        _ => Ok(0),
    }
}

impl Exact {
    fn read(value: &str) -> Result<Self> {
        let digits = value.strip_prefix(['-', '+']).unwrap_or(value);
        let (whole, decimals) = digits.split_once('.').unwrap_or((digits, ""));
        if whole.is_empty() || !(whole.to_owned() + decimals).bytes().all(|digit| digit.is_ascii_digit()) {
            return Err(format!("needs PHP ({value:?} as a number of BCMath)").into());
        }
        Ok(Self { negative: value.starts_with('-'), digits: whole.bytes().chain(decimals.bytes()).map(|digit| digit - b'0').collect(), decimals: decimals.len() })
    }

    /// With these decimals: the ones that are over go, without rounding.
    fn cut(mut self, decimals: usize) -> Self {
        let whole = self.digits.len() - self.decimals;
        self.digits.resize(whole + decimals, 0);
        self.decimals = decimals;
        self.negative &= self.digits.iter().any(|digit| *digit != 0);
        self
    }

    /// The digits of both with the same places.
    fn level(&self, other: &Self) -> (Vec<u8>, Vec<u8>) {
        let decimals = self.decimals.max(other.decimals);
        let whole = (self.digits.len() - self.decimals).max(other.digits.len() - other.decimals);
        let of = |number: &Self| {
            let mut digits = vec![0; whole - (number.digits.len() - number.decimals)];
            digits.extend(&number.digits);
            digits.resize(whole + decimals, 0);
            digits
        };
        (of(self), of(other))
    }

    fn against(&self, other: &Self) -> std::cmp::Ordering {
        let (one, two) = self.level(other);
        match (self.negative, other.negative) {
            (false, false) => one.cmp(&two),
            (true, true) => two.cmp(&one),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
        }
    }

    fn plus(&self, other: &Self) -> Self {
        let (one, two) = self.level(other);
        let decimals = self.decimals.max(other.decimals);
        if self.negative == other.negative {
            let mut digits = vec![0; one.len() + 1];
            let mut over = 0;
            for at in (0..one.len()).rev() {
                let sum = one[at] + two[at] + over;
                digits[at + 1] = sum % 10;
                over = sum / 10;
            }
            digits[0] = over;
            return Self { negative: self.negative, digits, decimals };
        }
        let (large, small, negative) = if one >= two { (one, two, self.negative) } else { (two, one, other.negative) };
        Self { negative, digits: without(&large, &small), decimals }
    }

    fn times(&self, other: &Self) -> Self {
        let mut sums = vec![0_u32; self.digits.len() + other.digits.len()];
        for (at, one) in self.digits.iter().enumerate().rev() {
            for (place, two) in other.digits.iter().enumerate().rev() {
                let sum = sums[at + place + 1] + u32::from(*one) * u32::from(*two);
                sums[at + place + 1] = sum % 10;
                sums[at + place] += sum / 10;
            }
        }
        Self { negative: self.negative != other.negative, digits: sums.into_iter().map(|digit| digit as u8).collect(), decimals: self.decimals + other.decimals }
    }

    fn over(&self, other: &Self, scale: usize) -> Result<Self> {
        if other.digits.iter().all(|digit| *digit == 0) {
            return Err("a division of BCMath by zero, which throws".into());
        }
        let (mut one, two) = self.level(other);
        one.resize(one.len() + scale, 0);
        let (mut digits, mut rest) = (Vec::with_capacity(one.len()), vec![0; two.len() + 1]);
        let two: Vec<u8> = std::iter::once(0).chain(two).collect();
        for next in one {
            rest.remove(0);
            rest.push(next);
            let mut times = 0;
            while rest >= two {
                rest = without(&rest, &two);
                times += 1;
            }
            digits.push(times);
        }
        // At least one digit before the point.
        while digits.len() <= scale {
            digits.insert(0, 0);
        }
        Ok(Self { negative: self.negative != other.negative, digits, decimals: scale })
    }

    fn written(self) -> String {
        let (whole, decimals) = self.digits.split_at(self.digits.len() - self.decimals);
        let of = |digits: &[u8]| digits.iter().map(|digit| char::from(b'0' + digit)).collect::<String>();
        let whole = of(whole);
        let whole = whole.trim_start_matches('0');
        format!("{}{}{}{}", if self.negative { "-" } else { "" }, if whole.is_empty() { "0" } else { whole }, if decimals.is_empty() { "" } else { "." }, of(decimals))
    }
}

/// The digits of a number less those of another that is not larger, with as many places.
fn without(large: &[u8], small: &[u8]) -> Vec<u8> {
    let mut digits = large.to_vec();
    let mut under = 0;
    for at in (0..digits.len()).rev() {
        let take = small[at] + under;
        under = u8::from(digits[at] < take);
        digits[at] = digits[at] + 10 * under - take;
    }
    digits
}

fn exact(name: &str, one: &str, other: &str, scale: usize) -> Result<String> {
    let (one, mut other) = (Exact::read(one)?, Exact::read(other)?);
    let made = match name {
        "bcmul" => one.times(&other),
        "bcdiv" => one.over(&other, scale)?,
        "bcmod" => {
            let whole = one.over(&other, 0)?;
            let mut taken = whole.times(&other);
            taken.negative = !taken.negative;
            one.plus(&taken)
        }
        _ => {
            other.negative ^= name == "bcsub";
            one.plus(&other)
        }
    };
    Ok(made.cut(scale).written())
}

// --- What PHP writes of a value -----------------------------------------------------

/// pack() of whole numbers, of hexadecimal digits and of texts.
fn packed(codes: &str, values: &[Value]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut values = values.iter();
    let mut codes = codes.chars().peekable();
    while let Some(code) = codes.next() {
        let mut times = String::new();
        while let Some(next) = codes.next_if(|next| next.is_ascii_digit() || *next == '*') {
            times.push(next);
        }
        let mut next = || values.next().ok_or_else(|| Box::<dyn std::error::Error>::from("pack() with fewer values than codes, which throws"));
        match code {
            'H' | 'a' | 'A' if times == "*" && code == 'H' => {
                let hex = function("hex2bin", &[next()?.clone()])?.filter(|bytes| matches!(bytes, Text(_))).ok_or("needs PHP (pack('H*') of no pairs of digits)")?;
                out.extend(bytes_of(&hex)?);
            }
            'a' | 'A' => {
                let bytes = bytes_of(next()?)?;
                let long = match times.as_str() {
                    "*" => bytes.len(),
                    "" => 1,
                    times => times.parse()?,
                };
                let fill = if code == 'a' { 0 } else { b' ' };
                out.extend(bytes.into_iter().chain(std::iter::repeat(fill)).take(long));
            }
            'C' | 'c' | 'n' | 'v' | 'N' | 'V' | 'J' | 'P' => {
                let count = match times.as_str() {
                    "*" => values.len(),
                    "" => 1,
                    times => times.parse()?,
                };
                for _ in 0..count {
                    let number = int_of(values.next().ok_or("pack() with fewer values than codes, which throws")?)?;
                    match code {
                        'n' => out.extend((number as u16).to_be_bytes()),
                        'v' => out.extend((number as u16).to_le_bytes()),
                        'N' => out.extend((number as u32).to_be_bytes()),
                        'V' => out.extend((number as u32).to_le_bytes()),
                        'J' => out.extend(number.to_be_bytes()),
                        'P' => out.extend(number.to_le_bytes()),
                        _ => out.push(number as u8),
                    }
                }
            }
            other => return Err(format!("needs PHP (pack() with the code {other})").into()),
        }
    }
    if values.next().is_some() {
        return Err("pack() with more values than codes, which warns".into());
    }
    Ok(out)
}

// --- CSV and the streams in memory ------------------------------------------------------

/// The delimiter, the enclosure and the escape letter that a function of CSV is given.
struct Marks {
    between: u8,
    quote: u8,
    escape: Option<u8>,
}

fn marks_of_csv(rest: &[Value]) -> Result<Marks> {
    let one = |at: usize, usual: u8| match rest.get(at) {
        None => Ok(Some(usual)),
        Some(Text(letters)) if letters.len() <= 1 => Ok(letters.first().copied()),
        _ => Err("a letter of CSV of more than a byte, which throws"),
    };
    let wrong = "an empty letter of CSV, which throws";
    Ok(Marks { between: one(0, b',')?.ok_or(wrong)?, quote: one(1, b'"')?.ok_or(wrong)?, escape: one(2, b'\\')? })
}

/// The row of CSV that starts there, None at the end, and where the next one starts.
fn row_of_csv(bytes: &[u8], from: usize, marks: &Marks) -> (Option<Value>, usize) {
    if from >= bytes.len() {
        // str_getcsv('') has a field, which is null.
        return if bytes.is_empty() { (Some(list![Null]), 0) } else { (None, from) };
    }
    let mut fields = Vec::new();
    let mut at = from;
    let is_end = |at: usize| at >= bytes.len() || matches!(bytes[at], b'\n' | b'\r');
    if is_end(at) {
        fields.push(Null);
    } else {
        loop {
            let mut field = Vec::new();
            let start = at + bytes[at..].iter().take_while(|byte| matches!(byte, b' ' | b'\t') && **byte != marks.between).count();
            if bytes.get(start) == Some(&marks.quote) {
                at = start + 1;
                while let Some(byte) = bytes.get(at) {
                    if Some(*byte) == marks.escape && *byte != marks.quote && at + 1 < bytes.len() {
                        field.extend([*byte, bytes[at + 1]]);
                        at += 2;
                    } else if *byte != marks.quote {
                        field.push(*byte);
                        at += 1;
                    } else if bytes.get(at + 1) == Some(&marks.quote) {
                        field.push(*byte);
                        at += 2;
                    } else {
                        at += 1;
                        break;
                    }
                }
            }
            // What follows the closing quote is of the field too.
            while !is_end(at) && bytes[at] != marks.between {
                field.push(bytes[at]);
                at += 1;
            }
            fields.push(Text(field));
            if is_end(at) {
                break;
            }
            at += 1;
            if is_end(at) {
                fields.push(text(""));
                break;
            }
        }
    }
    if bytes.get(at) == Some(&b'\r') && bytes.get(at + 1) == Some(&b'\n') {
        at += 1;
    }
    (Some(list_of(fields)), (at + 1).min(bytes.len()))
}

/// The line that fputcsv() writes of a row.
fn line_of_csv(row: &[Value], marks: &Marks, end: &[u8]) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    for (at, field) in row.iter().enumerate() {
        if at > 0 {
            line.push(marks.between);
        }
        let field = bytes_of(&text(&string(field)?))?;
        if !field.iter().any(|byte| [marks.between, marks.quote, b'\n', b'\r', b'\t', b' '].contains(byte) || Some(*byte) == marks.escape) {
            line.extend(field);
            continue;
        }
        line.push(marks.quote);
        let mut escaped = false;
        for byte in field {
            if Some(byte) == marks.escape && byte != marks.quote {
                escaped = true;
            } else if !escaped && byte == marks.quote {
                line.push(marks.quote);
            } else {
                escaped = false;
            }
            line.push(byte);
        }
        line.push(marks.quote);
    }
    line.extend(end);
    Ok(line)
}

const STREAM: &str = "resource (stream)";

pub(super) fn is_stream(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == STREAM)
}

struct Stream {
    bytes: Vec<u8>,
    at: usize,
    /// Whether a read asked for more than there was.
    ended: bool,
    file: Option<OpenFile>,
}

/// The file of a stream that isn't in memory, and what its mode lets do with it.
struct OpenFile {
    file: std::fs::File,
    path: std::path::PathBuf,
    reads: bool,
    writes: bool,
    appends: bool,
    /// Its size and its time when the stream last read or wrote it.
    seen: (u64, std::time::SystemTime),
}

impl OpenFile {
    fn state(file: &std::fs::File) -> Result<(u64, std::time::SystemTime)> {
        let known = file.metadata()?;
        Ok((known.len(), known.modified()?))
    }

    fn write(&mut self, at: usize, bytes: &[u8]) -> Result<()> {
        use std::io::{Seek, Write};
        if !self.appends {
            self.file.seek(std::io::SeekFrom::Start(at as u64))?;
        }
        self.file.write_all(bytes)?;
        self.seen = Self::state(&self.file)?;
        Ok(())
    }

    /// Whether PHP does that with a file of this mode. Else it warns, or what it gives depends on its buffer.
    fn allows(&self, name: &str) -> Result<bool> {
        let is_read = self.reads && !self.appends;
        let is_as_seen = || -> Result<bool> { Ok(self.seen == Self::state(&self.file)?) };
        Ok(match name {
            "fwrite" | "fputs" | "fputcsv" => self.writes && (!is_read || is_as_seen()?),
            "ftell" => true,
            "ftruncate" => self.writes && !self.appends && (!is_read || is_as_seen()?),
            "rewind" | "fseek" => !self.appends,
            _ => is_read && is_as_seen()?,
        })
    }
}

/// `fopen()` of a file. Whether the test may write that path is for who calls it to say.
pub fn open_file(path: &std::path::Path, mode: &str) -> Result<Value> {
    use std::io::Read;
    let unknown = || format!("needs PHP (fopen() of {} with the mode {mode})", path.display());
    let mut letters = mode.chars();
    let kind = letters.next().filter(|kind| "rwaxc".contains(*kind)).ok_or_else(unknown)?;
    let rest = letters.as_str();
    if rest.chars().any(|letter| !"b+".contains(letter)) || path.is_dir() {
        return Err(unknown().into());
    }
    let both = rest.contains('+');
    let (reads, writes) = (kind == 'r' || both, kind != 'r' || both);
    let mut file = std::fs::OpenOptions::new()
        .read(reads)
        .write(writes)
        .append(kind == 'a')
        .create(matches!(kind, 'w' | 'a' | 'c'))
        .create_new(kind == 'x')
        .truncate(kind == 'w')
        .open(path)
        .map_err(|error| format!("{}: {error}", unknown()))?;
    let mut bytes = Vec::new();
    if reads && kind != 'a' {
        file.read_to_end(&mut bytes)?;
    }
    let seen = OpenFile::state(&file)?;
    Ok(new_stream(Stream { bytes, at: 0, ended: false, file: Some(OpenFile { file, path: path.canonicalize()?, reads, writes, appends: kind == 'a', seen }) }))
}

/// At the end of a case, which closes the files that it left open.
pub fn forget_streams() {
    STREAMS.with_borrow_mut(Vec::clear);
}

fn new_stream(stream: Stream) -> Value {
    let id = STREAMS.with_borrow_mut(|streams| {
        streams.push(Some(stream));
        streams.len() - 1
    });
    object(STREAM, vec![("id".into(), Int(id as i64))])
}

/// Which stream STDERR is. The test only writes to it, for who looks at the run.
const ERRORS: i64 = -1;

/// The lines that `file()` gives, with FILE_IGNORE_NEW_LINES (2) and FILE_SKIP_EMPTY_LINES (4).
pub(super) fn lines_of_file(bytes: &[u8], flags: i64) -> Value {
    let lines = bytes.split_inclusive(|byte| *byte == b'\n').map(|line| match line.strip_suffix(b"\n") {
        Some(bare) if flags & 2 != 0 => bare.strip_suffix(b"\r").unwrap_or(bare),
        _ => line,
    });
    // Without the first flag no line is empty: each has its end.
    super::answers::list_of(lines.filter(|line| flags & 4 == 0 || !line.is_empty()).map(|line| Text(line.to_vec())))
}

thread_local! {
    /// The streams that the test opened, None once it closes one.
    static STREAMS: std::cell::RefCell<Vec<Option<Stream>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The functions of a stream of `php://memory`, of `php://temp` and of a file, and what PHP says of one. None for what is of no stream.
fn of_streams(name: &str, args: &[Value]) -> Result<Option<Value>> {
    if name == "fopen" {
        let [Text(path), Text(mode)] = args else { return Ok(None) };
        let path = String::from_utf8_lossy(path);
        if path != "php://memory" && !path.starts_with("php://temp") || !mode.contains(&b'+') || mode.contains(&b'a') {
            return Ok(None);
        }
        return Ok(Some(new_stream(Stream { bytes: Vec::new(), at: 0, ended: false, file: None })));
    }
    let Some((class, parts)) = args.first().and_then(plain_object).filter(|(class, _)| class == STREAM) else {
        return Ok(match (name, args) {
            ("is_resource", [_]) => Some(Bool(false)),
            ("constant STDERR", []) => Some(object(STREAM, vec![("id".into(), Int(ERRORS))])),
            _ => None,
        });
    };
    debug_assert_eq!(class, STREAM);
    if parts[0].1 == Int(ERRORS) {
        return match (name, args) {
            ("fwrite" | "fputs", [_, value]) => {
                let bytes = bytes_of(&text_of(value)?)?;
                eprint!("{}", String::from_utf8_lossy(&bytes));
                Ok(Some(Int(bytes.len() as i64)))
            }
            ("is_resource", [_]) => Ok(Some(Bool(true))),
            _ => Err(format!("needs PHP ({name}() of STDERR)").into()),
        };
    }
    let id = int_of(&parts[0].1)? as usize;
    let is_open = STREAMS.with_borrow(|streams| streams[id].is_some());
    match (name, args) {
        ("is_resource", [_]) => return Ok(Some(Bool(is_open))),
        ("is_object" | "is_string" | "is_array" | "is_int" | "is_bool" | "is_float" | "is_null" | "is_scalar" | "is_numeric" | "is_callable", [_]) => return Ok(Some(Bool(false))),
        ("gettype", [_]) => return Ok(Some(text(if is_open { "resource" } else { "resource (closed)" }))),
        ("fclose", [_]) if is_open => {
            STREAMS.with_borrow_mut(|streams| streams[id] = None);
            return Ok(Some(Bool(true)));
        }
        _ if !is_open => return Err(format!("{name}() of a closed stream, which throws").into()),
        _ => {}
    }
    STREAMS.with_borrow_mut(|streams| {
        let mut written = None;
        if let Some(file) = streams[id].as_ref().and_then(|stream| stream.file.as_ref()) {
            if !file.allows(name)? {
                return Err(format!("needs PHP ({name}() of a file opened in this mode, or that changed since)").into());
            }
            written = matches!(name, "fwrite" | "fputs" | "fputcsv" | "ftruncate").then(|| file.path.clone());
        }
        // What the others read of this file is old, also where its size and its time stay the same.
        if let Some(path) = written {
            let others = streams.iter_mut().enumerate().filter(|(other, _)| *other != id).filter_map(|(_, stream)| stream.as_mut()?.file.as_mut());
            others.filter(|file| file.path == path).for_each(|file| file.seen = (u64::MAX, std::time::UNIX_EPOCH));
        }
        let stream = streams[id].as_mut().ok_or("a closed stream")?;
        let write = |stream: &mut Stream, bytes: &[u8]| -> Result<Value> {
            if let Some(file) = &mut stream.file {
                file.write(stream.at, bytes)?;
                if !file.reads || file.appends {
                    stream.at += bytes.len();
                    return Ok(Int(bytes.len() as i64));
                }
            }
            // A place after the end is filled up to there.
            if stream.bytes.len() < stream.at + bytes.len() {
                stream.bytes.resize(stream.at + bytes.len(), 0);
            }
            stream.bytes[stream.at..stream.at + bytes.len()].copy_from_slice(bytes);
            stream.at += bytes.len();
            Ok(Int(bytes.len() as i64))
        };
        let take = |stream: &mut Stream, count: usize| {
            let from = stream.at.min(stream.bytes.len());
            let end = from.saturating_add(count).min(stream.bytes.len());
            stream.ended |= end - from < count;
            stream.at = stream.at.max(end);
            stream.bytes[from..end].to_vec()
        };
        Ok(Some(match (name, &args[1..]) {
            ("fwrite" | "fputs", [value]) => write(stream, &bytes_of(&text_of(value)?)?)?,
            ("rewind", []) => {
                (stream.at, stream.ended) = (0, false);
                Bool(true)
            }
            ("ftell", []) => Int(stream.at as i64),
            ("feof", []) => Bool(stream.ended),
            ("fseek", [Int(to)]) if *to >= 0 && (stream.file.is_some() || *to as usize <= stream.bytes.len()) => {
                (stream.at, stream.ended) = (*to as usize, false);
                Int(0)
            }
            // The place stays, though it is after the end.
            ("ftruncate", [Int(size)]) if *size >= 0 => {
                if let Some(file) = &mut stream.file {
                    file.file.set_len(*size as u64)?;
                    file.seen = OpenFile::state(&file.file)?;
                }
                if stream.file.as_ref().is_none_or(|file| file.reads) {
                    stream.bytes.resize(*size as usize, 0);
                }
                Bool(true)
            }
            ("stream_get_contents", []) => Text(take(stream, usize::MAX)),
            ("fread", [Int(count)]) if *count > 0 => Text(take(stream, *count as usize)),
            ("fgets", []) => {
                let from = stream.at.min(stream.bytes.len());
                match stream.bytes[from..].iter().position(|byte| *byte == b'\n') {
                    Some(line) => Text(take(stream, line + 1)),
                    None => match take(stream, usize::MAX) {
                        line if line.is_empty() => Bool(false),
                        line => Text(line),
                    },
                }
            }
            ("fputcsv", [Array(row), rest @ ..]) if rest.len() <= 4 => {
                let end = rest.get(3).map_or(Ok(b"\n".to_vec()), bytes_of)?;
                let row: Vec<Value> = row.iter().map(|(_, field)| field.clone()).collect();
                let line = line_of_csv(&row, &marks_of_csv(&rest[..rest.len().min(3)])?, &end)?;
                write(stream, &line)?
            }
            ("fgetcsv", rest) if rest.is_empty() || matches!(rest[0], Null | Int(0)) => {
                let marks = marks_of_csv(rest.get(1..).unwrap_or_default())?;
                if stream.at >= stream.bytes.len() {
                    stream.ended = true;
                    return Ok(Some(Bool(false)));
                }
                let (row, next) = row_of_csv(&stream.bytes, stream.at, &marks);
                stream.ended = next >= stream.bytes.len() && stream.bytes.last() != Some(&b'\n');
                stream.at = next;
                row.unwrap_or(Bool(false))
            }
            _ => return Err(format!("needs PHP ({name}() of a stream)").into()),
        }))
    })
}

fn text_of(value: &Value) -> Result<Value> {
    if let Text(_) = value { Ok(value.clone()) } else { Ok(text(&string(value)?)) }
}

// --- The names of the arguments ------------------------------------------------------------

/// The parameters of the functions of PHP that a test calls by their names, with what each one has by default.
pub(super) fn signature(name: &str) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match name.trim_start_matches('\\') {
        "Str::password" => &[("length", "32"), ("letters", "true"), ("numbers", "true"), ("symbols", "true"), ("spaces", "false")],
        "json_encode" => &[("value", ""), ("flags", "0"), ("depth", "512")],
        "json_decode" => &[("json", ""), ("associative", "null"), ("depth", "512"), ("flags", "0")],
        "in_array" | "array_search" => &[("needle", ""), ("haystack", ""), ("strict", "false")],
        "array_filter" => &[("array", ""), ("callback", "null"), ("mode", "0")],
        "array_slice" => &[("array", ""), ("offset", ""), ("length", "null"), ("preserve_keys", "false")],
        "array_fill" => &[("start_index", ""), ("count", ""), ("value", "")],
        "array_fill_keys" => &[("keys", ""), ("value", "")],
        "array_unique" => &[("array", ""), ("flags", "SORT_STRING")],
        "array_column" => &[("array", ""), ("column_key", ""), ("index_key", "null")],
        "array_reduce" => &[("array", ""), ("callback", ""), ("initial", "null")],
        "array_pad" => &[("array", ""), ("length", ""), ("value", "")],
        "array_chunk" => &[("array", ""), ("length", ""), ("preserve_keys", "false")],
        "array_combine" => &[("keys", ""), ("values", "")],
        "array_reverse" => &[("array", ""), ("preserve_keys", "false")],
        "array_key_exists" => &[("key", ""), ("array", "")],
        "iterator_to_array" => &[("iterator", ""), ("preserve_keys", "true")],
        "explode" => &[("separator", ""), ("string", ""), ("limit", "PHP_INT_MAX")],
        "implode" => &[("separator", ""), ("array", "")],
        "number_format" => &[("num", ""), ("decimals", "0"), ("decimal_separator", "'.'"), ("thousands_separator", "','")],
        "round" => &[("num", ""), ("precision", "0")],
        "intdiv" => &[("num1", ""), ("num2", "")],
        "range" => &[("start", ""), ("end", ""), ("step", "1")],
        "str_repeat" => &[("string", ""), ("times", "")],
        "str_pad" => &[("string", ""), ("length", ""), ("pad_string", "' '"), ("pad_type", "STR_PAD_RIGHT")],
        "str_replace" => &[("search", ""), ("replace", ""), ("subject", "")],
        "str_contains" | "str_starts_with" | "str_ends_with" => &[("haystack", ""), ("needle", "")],
        "substr" => &[("string", ""), ("offset", ""), ("length", "null")],
        "mb_substr" => &[("string", ""), ("start", ""), ("length", "null")],
        "preg_replace" => &[("pattern", ""), ("replacement", ""), ("subject", ""), ("limit", "-1")],
        "preg_split" => &[("pattern", ""), ("subject", ""), ("limit", "-1"), ("flags", "0")],
        "hash" => &[("algo", ""), ("data", ""), ("binary", "false")],
        "base64_decode" => &[("string", ""), ("strict", "false")],
        "htmlspecialchars" => &[("string", ""), ("flags", "11"), ("encoding", "null"), ("double_encode", "true")],
        "var_export" => &[("value", ""), ("return", "false")],
        "filter_var" => &[("value", ""), ("filter", "516"), ("options", "0")],
        "bcadd" | "bcsub" | "bcmul" | "bcdiv" | "bcmod" | "bccomp" => &[("num1", ""), ("num2", ""), ("scale", "null")],
        _ => return None,
    })
}

/// `strip_tags()` without tags to keep, letter by letter as PHP reads it: the text, a tag, `<?` and `<!`, a comment.
fn without_tags(given: &[u8]) -> Vec<u8> {
    #[derive(PartialEq)]
    enum Inside {
        Text,
        Tag,
        Code,
        Declaration,
        Comment,
    }
    let before = |at: usize, back: usize| at.checked_sub(back).map(|at| given[at]);
    let blank = |at: usize| given.get(at).is_some_and(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
    let mut out = Vec::new();
    let (mut inside, mut quote, mut last) = (Inside::Text, 0_u8, 0_u8);
    let (mut depth, mut parentheses, mut xml) = (0_usize, 0_i64, false);
    for (at, &byte) in given.iter().enumerate() {
        // A quote opens what the same one closes.
        let quoted = |quote: u8| if quote == 0 { byte } else { 0 };
        match (&inside, byte) {
            (Inside::Text, 0) => {}
            (Inside::Text, b'<') if quote != 0 => {}
            (Inside::Text, b'<') if blank(at + 1) => out.push(byte),
            (Inside::Text, b'<') => (inside, last) = (Inside::Tag, b'<'),
            (Inside::Comment, b'>') => {
                if quote == 0 && before(at, 1) == Some(b'-') && before(at, 2) == Some(b'-') {
                    inside = Inside::Text;
                }
            }
            (Inside::Comment, _) => {}
            (_, b'>') if depth > 0 => depth -= 1,
            (_, b'>') if quote != 0 => {}
            (Inside::Text, _) => out.push(byte),
            (Inside::Tag, b'<') if quote == 0 && !blank(at + 1) => depth += 1,
            (Inside::Tag, b'>') => {
                last = b'>';
                if !(xml && before(at, 1) == Some(b'-')) {
                    (inside, xml) = (Inside::Text, false);
                }
            }
            (Inside::Tag, b'"' | b'\'') if quote == 0 || quote == byte => quote = quoted(quote),
            (Inside::Tag, b'!') if before(at, 1) == Some(b'<') => (inside, last) = (Inside::Declaration, byte),
            (Inside::Tag, b'?') if before(at, 1) == Some(b'<') => (inside, parentheses) = (Inside::Code, 0),
            (Inside::Tag, _) => {}
            (Inside::Code, b'(') if !matches!(last, b'"' | b'\'') => {
                last = byte;
                parentheses += 1;
            }
            (Inside::Code, b')') if !matches!(last, b'"' | b'\'') => {
                last = byte;
                parentheses -= 1;
            }
            (Inside::Code, b'>') => {
                if parentheses == 0 && last != b'"' && before(at, 1) == Some(b'?') {
                    inside = Inside::Text;
                }
            }
            (Inside::Code, b'"' | b'\'') if before(at, 1) != Some(b'\\') => {
                if last == byte {
                    last = 0;
                } else if last != b'\\' {
                    last = byte;
                }
                if quote == 0 || quote == byte {
                    quote = quoted(quote);
                }
            }
            // `<?xml` is a tag, and no code; PHP does not see it at the very start.
            (Inside::Code, b'l' | b'L') if at > 4 && given[at - 4..at].eq_ignore_ascii_case(b"<?xm") => (inside, xml) = (Inside::Tag, true),
            (Inside::Code, _) => {}
            (Inside::Declaration, b'>') => inside = Inside::Text,
            (Inside::Declaration, b'"' | b'\'') if before(at, 1) != Some(b'\\') && (quote == 0 || quote == byte) => quote = quoted(quote),
            (Inside::Declaration, b'-') if before(at, 1) == Some(b'-') && before(at, 2) == Some(b'!') => inside = Inside::Comment,
            (Inside::Declaration, b'E' | b'e') if at > 6 && given[at - 6..at].eq_ignore_ascii_case(b"doctyp") => inside = Inside::Tag,
            (Inside::Declaration, _) => {}
        }
    }
    out
}
