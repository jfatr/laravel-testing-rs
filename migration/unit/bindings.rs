// What a test that listens to the queries gets of their bindings. laravel-rust tells the type of each one, and its value
// only when the application binds it with `bind_visible()`: the others are what the relay saw pass to PostgreSQL. For one
// that neither tells the test gets a stand-in that it may keep and ask for its type: whatever reads its value needs PHP.

use laravel::db::Binding;

const HIDDEN: &str = "\u{1}a binding that laravel-rust hides: ";

thread_local! {
    /// Whether this case got a stand-in, since nearly none does.
    static GIVEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether something that can't fail looked at one.
    static READ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The process of PostgreSQL that the relay keeps the queries of for this case.
    static PROCESS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// The types that a value may have in PHP: `s`, `i`, `f` and `b`, and `?` after one that may be null too.
fn kind(type_name: &str) -> &'static str {
    let (name, optional) = match type_name.trim_start_matches('&').strip_prefix("core::option::Option<").and_then(|name| name.strip_suffix('>')) {
        Some(name) => (name, true),
        None => (type_name, false),
    };
    match (name.trim_start_matches('&'), optional) {
        ("str" | "alloc::string::String" | "uuid::Uuid", false) => "s",
        ("str" | "alloc::string::String" | "uuid::Uuid", true) => "s?",
        ("i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64", false) => "i",
        ("i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64", true) => "i?",
        ("f32" | "f64", false) => "f",
        ("f32" | "f64", true) => "f?",
        ("bool", false) => "b",
        ("bool", true) => "b?",
        _ => "",
    }
}

/// The value that the application shows, which is its `Debug` text.
fn shown_value(kind: &str, debug: &str) -> Option<Value> {
    let debug = match (debug, kind.ends_with('?')) {
        ("None", true) => return Some(Null),
        (debug, true) => debug.strip_prefix("Some(")?.strip_suffix(')')?,
        (debug, false) => debug,
    };
    match kind.trim_end_matches('?') {
        "i" => debug.parse().ok().map(Int),
        "f" => debug.parse().ok().map(Float),
        "b" => debug.parse().ok().map(Bool),
        // One with an escape stays hidden, except the ones that JSON writes alike.
        "s" => match debug.strip_prefix('"') {
            Some(_) => serde_json::from_str::<String>(&debug.replace("\\'", "'")).ok().map(|value| text(&value)),
            None => Some(text(debug)),
        },
        _ => None,
    }
}

fn stand_in(kind: &str) -> Value {
    text(&format!("{HIDDEN}{kind}\u{1}"))
}

/// From now on the relay keeps what the queries of the case are bound with.
pub fn watch(process: Option<u32>) {
    process.into_iter().for_each(super::relay::wire::watch);
    PROCESS.set(process);
}

/// The value of a binding that went to PostgreSQL as one of its own types.
fn sent_value(kind: &str, value: Option<String>) -> Option<Value> {
    let Some(value) = value else { return kind.ends_with('?').then_some(Null) };
    match kind.trim_end_matches('?') {
        "i" => value.parse().ok().map(Int),
        "b" => value.parse().ok().map(Bool),
        "s" => Some(text(&value)),
        _ => None,
    }
}

/// `$query->bindings` of the query that just ran with this SQL, or of one that is about to.
pub fn list(bindings: &[Binding], ran: Option<&str>) -> Value {
    let one = |index: usize, binding: &Binding| {
        let kind = kind(binding.type_name);
        let sent = || {
            let (is, value) = super::relay::wire::typed(PROCESS.get()?, ran?, index + 1)?;
            // A type of the application's own is what the server gets of it.
            match (kind, value) {
                ("", None) => Some(Null),
                ("", value) => sent_value(is, value),
                (kind, value) => sent_value(kind, value),
            }
        };
        binding.value.as_deref().and_then(|debug| shown_value(kind, debug)).or_else(sent).unwrap_or_else(|| {
            GIVEN.set(true);
            stand_in(kind)
        })
    };
    super::answers::list_of(bindings.iter().enumerate().map(|(index, binding)| one(index, binding)))
}

/// Whether the query compares a column with any of the list that it gets at this place.
fn is_any(ran: &str, place: usize) -> bool {
    let ran: String = ran.chars().filter(|letter| !letter.is_whitespace()).collect::<String>().to_ascii_lowercase();
    [format!("=any(${place})"), format!("=any(${place}::"), format!("=any(cast(${place}as")].iter().any(|form| ran.contains(form))
}

