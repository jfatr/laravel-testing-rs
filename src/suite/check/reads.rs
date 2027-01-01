//! The parser of the evaluator, taken from migration/unit by build.rs: PHP is read here as it is when the cases run.
#![allow(dead_code, unused_imports, unused_parens, clippy::all)]
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/php.rs"));

use Value::*;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

static CONSTANTS: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();

/// The constants that PHP said for the tests, each with its value as JSON.
pub fn set_constants(found: Vec<(String, String)>) {
    let kept = found
        .into_iter()
        .map(|(name, value)| (&*name.leak(), &*value.leak()))
        .collect();
    let _ = CONSTANTS.set(kept);
}

fn php_constants() -> &'static [(&'static str, &'static str)] {
    CONSTANTS.get().map_or(&[], Vec::as_slice)
}

fn parse_json(body: &[u8]) -> Option<Value> {
    fn value(from: serde_json::Value) -> Value {
        match from {
            serde_json::Value::Null => Null,
            serde_json::Value::Bool(b) => Bool(b),
            serde_json::Value::Number(n) => n
                .as_i64()
                .map_or_else(|| Float(n.as_f64().unwrap_or(f64::NAN)), Int),
            serde_json::Value::String(s) => Text(s.into_bytes()),
            serde_json::Value::Array(items) => Array(
                items
                    .into_iter()
                    .enumerate()
                    .map(|(at, item)| (Int(at as i64), value(item)))
                    .collect(),
            ),
            serde_json::Value::Object(items) => Array(
                items
                    .into_iter()
                    .map(|(key, item)| (text(&key), value(item)))
                    .collect(),
            ),
        }
    }
    serde_json::from_slice(body).ok().map(value)
}
