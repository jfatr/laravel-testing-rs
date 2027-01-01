// Whether a value follows a JSON schema, as the validator of Opis that the application uses says it. Only the answer: the
// list of errors needs PHP, and so does a schema with a keyword that isn't here or that Opis would refuse. Compiled inside
// backend.rs, with the application's data or without it. And the types that Laravel describes such a schema with.

use super::answers::{list_of, property};
use super::*;

const VALIDATOR: &str = "Opis\\JsonSchema\\Validator";
const PARSER: &str = "Opis\\JsonSchema\\Parsers\\SchemaParser";
const RESULT: &str = "Opis\\JsonSchema\\ValidationResult";
const HELPER: &str = "Opis\\JsonSchema\\Helper";
const SCHEMAS: &str = "Illuminate\\JsonSchema\\JsonSchemaTypeFactory";
const SCHEMA_TYPES: &str = "Illuminate\\JsonSchema\\Types\\";

/// What a schema says beside the keywords that `Schema::takes()` reads.
const IGNORED: [&str; 7] = ["title", "description", "examples", "$comment", "$defs", "definitions", "$schema"];
const UNREAD: [&str; 15] = [
    "additionalItems", "contains", "contentEncoding", "contentMediaType", "contentSchema", "dependencies", "dependentRequired", "dependentSchemas", "maxContains", "minContains", "patternProperties",
    "prefixItems", "propertyNames", "unevaluatedItems", "unevaluatedProperties",
];
const UNREAD_FORMATS: [&str; 12] =
    ["duration", "uri", "uri-reference", "uri-template", "regex", "hostname", "json-pointer", "relative-json-pointer", "idn-hostname", "idn-email", "iri", "iri-reference"];

fn is(class: &str, of: &str) -> bool {
    class.trim_start_matches('\\') == of
}

pub(super) fn construct(class: &str, args: &[Value]) -> Option<Value> {
    Some(match (class.trim_start_matches('\\'), args) {
        (VALIDATOR, []) => {
            // The same object each time, which keeps the options that the test gives it.
            let parser = object(PARSER, vec![("defaults".into(), Bool(true))]);
            object(VALIDATOR, vec![("parser".into(), parser)])
        }
        // What a tool describes its input with.
        (SCHEMAS, []) => object(SCHEMAS, Vec::new()),
        _ => return None,
    })
}

pub(super) fn static_call_of(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    match (name, args) {
        ("toJSON", [value]) if is(class, HELPER) => as_json(value).map(Some),
        _ => Ok(None),
    }
}

/// `Helper::toJSON()`: an array is a list when its keys are 0, 1, 2…, and an object when they aren't.
fn as_json(value: &Value) -> Result<Value> {
    Ok(match value {
        Null | Bool(_) | Int(_) | Float(_) | Text(_) => value.clone(),
        Array(items) => {
            let list = items.iter().enumerate().all(|(at, (key, _))| *key == Int(at as i64));
            let items = items.iter().map(|(key, item)| Ok((key.clone(), as_json(item)?))).collect::<Result<Vec<_>>>()?;
            if list { Array(items) } else { object("stdClass", items.into_iter().map(|(key, item)| Ok((string(&key)?, item))).collect::<Result<_>>()?) }
        }
        _ => match plain_object(value) {
            Some((class, properties)) if class == "stdClass" => {
                let items = properties.into_iter().map(|(name, item)| Ok((name, as_json(&item)?))).collect::<Result<Vec<_>>>()?;
                // The names 0, 1, 2… are those of a list for it here too.
                if !items.is_empty() && items.iter().enumerate().all(|(at, (name, _))| *name == at.to_string()) {
                    list_of(items.into_iter().map(|(_, item)| item))
                } else {
                    object("stdClass", items)
                }
            }
            _ => return Err(format!("needs PHP (Helper::toJSON() of {})", shown(value)).into()),
        },
    })
}

