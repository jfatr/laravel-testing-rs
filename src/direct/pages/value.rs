//! The values of JavaScript that `page.cjs` has in its hands: what a script of the test gives, with the types
//! that JSON lacks, and what PHP sends. A check compares both as PHP's `===`, so a date is not the text it is
//! written as, and `undefined` is not `null`.
use base64::Engine as _;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Js {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Big(String),
    List(Vec<Js>),
    Map(Vec<(String, Js)>),
    /// A date or a URL: an object without names of its own, that JSON writes as this text.
    Written(String),
    /// An object inside itself.
    Cycle,
}

use Js::{Big, Bool, Cycle, List, Map, Null, Number, Text, Undefined, Written};

const CYCLE: &str = "Converting circular structure to JSON";

impl Js {
    /// Reads the form of `wire.js`, in the engine.
    pub(super) fn from_wire(wire: &Value) -> Self {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        match wire {
            Value::Bool(value) => Bool(*value),
            Value::Number(value) => Number(value.as_f64().unwrap_or(f64::NAN)),
            Value::String(value) => Text(value.clone()),
            Value::Object(value) => {
                let Some((kind, value)) = value.iter().next() else {
                    return Undefined;
                };
                let items = || value.as_array().into_iter().flatten();
                match kind.as_str() {
                    "v" => match value.as_str() {
                        Some("null") => Null,
                        Some("NaN") => Number(f64::NAN),
                        Some("Infinity") => Number(f64::INFINITY),
                        Some("-Infinity") => Number(f64::NEG_INFINITY),
                        Some("-0") => Number(-0.0),
                        _ => Undefined,
                    },
                    "bi" => Big(text(value)),
                    // Playwright makes a date of `null` the first one.
                    "d" if value.is_null() => Written("1970-01-01T00:00:00.000Z".into()),
                    "d" | "u" => Written(text(value)),
                    // Its name is the only one that Playwright writes into a new error.
                    "e" => Map(vec![("name".into(), Self::from_wire(&value["n"]))]),
                    "a" => List(items().map(Self::from_wire).collect()),
                    "ta" => Map((numbers(&value["b"], &value["k"]).into_iter().enumerate())
                        .map(|(at, item)| (at.to_string(), item))
                        .collect()),
                    "o" => Map(items()
                        .map(|field| (text(&field["k"]), Self::from_wire(&field["v"])))
                        .filter(|(name, _)| name != "__proto__")
                        .collect()),
                    "c" => Cycle,
                    _ => Map(Vec::new()),
                }
            }
            _ => Undefined,
        }
    }

    /// `JSON.stringify()`, or `None` for `undefined`.
    pub(super) fn json(&self) -> Result<Option<String>, String> {
        Ok(Some(match self {
            Undefined => return Ok(None),
            Null => "null".into(),
            Bool(value) => value.to_string(),
            Number(value) if value.is_finite() => number(*value),
            Number(_) => "null".into(),
            Text(value) | Written(value) => quoted(value),
            Big(_) => return Err("Do not know how to serialize a BigInt".into()),
            Cycle => return Err(CYCLE.into()),
            List(items) => {
                let items: Vec<String> = (items.iter())
                    .map(|item| Ok(item.json()?.unwrap_or_else(|| "null".into())))
                    .collect::<Result<_, String>>()?;
                format!("[{}]", items.join(","))
            }
            Map(fields) => {
                let mut written = Vec::with_capacity(fields.len());
                for (name, value) in fields {
                    if let Some(value) = value.json()? {
                        written.push(format!("{}:{value}", quoted(name)));
                    }
                }
                format!("{{{}}}", written.join(","))
            }
        }))
    }