/// `id = ANY($1)` with a list, which Eloquent writes as `id in (?, ?)` with a binding for each: the text of the query
/// that ran, given as Eloquent would write it, and its bindings.
pub fn spread(sql: &str, ran: &str, bindings: &Value) -> (String, Value) {
    let mut all = Vec::new();
    let mut sizes = Vec::new();
    for (index, (_, value)) in array_items(bindings.clone()).into_iter().enumerate() {
        let given = || {
            let (is, items) = super::relay::wire::listed(PROCESS.get()?, ran, index + 1).filter(|(_, items)| !items.is_empty() && is_any(ran, index + 1))?;
            items.into_iter().map(|item| item.map_or(Some(Null), |item| sent_value(is, Some(item)))).collect::<Option<Vec<_>>>()
        };
        let given = given();
        sizes.push(given.as_ref().map(Vec::len));
        all.extend(given.unwrap_or_else(|| vec![value]));
    }
    let values = make_list(all);
    (super::answers::spread_marks(sql, &sizes), values)
}

/// The kind of a stand-in, when the value is one.
fn hidden(value: &Value) -> Option<&str> {
    let Text(bytes) = value else { return None };
    std::str::from_utf8(bytes).ok()?.strip_prefix(HIDDEN)?.strip_suffix('\u{1}')
}

/// Whether a stand-in is in the value, or in a text that was made with one.
pub fn is_in(value: &Value) -> bool {
    GIVEN.get()
        && match value {
            Text(bytes) => bytes.windows(HIDDEN.len()).any(|part| part == HIDDEN.as_bytes()),
            Array(items) => items.iter().any(|(key, item)| is_in(key) || is_in(item)),
            _ => false,
        }
}

/// Whether a stand-in is anywhere but among the bindings of an entry of the query log. A test may keep the log as it is, to
/// count it or to look at its SQL, and only what takes the bindings out of an entry reads one.
pub fn is_out(value: &Value) -> bool {
    let named = |items: &[(Value, Value)], name: &str| items.iter().any(|(key, _)| matches!(key, Text(key) if key == name.as_bytes()));
    GIVEN.get()
        && match value {
            Array(items) if ["query", "bindings", "time"].iter().all(|name| named(items, name)) => {
                items.iter().any(|(key, item)| !matches!(key, Text(key) if key == b"bindings") && is_in(item))
            }
            Array(items) => items.iter().any(|(key, item)| is_in(key) || is_out(item)),
            value => is_in(value),
        }
}

/// For what the test takes out of a value that it kept.
pub fn taken(value: Value) -> Result<Value> {
    if is_out(&value) { Err(needs("the test")) } else { Ok(value) }
}

/// For an assertion about a value that the test kept. How many there are, and that there are some, is known without them.
pub fn asserted(value: &Value, matcher: &str, want: &Value) -> Result<()> {
    let counts = matches!(matcher, "toHaveCount" | "toBeEmpty" | "toBeArray" | "toBeIterable") || matches!((matcher, want), ("toBe" | "toEqual", Array(none)) if none.is_empty());
    let opened = GIVEN.get().then(|| super::data::objects::collection(value)).flatten();
    if !counts && (is_in(opened.as_ref().unwrap_or(value)) || is_in(want)) { Err(needs(matcher)) } else { Ok(()) }
}

pub fn begin() {
    GIVEN.set(false);
    READ.set(false);
    PROCESS.set(None);
}

fn needs(what: &str) -> Box<dyn std::error::Error> {
    format!("needs PHP ({what} reads a binding of a query whose value laravel-rust doesn't tell: the application would bind it with bind_visible())").into()
}

/// For an operator, whose sides are read.
pub fn unread(what: &str, values: &[&Value]) -> Result<()> {
    if values.iter().any(|value| is_in(value)) { Err(needs(what)) } else { Ok(()) }
}

/// For what can't fail: the step does, when it ends.
pub fn looked(value: &Value) {
    if is_in(value) {
        READ.set(true);
    }
}

pub fn ended() -> Result<()> {
    if READ.replace(false) { Err(needs("a condition")) } else { Ok(()) }
}

