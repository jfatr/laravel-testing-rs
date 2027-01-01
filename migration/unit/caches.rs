// The values that a test keeps in the store of the application in Rust, or reads from it. They are JSON there, which has
// what PHP's arrays and scalars say; what JSON can't tell needs PHP. Compiled inside backend.rs.

use serde::ser::{Error as _, SerializeMap as _};

use super::*;

/// Laravel's forever, in a store where every value has its time: no test travels so far.
const FOREVER: i64 = 100 * 365 * 86_400;

struct Kept(Value);

impl serde::Serialize for Kept {
    fn serialize<S: serde::Serializer>(&self, out: S) -> std::result::Result<S::Ok, S::Error> {
        match &self.0 {
            Null => out.serialize_unit(),
            Bool(value) => out.serialize_bool(*value),
            Int(value) => out.serialize_i64(*value),
            Float(value) => out.serialize_f64(*value),
            Text(bytes) => out.serialize_str(std::str::from_utf8(bytes).map_err(S::Error::custom)?),
            Array(items) if items.iter().enumerate().all(|(at, (key, _))| *key == Int(at as i64)) => out.collect_seq(items.iter().map(|(_, item)| Kept(item.clone()))),
            Array(items) => {
                let mut map = out.serialize_map(Some(items.len()))?;
                for (key, item) in items {
                    map.serialize_entry(&string(key).map_err(S::Error::custom)?, &Kept(item.clone()))?;
                }
                map.end()
            }
            other => Err(S::Error::custom(shown(other))),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Kept {
    fn deserialize<D: serde::Deserializer<'de>>(given: D) -> std::result::Result<Self, D::Error> {
        struct Seen;
        impl<'de> serde::de::Visitor<'de> for Seen {
            type Value = Kept;
            fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
                out.write_str("JSON")
            }
            fn visit_unit<E>(self) -> std::result::Result<Kept, E> {
                Ok(Kept(Null))
            }
            fn visit_bool<E>(self, value: bool) -> std::result::Result<Kept, E> {
                Ok(Kept(Bool(value)))
            }
            fn visit_i64<E>(self, value: i64) -> std::result::Result<Kept, E> {
                Ok(Kept(Int(value)))
            }
            fn visit_u64<E>(self, value: u64) -> std::result::Result<Kept, E> {
                Ok(Kept(i64::try_from(value).map_or(Float(value as f64), Int)))
            }
            fn visit_f64<E>(self, value: f64) -> std::result::Result<Kept, E> {
                Ok(Kept(Float(value)))
            }
            fn visit_str<E>(self, value: &str) -> std::result::Result<Kept, E> {
                Ok(Kept(text(value)))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut items: A) -> std::result::Result<Kept, A::Error> {
                let mut found = Vec::new();
                while let Some(Kept(item)) = items.next_element()? {
                    found.push(item);
                }
                Ok(Kept(super::steps::list_of(found)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut items: A) -> std::result::Result<Kept, A::Error> {
                let mut found = Vec::new();
                while let Some((key, Kept(item))) = items.next_entry::<String, Kept>()? {
                    found.push((super::key_of(&key), item));
                }
                Ok(Kept(Array(found)))
            }
        }
        given.deserialize_any(Seen)
    }
}

thread_local! {
    /// What the test has for the value that the method in turn got, or why that isn't known.
    static SAID: std::cell::RefCell<Option<std::result::Result<Value, String>>> = const { std::cell::RefCell::new(None) };
    /// What the test wrote, by its key: the text in the store, and the value with its collections and its cases.
    static WRITTEN: std::cell::RefCell<std::collections::HashMap<String, (String, Value)>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub fn says(said: Option<std::result::Result<Value, String>>) {
    SAID.set(said);
}

/// The JSON of a value that the test writes, and not as the application would write it: with a space after the bracket, or
/// with its first letter escaped. What comes back with the same text is the test's own, and no one wrote over it. The
/// other values have nowhere to keep that.
fn marked(value: &Value) -> Result<String> {
    let json = |value: &Value| serde_json::to_string(&Kept(value.clone()));
    Ok(match value {
        Text(bytes) => match std::str::from_utf8(bytes)?.chars().next() {
            Some(first) => {
                let units: String = first.encode_utf16(&mut [0; 2]).iter().map(|unit| format!("\\u{unit:04x}")).collect();
                format!("\"{units}{}", &json(&Text(bytes[first.len_utf8()..].to_vec()))?[1..])
            }
            None => json(value)?,
        },
        Array(_) => {
            let json = json(value)?;
            format!("{} {}", &json[..1], &json[1..])
        }
        value => json(value)?,
    })
}

/// Whether JSON gives the value back as it was. A null is no value for PHP, which the store in Rust would have.
fn is_plain(value: &Value) -> bool {
    match value {
        Bool(_) | Int(_) => true,
        // JSON has no such number, and PHP's text may not be UTF-8.
        Float(number) => number.is_finite(),
        Text(bytes) => std::str::from_utf8(bytes).is_ok(),
        Array(items) => items.iter().all(|(_, item)| *item == Null || is_plain(item)),
        _ => false,
    }
}

/// The text that the store keeps of a value that the test has.
fn plain(name: &str, value: &Value) -> Result<String> {
    let open = super::data::objects::opened(value);
    // Only a text and an array have a mark.
    let is_lost = !matches!(open, Array(_)) && open != *value && !matches!(&open, Text(text) if !text.is_empty());
    if !is_plain(&open) || is_lost || super::data::objects::has_date(value) {
        return Err(format!("needs PHP (Cache::{name}() of {})", shown(value)).into());
    }
    marked(&open)
}

/// What the test has for the value that a method got.
fn said(value: &Value) -> Result<Value> {
    match SAID.take() {
        Some(said) => said.map_err(Into::into),
        None => super::data::objects::as_test_has(&super::Expr::Skipped, value),
    }
}

/// The seconds of a time to live: a number of them, or the date when it ends.
fn seconds(name: &str, ttl: Option<&Value>) -> Result<i64> {
    match ttl {
        None | Some(Null) => Ok(FOREVER),
        Some(Int(seconds)) => Ok((*seconds).clamp(0, FOREVER)),
        Some(date @ Text(_)) => {
            let Int(end) = super::rust_backend::call_method(date, "getTimestamp", Vec::new())? else { return Err("a time to live".into()) };
            let Int(now) = super::rust_backend::call_method(&text(&now()), "getTimestamp", Vec::new())? else { return Err("the clock".into()) };
            Ok((end - now).clamp(0, FOREVER))
        }
        Some(other) => Err(format!("needs PHP (Cache::{name}() for {})", shown(other)).into()),
    }
}

fn of_store<T>(name: &str, answer: impl Future<Output = laravel::Result<T>>) -> Result<T> {
    app()?;
    wait(answer).map_err(|error| format!("Cache::{name}(): {error:#}").into())
}

fn span(seconds: i64) -> laravel::time::SignedDuration {
    laravel::time::SignedDuration::from_secs(seconds)
}

/// What a function gives in the place of a value that the store lacks.
fn of_function(made: &Value) -> Result<Value> {
    let value = invoke(made, Vec::new())?;
    let value = super::data::objects::given_by_function(made, &value)?;
    super::data::objects::read_as(&value);
    Ok(super::data::objects::opened(&value))
}

fn given(default: Option<&Value>) -> Result<Value> {
    match default {
        Some(made @ Callback(_)) => of_function(made),
        Some(default) => {
            super::data::objects::read_as(&said(default)?);
            Ok(default.clone())
        }
        None => Ok(Null),
    }
}

/// `Cache::get($key, $default)`, and `pull()`, which takes it out.
pub fn get(name: &str, key: &Value, default: Option<&Value>) -> Result<Value> {
    if !matches!(key, Text(_) | Int(_)) {
        return Err(format!("needs PHP (Cache::{name}() of {})", shown(key)).into());
    }
    let key = string(key)?;
    let found: Option<Box<serde_json::value::RawValue>> = of_store(name, laravel::cache::get(&key))?;
    if name == "pull" {
        of_store(name, laravel::cache::forget(&key))?;
    }
    let Some(found) = found.filter(|found| found.get() != "null") else { return given(default) };
    let Kept(value) = serde_json::from_str(found.get())?;
    SAID.take();
    let own = WRITTEN.with_borrow(|written| written.get(&key).filter(|(text, _)| text == found.get()).map(|(_, value)| value.clone()));
    match own.filter(|_| matches!(value, Array(_) | Text(_))) {
        Some(own) => super::data::objects::read_as(&super::data::objects::copied(&own)),
        None => super::data::objects::read_of_application(&value),
    }
    Ok(value)
}

pub fn put(name: &str, key: &Value, value: &Value, ttl: Option<&Value>) -> Result<Value> {
    let value = said(value)?;
    keep(name, key, &value, ttl)
}

/// Writes a value as the test has it.
fn keep(name: &str, key: &Value, value: &Value, ttl: Option<&Value>) -> Result<Value> {
    if !matches!(key, Text(_) | Int(_)) {
        return Err(format!("needs PHP (Cache::{name}() of {})", shown(key)).into());
    }
    let (key, kept, seconds) = (string(key)?, plain(name, value)?, seconds(name, ttl)?);
    let raw = serde_json::value::RawValue::from_string(kept.clone())?;
    if name == "add" {
        if seconds == 0 || !of_store(name, laravel::cache::add(&key, raw, span(seconds)))? {
            return Ok(Bool(false));
        }
    } else if seconds == 0 {
        // Laravel only forgets it, and says whether it was there.
        return of_store(name, laravel::cache::forget(&key)).map(Bool);
    } else {
        of_store(name, laravel::cache::put(&key, raw, span(seconds)))?;
    }
    WRITTEN.with_borrow_mut(|written| written.insert(key, (kept, super::data::objects::copied(value))));
    Ok(Bool(true))
}

/// `Cache::remember($key, $ttl, $callback)`: PHP keeps nothing when the callback gives null.
pub fn remember(key: &Value, ttl: Option<&Value>, made: &Value) -> Result<Value> {
    let held = get("remember", key, None)?;
    if held != Null {
        return Ok(held);
    }
    let value = super::data::objects::given_by_function(made, &invoke(made, Vec::new())?)?;
    if value != Null {
        keep("remember", key, &value, ttl)?;
    }
    super::data::objects::read_as(&value);
    Ok(super::data::objects::opened(&value))
}