    /// `String()`.
    pub(super) fn string(&self) -> String {
        match self {
            Undefined => "undefined".into(),
            Null => "null".into(),
            Bool(value) => value.to_string(),
            Number(value) => number(*value),
            Text(value) | Big(value) | Written(value) => value.clone(),
            List(items) => (items.iter())
                .map(|item| match item {
                    Undefined | Null => String::new(),
                    item => item.string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            Map(_) | Cycle => "[object Object]".into(),
        }
    }

    /// The names and values of an object, or `None` for anything else.
    fn entries(&self) -> Option<Vec<(String, &Self)>> {
        match self {
            List(items) => Some(
                (items.iter().enumerate())
                    .map(|(at, item)| (at.to_string(), item))
                    .collect(),
            ),
            Map(fields) => Some(
                (fields.iter())
                    .map(|(name, value)| (name.clone(), value))
                    .collect(),
            ),
            Written(_) => Some(Vec::new()),
            _ => None,
        }
    }

    /// `same()` of `page.cjs`: PHP's `===`, where a list and an object are both arrays in the order of their
    /// names.
    pub(super) fn is_same(&self, other: &Self) -> Result<bool, String> {
        if matches!(self, Cycle) {
            return Err(CYCLE.into());
        }
        let (Some(left), Some(right)) = (self.entries(), other.entries()) else {
            // Rust's own: a NaN is no number, and both zeros are one.
            return Ok(!matches!(self, List(_) | Map(_) | Written(_)) && self == other);
        };
        if left.len() != right.len() {
            return Ok(false);
        }
        for ((name, value), (known, expected)) in left.into_iter().zip(right) {
            if name != known || !value.is_same(expected)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `value ?? other`.
    pub(super) fn or<'a>(&'a self, other: &'a Self) -> &'a Self {
        if self.is_missing() { other } else { self }
    }

    pub(super) const fn is_missing(&self) -> bool {
        matches!(self, Undefined | Null)
    }

    pub(super) fn is_true(&self) -> bool {
        match self {
            Undefined | Null => false,
            Bool(value) => *value,
            Number(value) => *value != 0.0 && !value.is_nan(),
            Text(value) => !value.is_empty(),
            Big(value) => value != "0",
            _ => true,
        }
    }

    /// `Number()`, of what a test gives as a number.
    pub(super) fn number(&self) -> f64 {
        match self {
            Null => 0.0,
            Bool(value) => f64::from(u8::from(*value)),
            Number(value) => *value,
            Text(value) if value.trim().is_empty() => 0.0,
            Text(value) => value.trim().parse().unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    }

    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Text(value) => Some(value),
            _ => None,
        }
    }

    /// The items of a list, and none of anything else.
    pub(super) fn list(&self) -> &[Self] {
        match self {
            List(items) => items,
            _ => &[],
        }
    }

    /// `[value].flat()`.
    pub(super) fn items(&self) -> &[Self] {
        match self {
            List(items) => items,
            one => std::slice::from_ref(one),
        }
    }
}

/// The numbers of a typed array, from its bytes in base 64 and the name that Playwright gives to its kind.
fn numbers(bytes: &Value, kind: &Value) -> Vec<Js> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(bytes.as_str().unwrap_or_default())
        .unwrap_or_default();
    // In the order of bytes of every machine that Chrome runs on.
    macro_rules! read {
        ($type:ty, $make:expr) => {
            bytes
                .chunks_exact(size_of::<$type>())
                .filter_map(|bytes| Some($make(<$type>::from_le_bytes(bytes.try_into().ok()?))))
                .collect()
        };
    }
    match kind.as_str() {
        Some("i8") => read!(i8, |one| Number(f64::from(one))),
        Some("i16") => read!(i16, |one| Number(f64::from(one))),
        Some("ui16") => read!(u16, |one| Number(f64::from(one))),
        Some("i32") => read!(i32, |one| Number(f64::from(one))),
        Some("ui32") => read!(u32, |one| Number(f64::from(one))),
        Some("f32") => read!(f32, |one| Number(f64::from(one))),
        Some("f64") => read!(f64, Number),
        Some("bi64") => read!(i64, |one: i64| Big(one.to_string())),
        Some("bui64") => read!(u64, |one: u64| Big(one.to_string())),
        _ => read!(u8, |one| Number(f64::from(one))),
    }
}

/// A number as JavaScript writes it.
fn number(value: f64) -> String {
    let size = value.abs();
    if value.is_nan() {
        "NaN".into()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else if value == 0.0 {
        "0".into()
    } else if (1e-6..1e21).contains(&size) {
        value.to_string()
    } else {
        let written = format!("{value:e}");
        if size < 1.0 {
            written
        } else {
            written.replace('e', "e+")
        }
    }
}

/// A text as JSON, which both languages write alike.
pub(super) fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

impl<'de> Deserialize<'de> for Js {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct Read;
        impl<'de> Visitor<'de> for Read {
            type Value = Js;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<Js, E> {
                Ok(Null)
            }
            fn visit_bool<E>(self, value: bool) -> Result<Js, E> {
                Ok(Bool(value))
            }
            fn visit_i64<E>(self, value: i64) -> Result<Js, E> {
                Ok(Number(value as f64))
            }
            fn visit_u64<E>(self, value: u64) -> Result<Js, E> {
                Ok(Number(value as f64))
            }
            fn visit_f64<E>(self, value: f64) -> Result<Js, E> {
                Ok(Number(value))
            }
            fn visit_str<E>(self, value: &str) -> Result<Js, E> {
                Ok(Text(value.to_owned()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> Result<Js, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = input.next_element()? {
                    items.push(item);
                }
                Ok(List(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Js, A::Error> {
                let mut fields: Vec<(String, Js)> = Vec::new();
                while let Some(field) = input.next_entry()? {
                    fields.push(field);
                }
                // An object gives its numbers first, in their order.
                fields.sort_by_key(|(name, _)| {
                    let number = name.parse::<u32>().ok();
                    number
                        .filter(|number| number.to_string() == *name && *number < u32::MAX)
                        .map_or(u64::MAX, u64::from)
                });
                Ok(Map(fields))
            }
        }
        input.deserialize_any(Read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn php(text: &str) -> Js {
        serde_json::from_str(text).unwrap()
    }

    fn wire(text: &str) -> Js {
        Js::from_wire(&serde_json::from_str(text).unwrap())
    }

    #[test]
    fn a_value_is_the_same_only_with_its_type() {
        let same = |given: &str, expected: &str| wire(given).is_same(&php(expected)).unwrap();
        assert!(same("2", "2"));
        assert!(same("2", "2.0"));
        assert!(!same("2", "\"2\""));
        assert!(same(r#"{"v":"null"}"#, "null"));
        assert!(!same(r#"{"v":"undefined"}"#, "null"));
        assert!(!same(r#"{"v":"NaN"}"#, "null"));
        assert!(same(r#"{"v":"-0"}"#, "0"));
        assert!(!same(r#"{"bi":"1"}"#, "1"));
        let date = r#"{"d":"1970-01-01T00:00:00.000Z"}"#;
        assert!(!same(date, r#""1970-01-01T00:00:00.000Z""#));
        assert!(same(date, "[]"));
        let object = r#"{"o":[{"k":"b","v":1},{"k":"a","v":{"a":[true]}}]}"#;
        assert!(same(object, r#"{"b":1,"a":[true]}"#));
        assert!(!same(object, r#"{"a":[true],"b":1}"#));
        assert!(!same(
            r#"{"o":[{"k":"a","v":{"v":"undefined"}}]}"#,
            r#"{"a":null}"#
        ));
        assert!(same(r#"{"a":[1,2]}"#, r#"{"1":2,"0":1}"#));
        assert!(
            wire(r#"{"o":[{"k":"a","v":{"c":true}}]}"#)
                .is_same(&php(r#"{"a":1}"#))
                .is_err()
        );
    }

    #[test]
    fn a_value_is_written_as_javascript_does() {
        let json = |text: &str| wire(text).json();
        assert_eq!(json(r#"{"v":"undefined"}"#), Ok(None));
        let object = r#"{"o":[{"k":"z","v":1.0},{"k":"u","v":{"v":"undefined"}},{"k":"a","v":{"a":[{"v":"undefined"},{"v":"NaN"},1e21]}}]}"#;
        assert_eq!(
            json(object),
            Ok(Some(r#"{"z":1,"a":[null,null,1e+21]}"#.into()))
        );
        assert_eq!(
            json(r#"{"e":{"n":"TypeError","m":"x"}}"#),
            Ok(Some(r#"{"name":"TypeError"}"#.into()))
        );
        assert!(json(r#"{"bi":"1"}"#).is_err());
        let array =
            |bytes: &str, kind: &str| json(&format!(r#"{{"ta":{{"b":"{bytes}","k":"{kind}"}}}}"#));
        assert_eq!(array("Af8=", "ui8"), Ok(Some(r#"{"0":1,"1":255}"#.into())));
        assert_eq!(array("/v8=", "i16"), Ok(Some(r#"{"0":-2}"#.into())));
        assert_eq!(array("AADAPw==", "f32"), Ok(Some(r#"{"0":1.5}"#.into())));
        assert_eq!(array("", "f64"), Ok(Some("{}".into())));
        assert!(array("AQAAAAAAAAA=", "bi64").is_err());
        assert_eq!(json(r#"{"ab":{"b":"AQ=="}}"#), Ok(Some("{}".into())));
        assert_eq!(json(r#"{"r":{"p":"a","f":"g"}}"#), Ok(Some("{}".into())));
        assert_eq!(php("[1,null,[2.5,true]]").string(), "1,,2.5,true");
        assert_eq!(php("1e-7").string(), "1e-7");
        assert_eq!(php("1e21").string(), "1e+21");
    }
}