/// The types of a JSON schema, `$schema->string()->description('...')->required()`, and their `toArray()`.
fn schema_method(target: &Value, class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    let set = |name: &str, value: Value| {
        super::set_property(target, name, value);
        target.clone()
    };
    // `false` takes back what the type said.
    let said = |args: &[Value]| if let [Bool(false)] = args { Null } else { Bool(true) };
    if class == SCHEMAS {
        let kind = match (name, args) {
            ("string", []) => "String",
            ("integer", []) => "Integer",
            ("number", []) => "Number",
            ("boolean", []) => "Boolean",
            ("array", []) => "Array",
            ("object", [] | [Array(_)]) => "Object",
            _ => return Ok(None),
        };
        // What `instanceof` asks them besides their own class.
        let mut inside = vec![("extends".into(), list!["Illuminate\\JsonSchema\\Types\\Type", "Illuminate\\JsonSchema\\JsonSchema", "Stringable"])];
        if kind == "Object" {
            inside.push(("properties".into(), args.first().cloned().unwrap_or_else(|| list![])));
        }
        return Ok(Some(object(&format!("{SCHEMA_TYPES}{kind}Type"), inside)));
    }
    let Some(kind) = class.strip_prefix(SCHEMA_TYPES).and_then(|kind| kind.strip_suffix("Type")) else { return Ok(None) };
    Ok(Some(match (kind, name, args) {
        (_, "required" | "nullable", [] | [Bool(_)]) => set(name, said(args)),
        (_, "title" | "description", [Text(_)]) => set(name, args[0].clone()),
        // PHP makes another one of the type of it, or refuses it.
        ("String", "default", [Text(_)]) | ("Integer", "default", [Int(_)]) | ("Number", "default", [Int(_) | Float(_)]) | ("Boolean", "default", [Bool(_)]) | ("Array" | "Object", "default", [Array(_)]) => set(name, args[0].clone()),
        (_, "enum", [Array(values)]) => set(name, list_of(values.iter().map(|(_, value)| value.clone()))),
        ("String", "pattern" | "format", [Text(_)]) => set(name, args[0].clone()),
        ("String", "min" | "max", [Int(_)]) => set(&format!("{name}Length"), args[0].clone()),
        ("Array", "min" | "max", [Int(_)]) => set(&format!("{name}Items"), args[0].clone()),
        ("Integer" | "Number", "min" | "max", [Int(_)]) | ("Number", "min" | "max", [Float(_)]) => set(&format!("{name}imum"), args[0].clone()),
        ("Integer" | "Number", "multipleOf", [Int(_)]) | ("Number", "multipleOf", [Float(_)]) => set(name, args[0].clone()),
        ("Array", "items", [of]) => set(name, of.clone()),
        ("Array", "unique", [] | [Bool(_)]) => set("uniqueItems", said(args)),
        ("Object", "withoutAdditionalProperties", []) => set("additionalProperties", Bool(false)),
        (_, "toArray", []) => {
            // In the order of Laravel: what any type may say, and then what this one may.
            let own: &[&str] = match kind {
                "String" => &["minLength", "maxLength", "pattern", "format"],
                "Array" => &["minItems", "maxItems", "items", "uniqueItems"],
                "Integer" | "Number" => &["minimum", "maximum", "multipleOf"],
                "Object" => &["additionalProperties", "properties"],
                _ => &[],
            };
            let written = |of: &Value| -> Result<Value> {
                let (class, properties) = plain_object(of).ok_or("needs PHP (a JSON schema whose part is no type of it)")?;
                schema_method(of, &class, &properties, "toArray", &[])?.ok_or_else(|| "needs PHP (a JSON schema whose part is no type of it)".into())
            };
            let mut items: Vec<(Value, Value)> = Vec::new();
            let mut required = Vec::new();
            for name in ["title", "description", "default", "enum"].iter().chain(own) {
                let value = property(properties, name);
                let value = match (*name, value) {
                    (_, Null) => continue,
                    ("items", of) => written(of)?,
                    ("properties", Array(parts)) if parts.is_empty() => continue,
                    ("properties", Array(parts)) => {
                        let mut inside = Vec::new();
                        for (key, part) in parts {
                            if plain_object(part).is_some_and(|(_, said)| *property(&said, "required") == Bool(true)) {
                                required.push(text(&string(key)?));
                            }
                            inside.push((key.clone(), written(part)?));
                        }
                        Array(inside)
                    }
                    (_, value) => value.clone(),
                };
                items.push((text(name), value));
            }
            let kind = text(&kind.to_lowercase());
            let is_nullable = *property(properties, "nullable") == Bool(true);
            items.push((text("type"), if is_nullable { list![kind, text("null")] } else { kind }));
            if !required.is_empty() {
                items.push((text("required"), list_of(required)));
            }
            Array(items)
        }
        _ => return Ok(None),
    }))
}

pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    if let Some(value) = schema_method(target, &class, &properties, name, args)? {
        return Ok(Some(value));
    }
    Ok(Some(match (class.as_str(), name, args) {
        (VALIDATOR, "parser", []) => property(&properties, "parser").clone(),
        (PARSER, "setOption", [Text(option), value @ Bool(_)]) if option.as_slice() == b"allowDefaults" => {
            set_property(target, "defaults", value.clone());
            target.clone()
        }
        (VALIDATOR, "validate", [value, schema]) => {
            let (_, options) = plain_object(property(&properties, "parser")).ok_or("a validator without its parser")?;
            let schema = Schema { root: schema, defaults: *property(&options, "defaults") != Bool(false) };
            let (is_object, is_bool) = (plain_object(schema.root).is_some_and(|(class, _)| class == "stdClass"), matches!(schema.root, Bool(_)));
            if !is_object && !is_bool {
                return Err("needs PHP (->validate() with a schema that isn't an object)".into());
            }
            object(RESULT, vec![("valid".into(), Bool(schema.takes(value, schema.root, 0)?))])
        }
        (RESULT, "isValid", []) => property(&properties, "valid").clone(),
        (RESULT, "hasError", []) => Bool(*property(&properties, "valid") == Bool(false)),
        (VALIDATOR | PARSER | RESULT, ..) => return Err(format!("needs PHP (->{name}() of {class})").into()),
        _ => return Ok(None),
    }))
}

struct Schema<'a> {
    root: &'a Value,
    /// Whether Opis writes the values that a schema has by default.
    defaults: bool,
}

/// What the methods below say of a keyword that Opis would refuse, or that they don't read.
fn unread(keyword: &str) -> Box<dyn std::error::Error> {
    format!("needs PHP (the keyword {keyword} of a JSON schema)").into()
}

fn properties_of(value: &Value) -> Option<Vec<(String, Value)>> {
    plain_object(value).filter(|(class, _)| class == "stdClass").map(|(_, properties)| properties)
}

/// Whether it may be a schema: Opis looks at each part as it reads the keyword, whether the value has use for it or not.
fn is_schema(value: &Value) -> bool {
    matches!(value, Bool(_)) || properties_of(value).is_some()
}

fn kind(value: &Value) -> Result<&'static str> {
    Ok(match value {
        Null => "null",
        Bool(_) => "boolean",
        Int(_) => "integer",
        Float(number) if number.fract() == 0.0 => "integer",
        Float(_) => "number",
        Text(_) => "string",
        Array(items) if items.iter().enumerate().all(|(at, (key, _))| *key == Int(at as i64)) => "array",
        _ if properties_of(value).is_some() => "object",
        _ => return Err(format!("needs PHP ({} in a JSON schema or its data)", shown(value)).into()),
    })
}

fn float(value: &Value, keyword: &str) -> Result<f64> {
    match value {
        // A larger one loses its last digits here.
        Int(number) if number.unsigned_abs() < 1 << 53 => Ok(*number as f64),
        Float(number) if number.is_finite() => Ok(*number),
        _ => Err(unread(keyword)),
    }
}