/// `$query->bindings[0] ?? $other`: one that may be null is, with a text or null in its place, still one of its kind.
pub fn or_else(value: &Value, other: impl FnOnce() -> Result<Value>) -> Result<Option<Value>> {
    if !GIVEN.get() {
        return Ok(None);
    }
    let Some(kind) = hidden(value) else { return Ok(None) };
    if !kind.is_empty() && !kind.ends_with('?') {
        return Ok(Some(value.clone()));
    }
    match (kind, other()?) {
        (_, Null) => Ok(Some(value.clone())),
        ("s?", Text(_)) => Ok(Some(stand_in("s"))),
        _ => Err(needs("??")),
    }
}

/// The functions that ask for the type or only move the values.
pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    if !args.iter().any(is_in) {
        return Ok(None);
    }
    if let ([value], Some(asked)) = (args, name.strip_prefix("is_")) {
        if let Some(kind @ ("s" | "i" | "f" | "b")) = hidden(value) {
            let is = match asked {
                "string" => kind == "s",
                "int" | "integer" | "long" => kind == "i",
                "float" | "double" => kind == "f",
                "bool" => kind == "b",
                "scalar" => true,
                "null" | "array" | "object" | "iterable" | "callable" if asked != "callable" || kind != "s" => false,
                _ => return Err(needs(name)),
            };
            return Ok(Some(Bool(is)));
        }
    }
    let moves = matches!(name, "count" | "sizeof" | "is_array" | "array_values" | "array_merge" | "array_slice" | "array_reverse" | "array_map" | "array_filter" | "array_column" | "collect");
    if moves && args.iter().all(|value| hidden(value).is_none()) { Ok(None) } else { Err(needs(&format!("{name}()"))) }
}

/// The methods of a collection that move its items or give them to a function.
pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<()> {
    if !is_in(target) && !args.iter().any(is_in) {
        return Ok(());
    }
    let moves = matches!(name, "count" | "all" | "values" | "push" | "add" | "isEmpty" | "isNotEmpty" | "pluck")
        || matches!((name, args), ("map" | "each" | "filter" | "reject" | "contains" | "every" | "first" | "last", [Callback(_)]) | ("first" | "last", []));
    if moves && hidden(target).is_none() { Ok(()) } else { Err(needs(&format!("->{name}()"))) }
}

/// A static method of the project that narrows a value, as `Payload::string($value)`: what it does with any value of the
/// type is known when it gives back each of these, or the same thing for all.
pub fn narrowed(name: &str, args: &[Value], call: &dyn Fn(Vec<Value>) -> Result<Value>) -> Result<Option<Value>> {
    if !args.iter().any(is_in) {
        return Ok(None);
    }
    let ([value], Some(kind)) = (args, args.first().and_then(hidden)) else { return Err(needs(name)) };
    let texts = [text(""), text(" "), text("0"), text("a B-1"), text("é\n")];
    let others: Vec<Value> = match kind.trim_end_matches('?') {
        "s" => Vec::new(),
        "i" => vec![Int(0), Int(1), Int(-1), Int(i64::MAX)],
        "f" => vec![Float(0.0), Float(-1.5), Float(1e300)],
        "b" => vec![Bool(false), Bool(true)],
        _ => vec![Int(0), Int(1), Float(-1.5), Bool(false), Bool(true), Array(Vec::new()), list![Int(1)]],
    };
    let may_be_null = kind.is_empty() || kind.ends_with('?');
    let others: Vec<Value> = others.into_iter().chain(may_be_null.then_some(Null)).collect();
    let given = |samples: &[Value]| samples.iter().map(|sample| call(vec![sample.clone()])).collect::<Result<Vec<_>>>();
    let of_others = given(&others)?;
    let of_texts = if matches!(kind, "" | "s" | "s?") { given(&texts)? } else { Vec::new() };
    let mut all = of_texts.iter().chain(&of_others);
    let first = all.next().ok_or("a sample")?;
    if all.all(|one| one == first) {
        return Ok(Some(first.clone()));
    }
    // What isn't a text gives null.
    if of_texts == texts && of_others.iter().all(|one| *one == Null) {
        return Ok(Some(if of_others.is_empty() { value.clone() } else { stand_in("s?") }));
    }
    if of_others == others && (of_texts.is_empty() || of_texts == texts) { Ok(Some(value.clone())) } else { Err(needs(name)) }
}