fn equal(one: &Value, other: &Value) -> Result<bool> {
    Ok(match (one, other) {
        (Int(_) | Float(_), Int(_) | Float(_)) => float(one, "enum")? == float(other, "enum")?,
        (Array(one), Array(other)) => {
            if one.len() != other.len() {
                return Ok(false);
            }
            for ((_, one), (_, other)) in one.iter().zip(other) {
                if !equal(one, other)? {
                    return Ok(false);
                }
            }
            true
        }
        _ => match (properties_of(one), properties_of(other)) {
            (Some(one), Some(other)) => {
                if one.len() != other.len() {
                    return Ok(false);
                }
                for (name, value) in &one {
                    match other.iter().find(|(known, _)| known == name) {
                        Some((_, same)) if equal(value, same)? => {}
                        _ => return Ok(false),
                    }
                }
                true
            }
            (None, None) => one == other,
            _ => false,
        },
    })
}

fn matches(pattern: &str, value: &Value) -> Result<bool> {
    Ok(function("preg_match", vec![text(pattern), value.clone()])? == Int(1))
}

fn has_format(format: &str, value: &Value) -> Result<bool> {
    const DAY: &str = r"(\d{4})-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])";
    const TIME: &str = r"([01][0-9]|2[0-3]):([0-5][0-9]):([0-5][0-9]|60)(\.[0-9]+)?(Z|(\+|-)([01][0-9]|2[0-3]):([0-5][0-9]))?";
    let filtered = |filter: i64, flags: i64| function("filter_var", vec![value.clone(), Int(filter), Int(flags)]).map(|found| found != Bool(false));
    let on_calendar = || -> Result<bool> {
        let written = string(value)?;
        let part = |from: usize, to: usize| written[from..to].parse().map(Int).unwrap_or(Int(0));
        Ok(function("checkdate", vec![part(5, 7), part(8, 10), part(0, 4)])? == Bool(true))
    };
    match format {
        "date" => Ok(matches(&format!("/^{DAY}$/i"), value)? && on_calendar()?),
        "time" => matches(&format!("/^{TIME}$/i"), value),
        "date-time" => Ok(matches(&format!("/^{DAY}T{TIME}$/i"), value)? && on_calendar()?),
        "uuid" => matches("/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i", value),
        "email" => filtered(274, 0),
        "ipv4" => filtered(275, 1 << 20),
        "ipv6" => filtered(275, 1 << 21),
        known if UNREAD_FORMATS.contains(&known) => Err(unread("format")),
        // Opis says nothing of a format that it doesn't know.
        _ => Ok(true),
    }
}

impl Schema<'_> {
    /// Whether a value follows a schema. Each keyword is read before the answer, so that one that Opis refuses is told.
    fn takes(&self, value: &Value, schema: &Value, depth: usize) -> Result<bool> {
        if let Bool(always) = schema {
            return Ok(*always);
        }
        // One that refers to itself for the same value never ends.
        if depth > 64 {
            return Err(unread("$ref"));
        }
        let keywords = properties_of(schema).ok_or_else(|| unread("that isn't a schema"))?;
        let said = |name: &str| keywords.iter().find(|(known, _)| known == name).map(|(_, said)| said);
        let here = kind(value)?;
        let mut valid = true;
        if let Some(draft) = said("$schema") {
            let draft = string(draft)?;
            let older = ["draft-06", "draft-07", "2019-09"].iter().any(|known| draft.contains(known));
            let other = !draft.contains("2020-12") && !older;
            if other || older && said("$ref").is_some() {
                return Err(unread("$schema"));
            }
        }
        let schemas = |name: &str, said: &Value| -> Result<Vec<Value>> {
            let Array(all) = said else { return Err(unread(name)) };
            if all.is_empty() || !all.iter().all(|(_, one)| is_schema(one)) {
                return Err(unread(name));
            }
            Ok(all.iter().map(|(_, one)| one.clone()).collect())
        };
        for (keyword, said_of_it) in &keywords {
            let count = || match said_of_it {
                Int(count) if *count >= 0 => Ok(*count as usize),
                _ => Err(unread(keyword)),
            };
            let holds = match keyword.as_str() {
                name if IGNORED.contains(&name) => true,
                "type" => {
                    let kinds: Vec<&Value> = if let Array(kinds) = said_of_it { kinds.iter().map(|(_, kind)| kind).collect() } else { vec![said_of_it] };
                    let kinds = kinds.into_iter().map(|kind| if matches!(kind, Text(_)) { string(kind) } else { Err(unread(keyword)) }).collect::<Result<Vec<_>>>()?;
                    if kinds.is_empty() || kinds.iter().any(|kind| !["string", "number", "integer", "boolean", "null", "object", "array"].contains(&kind.as_str())) {
                        return Err(unread(keyword));
                    }
                    kinds.iter().any(|kind| kind == here || (kind == "number" && here == "integer"))
                }
                "const" => equal(said_of_it, value)?,
                "enum" => {
                    let Array(all) = said_of_it else { return Err(unread(keyword)) };
                    if all.is_empty() || said("const").is_some() {
                        return Err(unread(keyword));
                    }
                    let mut found = false;
                    for (_, one) in all {
                        found = found || equal(one, value)?;
                    }
                    found
                }
                "format" => {
                    let Text(_) = said_of_it else { return Err(unread(keyword)) };
                    here != "string" || has_format(&string(said_of_it)?, value)?
                }
                "minLength" | "maxLength" => {
                    let limit = count()?;
                    let Text(written) = value else { continue };
                    let long = std::str::from_utf8(written).map_err(|_| unread(keyword))?.chars().count();
                    if keyword == "minLength" { long >= limit } else { long <= limit }
                }
                "pattern" => {
                    let Text(_) = said_of_it else { return Err(unread(keyword)) };
                    let pattern = string(said_of_it)?;
                    // Opis writes a letter around it that no pattern has.
                    let Some(mark) = ['/', '~', '#', '%', '!', '@'].into_iter().find(|mark| !pattern.contains(*mark)) else { return Err(unread(keyword)) };
                    let checked = if let Text(_) = value { value.clone() } else { text("") };
                    matches(&format!("{mark}{pattern}{mark}uD"), &checked)? || here != "string"
                }
                "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" => {
                    if let (Bool(_), true) = (said_of_it, keyword.starts_with("exclusive")) {
                        continue;
                    }
                    let limit = float(said_of_it, keyword)?;
                    let (Int(_) | Float(_)) = value else { continue };
                    let number = float(value, keyword)?;
                    let strict = keyword.starts_with("exclusive") || said(if keyword == "minimum" { "exclusiveMinimum" } else { "exclusiveMaximum" }) == Some(&Bool(true));
                    let (low, high) = if keyword.to_ascii_lowercase().ends_with("minimum") { (limit, number) } else { (number, limit) };
                    low < high || (!strict && low == high)
                }
                "multipleOf" => {
                    let of = float(said_of_it, keyword)?;
                    if of <= 0.0 {
                        return Err(unread(keyword));
                    }
                    let (Int(_) | Float(_)) = value else { continue };
                    let number = float(value, keyword)?;
                    if number % of == 0.0 {
                        true
                    } else if of == 1.0 || of > number.abs() {
                        false
                    } else {
                        // It divides them in decimals, with fourteen digits.
                        return Err(unread(keyword));
                    }
                }
                "minItems" | "maxItems" => {
                    let limit = count()?;
                    let Array(items) = value else { continue };
                    if keyword == "minItems" { items.len() >= limit } else { items.len() <= limit }
                }
                "uniqueItems" => {
                    let Bool(wanted) = said_of_it else { return Err(unread(keyword)) };
                    let Array(items) = value else { continue };
                    let mut twice = false;
                    for (at, (_, one)) in items.iter().enumerate() {
                        for (_, other) in &items[at + 1..] {
                            twice = twice || equal(one, other)?;
                        }
                    }
                    !wanted || !twice
                }
                "items" => {
                    if !is_schema(said_of_it) {
                        return Err(unread(keyword));
                    }
                    let Array(items) = value else { continue };
                    self.all(items.iter().map(|(_, item)| (item, said_of_it)), depth)?
                }
                "minProperties" | "maxProperties" => {
                    let limit = count()?;
                    let Some(held) = properties_of(value) else { continue };
                    if keyword == "minProperties" { held.len() >= limit } else { held.len() <= limit }
                }
                "required" => {
                    let Array(names) = said_of_it else { return Err(unread(keyword)) };
                    let names = names.iter().map(|(_, name)| if matches!(name, Text(_)) { string(name) } else { Err(unread(keyword)) }).collect::<Result<Vec<_>>>()?;
                    let Some(held) = properties_of(value) else { continue };
                    names.iter().all(|name| held.iter().any(|(known, _)| known == name))
                }
                "properties" => {
                    let wanted = properties_of(said_of_it).filter(|wanted| wanted.iter().all(|(_, one)| is_schema(one))).ok_or_else(|| unread(keyword))?;
                    if self.defaults && wanted.iter().any(|(_, one)| properties_of(one).is_some_and(|one| one.iter().any(|(name, _)| name == "default"))) {
                        return Err("needs PHP (a JSON schema that gives its default values)".into());
                    }
                    let Some(held) = properties_of(value) else { continue };
                    let pairs = wanted.iter().filter_map(|(name, schema)| held.iter().find(|(known, _)| known == name).map(|(_, held)| (held, schema)));
                    self.all(pairs, depth)?
                }
                "additionalProperties" => {
                    if !is_schema(said_of_it) {
                        return Err(unread(keyword));
                    }
                    let Some(held) = properties_of(value) else { continue };
                    let known = said("properties").and_then(properties_of).unwrap_or_default();
                    self.all(held.iter().filter(|(name, _)| !known.iter().any(|(one, _)| one == name)).map(|(_, held)| (held, said_of_it)), depth)?
                }
                "allOf" | "anyOf" | "oneOf" => {
                    let mut count = 0;
                    let all = schemas(keyword, said_of_it)?;
                    for one in &all {
                        count += usize::from(self.takes(value, one, depth + 1)?);
                    }
                    match keyword.as_str() {
                        "allOf" => count == all.len(),
                        "anyOf" => count > 0,
                        _ => count == 1,
                    }
                }
                "not" => !self.takes(value, said_of_it, depth + 1)?,
                "if" => {
                    if ["then", "else"].into_iter().filter_map(said).any(|part| !is_schema(part)) {
                        return Err(unread(keyword));
                    }
                    let branch = if self.takes(value, said_of_it, depth + 1)? { "then" } else { "else" };
                    said(branch).map_or(Ok(true), |schema| self.takes(value, schema, depth + 1))?
                }
                "then" | "else" => continue,
                "$ref" => {
                    let reference = string(said_of_it)?;
                    let mut found = self.root.clone();
                    let path = reference.strip_prefix('#').filter(|path| path.is_empty() || path.starts_with('/')).ok_or_else(|| unread(keyword))?;
                    if path.contains(['~', '%', '{']) {
                        return Err(unread(keyword));
                    }
                    for name in path.split('/').skip(1) {
                        let inside = match &found {
                            Array(items) => name.parse::<usize>().ok().and_then(|at| items.get(at)).map(|(_, item)| item.clone()),
                            other => properties_of(other).and_then(|all| all.into_iter().find(|(known, _)| known == name)).map(|(_, one)| one),
                        };
                        found = inside.ok_or_else(|| unread(keyword))?;
                    }
                    self.takes(value, &found, depth + 1)?
                }
                // Only the properties of an object get them, as `properties` says above.
                "default" => true,
                name if name.starts_with('$') || UNREAD.contains(&name) => return Err(unread(keyword)),
                // A name that JSON schemas don't have.
                _ => true,
            };
            valid = valid && holds;
        }
        Ok(valid)
    }

    fn all<'v>(&self, pairs: impl Iterator<Item = (&'v Value, &'v Value)>, depth: usize) -> Result<bool> {
        let mut valid = true;
        for (value, schema) in pairs {
            valid = self.takes(value, schema, depth + 1)? && valid;
        }
        Ok(valid)
    }
}
