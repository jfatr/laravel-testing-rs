// What the steps of a test ask of PHP and Laravel besides its data: the console, files that it uploads, the queries
// it listens to, the MCP server and more functions. Compiled inside backend.rs, as models.rs.

const LIMIT: &str = "Illuminate\\Cache\\RateLimiting\\Limit";
const UNLIMITED: &str = "Illuminate\\Cache\\RateLimiting\\Unlimited";
const FILE: &str = "Illuminate\\Http\\UploadedFile";
const FILES: &str = "Illuminate\\Http\\Testing\\FileFactory";
const IMAGE: &str = "GdImage";
pub const APPLICATION: &str = "Illuminate\\Foundation\\Application";
pub const AUTH: &str = "Illuminate\\Auth\\AuthManager";
include!("services.rs");
/// The facade that stands for a service of Laravel, in the object that the container gave.
const FACADE: &str = "\0facade";
const COMMAND: &str = "Illuminate\\Testing\\PendingCommand";

pub fn failed<T>(why: impl Into<String>) -> Result<T> {
    Err(Box::new(Failed(why.into())))
}

pub use super::answers::{list_of, property};

// --- Functions ----------------------------------------------------------------------

pub fn constant(name: &str) -> Option<Value> {
    Some(match name {
        "PATHINFO_DIRNAME" => Int(1),
        "PATHINFO_BASENAME" => Int(2),
        "PATHINFO_EXTENSION" => Int(4),
        "PATHINFO_FILENAME" => Int(8),
        "INF" => Float(f64::INFINITY),
        "NAN" => Float(f64::NAN),
        "M_PI" => Float(std::f64::consts::PI),
        "PHP_INT_MIN" => Int(i64::MIN),
        "PHP_INT_SIZE" => Int(8),
        "DIRECTORY_SEPARATOR" => text("/"),
        "SORT_REGULAR" | "COUNT_NORMAL" => Int(0),
        "SORT_NUMERIC" | "COUNT_RECURSIVE" => Int(1),
        "SORT_STRING" => Int(2),
        "ARRAY_FILTER_USE_KEY" => Int(2),
        "ARRAY_FILTER_USE_BOTH" => Int(1),
        "JSON_PRETTY_PRINT" => Int(128),
        "JSON_HEX_TAG" => Int(1),
        "JSON_HEX_AMP" => Int(2),
        "JSON_HEX_APOS" => Int(4),
        "JSON_HEX_QUOT" => Int(8),
        "STR_PAD_RIGHT" => Int(1),
        "STR_PAD_LEFT" => Int(0),
        "PHP_QUERY_RFC1738" => Int(1),
        "PHP_QUERY_RFC3986" => Int(2),
        "UPLOAD_ERR_OK" => Int(0),
        "CURLOPT_RESOLVE" => Int(10203),
        _ => return None,
    })
}

/// Whether a function of PHP comes with an extension that an installation may lack.
fn is_of_extension(name: &[u8]) -> bool {
    [&b"exif_"[..], b"image", b"getimagesize", b"mb_", b"iconv", b"openssl_", b"sodium_", b"curl_", b"gz", b"ctype_", b"bc", b"intl", b"grapheme_"].iter().any(|start| name.starts_with(start))
}

/// `valuePredicate()`: whether a matcher of Pest that makes several checks holds, and how many it made until one failed.
fn value_predicate(matcher: &str, actual: &Value, wanted: &[Value]) -> Result<Option<Value>> {
    let answer = |holds: bool, checks: i64| Ok(Some(list![Bool(holds), Int(checks)]));
    let items = || match actual {
        Array(items) => Some(items.clone()),
        other => data::objects::collection(other).map(array_items),
    };
    match (matcher, wanted) {
        ("toBeCallable", []) => match function("is_callable", std::slice::from_ref(actual))? {
            Some(is) => answer(is.truthy(), 1),
            None => Ok(None),
        },
        ("toBeList", []) if matches!(actual, Array(_)) => {
            answer(array_items(actual.clone()).iter().enumerate().all(|(at, (key, _))| *key == Int(at as i64)), 1)
        }
        ("toHaveLength", [Int(length)]) => match (actual, items()) {
            (Text(bytes), _) => answer(String::from_utf8_lossy(bytes).chars().count() as i64 == *length, 1),
            (_, Some(items)) => answer(items.len() as i64 == *length, 1),
            _ => Ok(None),
        },
        ("toContainOnlyInstancesOf", [class]) => {
            let Some(items) = items() else { return Ok(None) };
            for (_, item) in items {
                match function("instanceMatches", &[item, class.clone()])? {
                    Some(Bool(true)) => {}
                    Some(Bool(false)) => return answer(false, 1),
                    _ => return Ok(None),
                }
            }
            answer(true, 1)
        }
        ("toHaveProperty", [name, rest @ ..]) if rest.len() <= 1 => {
            let Some((class, properties)) = plain_object(actual) else {
                return if matches!(actual, Object(_)) || model(actual).is_some() { Ok(None) } else { answer(false, 1) };
            };
            let name = string(name)?;
            // An object of a helper may have only some of the properties that it has in PHP.
            let Some((_, value)) = properties.iter().find(|(key, _)| *key == name) else {
                return Err(format!("needs PHP (whether {} has ${name})", short(&class)).into());
            };
            match rest {
                [expected] => answer(equal(value, expected)?, 3),
                _ => answer(true, 2),
            }
        }
        _ => Ok(None),
    }
}

fn path_parts(path: &str) -> [Option<String>; 4] {
    if path.is_empty() {
        return [None, Some(String::new()), None, Some(String::new())];
    }
    let trimmed = path.trim_end_matches('/');
    let (folder, base) = trimmed.rsplit_once('/').map_or((None, trimmed), |(folder, base)| (Some(folder), base));
    let folder = folder.map_or(".", |folder| if folder.trim_end_matches('/').is_empty() { "/" } else { folder.trim_end_matches('/') });
    let (stem, extension) = base.rsplit_once('.').map_or((base, None), |(stem, extension)| (stem, Some(extension)));
    [Some(folder.to_owned()), Some(base.to_owned()), extension.map(str::to_owned), Some(stem.to_owned())]
}

/// `http_build_query()`: nested keys in brackets, true as 1, and null left out.
fn query_of(prefix: Option<&str>, value: &Value, plus: bool, out: &mut Vec<String>) -> Result<()> {
    let Array(items) = value else { return Err("http_build_query() of a value that is no array".into()) };
    for (key, item) in items {
        let key = string(key)?;
        let name = prefix.map_or_else(|| key.clone(), |prefix| format!("{prefix}[{key}]"));
        match item {
            Null => {}
            Array(_) => query_of(Some(&name), item, plus, out)?,
            Bool(value) => out.push(format!("{}={}", url_encode(&name, plus), i32::from(*value))),
            item => out.push(format!("{}={}", url_encode(&name, plus), url_encode(&string(item)?, plus))),
        }
    }
    Ok(())
}

fn with_entry(items: &Value, keys: &[Value], value: Option<&Value>) -> Result<Value> {
    let Some((key, rest)) = keys.split_first() else { return value.cloned().ok_or_else(|| "an entry without its key".into()) };
    let Array(mut entries) = (if *items == Null { Array(Vec::new()) } else { items.clone() }) else { return Err(format!("an entry of {}", shown(items)).into()) };
    let same = |other: &Value| other == key || string(other).ok() == string(key).ok();
    match (entries.iter().position(|(other, _)| same(other)), value) {
        (Some(at), None) if rest.is_empty() => {
            entries.remove(at);
        }
        (None, None) => {}
        (Some(at), _) => entries[at].1 = with_entry(&entries[at].1, rest, value)?,
        (None, Some(_)) => entries.push((key.clone(), with_entry(&Null, rest, value)?)),
    }
    Ok(Array(entries))
}

/// PHP compares all that two queries have, and there are several ways to ask for the same: only one and the same is equal
/// for sure.
pub(super) fn comparable(a: &Value, b: &Value) -> Result<()> {
    if super::is_changing(a) && super::is_changing(b) && a != b {
        return Err("needs PHP (whether two queries, or two requests, are equal)".into());
    }
    Ok(())
}

/// PHPUnit's IsEqual: `==`, and two models by their attributes.
fn equal(a: &Value, b: &Value) -> Result<bool> {
    comparable(a, b)?;
    Ok(match (a, b) {
        (Array(a), Array(b)) => {
            a.len() == b.len()
                && a.iter().try_fold(true, |same, (key, value)| -> Result<bool> {
                    Ok(same && b.iter().find(|(other, _)| other == key).map(|(_, other)| equal(value, other)).transpose()?.unwrap_or(false))
                })?
        }
        (Object(_), Object(_)) => match (model(a), model(b)) {
            (Some(a), Some(b)) => a.class == b.class && a.attributes == b.attributes,
            _ if a == b => true,
            _ => match (plain_object(a), plain_object(b)) {
                // By their names, whatever the order.
                (Some((class, own)), Some((other, others))) => {
                    class == other
                        && own.len() == others.len()
                        && own.iter().try_fold(true, |same, (name, value)| -> Result<bool> {
                            Ok(same && others.iter().find(|(other, _)| other == name).map(|(_, other)| equal(value, other)).transpose()?.unwrap_or(false))
                        })?
                }
                _ => false,
            },
        },
        (Object(_) | Callback(_), _) | (_, Object(_) | Callback(_)) => a == b,
        // An array is equal to no value of another type, where PHP's == has [] as null.
        (Array(_), _) | (_, Array(_)) => false,
        // PHPUnit takes two texts as texts: "10.0" is not "10".
        (Text(a), Text(b)) => a == b,
        _ => loosely(a, b),
    })
}

fn own_file(extension: &str) -> Result<std::path::PathBuf> {
    let folder = string(&static_call("TemporaryFiles", "directory", Vec::new())?)?;
    Ok(std::path::Path::new(&folder).join(format!("{}{extension}", random_text(12))))
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    // What the generator writes around assertEquals() for the closures that PHPUnit would compare.
    if let ("guardedComparison", [compare @ Callback(_)]) = (name, args) {
        return invoke(compare, Vec::new()).map(Some);
    }
    if let Some(value) = jobs::function(name, args)? {
        return Ok(Some(value));
    }
    if let Some(value) = fixtures::function(name, args)? {
        return Ok(Some(value));
    }
    Ok(Some(match (name, args) {
        ("keyEquals", [subject, key, wanted]) => {
            let Array(items) = subject else { return Err(format!("needs PHP (a key of {})", shown(subject)).into()) };
            // A key that is written with dots comes before the path that it could be.
            let found = match items.iter().find(|(own, _)| own == key) {
                Some((_, value)) => Some(value.clone()),
                None => string(key)?.split('.').try_fold(subject.clone(), |current, part| {
                    let Array(items) = current else { return None };
                    items.into_iter().find(|(own, _)| string(own).is_ok_and(|own| own == part)).map(|(_, value)| value)
                }),
            };
            Bool(found.map(|value| equal(&value, wanted)).transpose()?.unwrap_or(false))
        }
        ("app", []) => application(),
        #[cfg(not(php_application))]
        ("view", [name @ Text(_), rest @ ..]) if rest.len() <= 2 && !crate::browser_data::PAGE && helper("view").is_none() => {
            let mut data = list![];
            // view($view, $data, $mergeData): the first has the last word.
            for (key, value) in rest.iter().rev().cloned().flat_map(array_items) {
                data.put(key, value)?;
            }
            object(VIEW, vec![("name".into(), name.clone()), ("data".into(), data)])
        }
        ("auth", rest) if rest.len() <= 1 => who("guard", rest)?,
        ("cache", []) => object(STORE, Vec::new()),
        // cache('key'), and cache(['key' => $value], $seconds).
        ("cache", [Array(items), rest @ ..]) if items.len() == 1 => {
            let (key, value) = &items[0];
            return static_call_of("Illuminate\\Support\\Facades\\Cache", "put", &[&[key.clone(), value.clone()], rest].concat());
        }
        ("cache", given @ [Text(_), ..]) => return static_call_of("Illuminate\\Support\\Facades\\Cache", "get", given),
        ("resolve" | "app", [Text(class)]) if *class == b"auth" => object(AUTH, Vec::new()),
        ("pathinfo", [path]) => {
            let parts = path_parts(&string(path)?);
            Array(["dirname", "basename", "extension", "filename"].into_iter().zip(parts).filter_map(|(name, part)| part.map(|part| (text(name), text(&part)))).collect())
        }
        ("pathinfo", [path, flag]) => {
            let index = int_of(flag)?.trailing_zeros() as usize;
            text(&path_parts(&string(path)?).get(index).cloned().flatten().unwrap_or_default())
        }
        ("basename", [path, rest @ ..]) => {
            let base = path_parts(&string(path)?)[1].clone().unwrap_or_default();
            match rest.first() {
                Some(suffix) => text(base.strip_suffix(&string(suffix)?).filter(|base| !base.is_empty()).unwrap_or(&base)),
                None => text(&base),
            }
        }
        ("watchQueries", [Int(count), Null]) => {
            expect_queries(*count)?;
            Null
        }
        ("databaseHas", [_, Array(_), _]) => super::rust_backend::step(2, args.to_vec())?,
        ("ob_get_level", []) => Int(STATE.with_borrow(|state| state.buffers.len()) as i64),
        ("is_callable", [Callback(_)]) => Bool(true),
        // A test asks for one of an extension of PHP to skip itself where the application can't work. That in Rust needs no
        // extension.
        ("function_exists", [Text(name)]) if is_of_extension(name) => Bool(true),
        // What every model of Eloquent has; about any other method PHP answers.
        ("method_exists", [object, method]) if is_model(object) && ["getKey", "getKeyName", "getAttribute", "getTable", "save"].contains(&string(method)?.as_str()) => Bool(true),
        ("method_exists", [object, method]) if model(object).is_some_and(|found| data::class_has_method(&found.class, &string(method).unwrap_or_default())) => Bool(true),
        // `$migration->{$direction}()`, and the class of an object whose methods the [rust] helpers have.
        ("enumCaseMethod", [target, method]) => super::rust_backend::call_method(target, &string(method)?, Vec::new())?,
        ("method_exists", [target @ Object(_), method]) if plain_object(target).is_some_and(|(class, _)| string(method).is_ok_and(|method| helper(&format!("{}->{method}", short(&class))).is_some())) => Bool(true),
        ("dirname", [path]) => text(&path_parts(&string(path)?)[0].clone().unwrap_or_default()),
        ("sys_get_temp_dir", []) => static_call("TemporaryFiles", "directory", Vec::new())?,
        ("tempnam", [_, _]) => {
            let path = own_file("")?;
            std::fs::write(&path, b"")?;
            text(&path.display().to_string())
        }
        ("file" | "readLocalLines", [path, flags @ ..]) if !string(path)?.contains("://") && matches!(flags, [] | [Int(0 | 2 | 4 | 6)]) => {
            let bytes = std::fs::read(string(path)?).map_err(|error| format!("file({}): {error}", shown(path)))?;
            super::language::lines_of_file(&bytes, flags.first().map_or(Ok(0), int_of)?)
        }
        ("file_get_contents", [path]) if !string(path)?.contains("://") => Text(std::fs::read(string(path)?).map_err(|error| format!("file_get_contents({}): {error}", shown(path)))?),
        ("filesize", [path]) => Int(std::fs::metadata(string(path)?)?.len() as i64),
        ("storage_path", rest @ ([] | [_])) => {
            let path = rest.first().map(string).transpose()?.unwrap_or_default();
            // Laravel's folder for what the tests leave: here each case has its own.
            if cfg!(not(php_application)) && path.trim_start_matches('/').starts_with("framework/testing") {
                return Ok(Some(text(&format!("{}/{}", string(&static_call("TemporaryFiles", "directory", Vec::new())?)?, path.trim_start_matches('/')))));
            }
            text(&format!("{}/storage{}{}", crate::app_facts::ROOT, if path.is_empty() { "" } else { "/" }, path.trim_start_matches('/')))
        }
        ("random_bytes", [count]) => {
            let mut bytes = Vec::new();
            while bytes.len() < int_of(count)? as usize {
                let hex = uuid4().replace('-', "");
                // The bytes of a UUID that are not its version.
                bytes.extend((0..6).filter_map(|at| u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).ok()));
            }
            bytes.truncate(int_of(count)? as usize);
            Text(bytes)
        }
        ("http_build_query", [values, rest @ ..]) => {
            let mut parts = Vec::new();
            query_of(None, values, rest.get(2).is_none_or(|kind| *kind != Int(2)), &mut parts)?;
            text(&parts.join(&rest.get(1).filter(|glue| **glue != Null).map(string).transpose()?.unwrap_or_else(|| "&".to_owned())))
        }
        ("is_callable", [Null | Bool(_) | Int(_) | Float(_)]) => Bool(false),
        ("array_fill_keys", [Array(keys), value]) => Array(keys.iter().map(|(_, key)| (key.clone(), value.clone())).collect()),
        ("array_fill", [start, count, value]) => Array((0..int_of(count)?).map(|index| Ok((Int(int_of(start)? + index), value.clone()))).collect::<Result<_>>()?),
        ("array_diff" | "array_intersect", [Array(items), others @ ..]) if others.iter().all(|other| matches!(other, Array(_))) => {
            // PHP warns, which Laravel throws.
            if others.iter().chain([&args[0]]).any(|array| matches!(array, Array(items) if items.iter().any(|(_, item)| matches!(item, Array(_))))) {
                return Err(format!("{name}(): Array to string conversion").into());
            }
            let has = |item: &Value| -> Result<bool> {
                let item = string(item)?;
                let mut found = others.iter().map(|other| array_items(other.clone()).iter().any(|(_, one)| string(one).is_ok_and(|one| one == item)));
                Ok(if name == "array_diff" { !found.any(|found| found) } else { found.all(|found| found) })
            };
            Array(items.iter().map(|entry| Ok((has(&entry.1)?, entry.clone()))).collect::<Result<Vec<_>>>()?.into_iter().filter_map(|(kept, entry)| kept.then_some(entry)).collect())
        }
        ("array_diff_key" | "array_intersect_key", [Array(items), others @ ..]) if others.iter().all(|other| matches!(other, Array(_))) => {
            let has = |other: &Value, key: &Value| array_items(other.clone()).iter().any(|(one, _)| one == key);
            Array(items.iter().filter(|(key, _)| if name == "array_diff_key" { !others.iter().any(|other| has(other, key)) } else { others.iter().all(|other| has(other, key)) }).cloned().collect())
        }
        ("substr_count", [whole, part]) if *part != self::text("") => Int(string(whole)?.matches(&string(part)?).count() as i64),
        ("offsetValue", [target, key]) if response_of(target).is_some() => descend(response_of(target).ok_or("a response")?.json(), &string(key)?),
        ("offsetValue", [target @ Object(_), key]) if super::environment::is_file(target) => super::environment::element(target, key)?.unwrap_or(Null),
        ("offsetValue", [target, key]) if array_object(target).is_some() => entry(&array_object(target).unwrap_or(Null), key)?.cloned().unwrap_or(Null),
        // `$seen[] = $value` of an ArrayObject changes the object that all have.
        ("withItem", [target, Array(keys), value]) if array_object(target).is_some() && keys.len() <= 1 => {
            let mut storage = array_object(target).unwrap_or(Null);
            match keys.first() {
                Some((_, key)) => put_key(&mut storage, key.clone(), value.clone())?,
                None => append(&mut storage, value.clone())?,
            }
            super::rust_backend::set_property(target, "storage", storage);
            target.clone()
        }
        ("withItem", [items, Array(keys), value]) => {
            let keys: Vec<Value> = keys.iter().map(|(_, key)| key.clone()).collect();
            let mut list = keys.iter().try_fold(items.clone(), |items, key| -> Result<Value> { if items == Null { Ok(Null) } else { Ok(entry(&items, key)?.cloned().unwrap_or(Null)) } })?;
            if list == Null {
                list = Array(Vec::new());
            }
            append(&mut list, value.clone())?;
            if keys.is_empty() { list } else { with_entry(items, &keys, Some(&list))? }
        }
        ("offsetValue", [target @ Array(_), key]) => target.plain_entry(key).cloned().unwrap_or(Null),
        // $this->app['auth'], the same as auth().
        ("offsetValue", [target @ Object(_), Text(key)]) if *key == b"auth" && plain_object(target).is_some_and(|(class, _)| class == APPLICATION) => object(AUTH, Vec::new()),
        ("stringOffset", [key @ Text(_)]) => key.clone(),
        ("is_callable", [Text(name)]) if name.iter().any(|byte| !byte.is_ascii_alphanumeric() && !matches!(byte, b'_' | b'\\' | b':')) => Bool(false),
        ("is_callable", [Array(items)]) if items.len() != 2 || items.iter().any(|(key, _)| !matches!(key, Int(0 | 1))) => Bool(false),
        // A method of a class that the [rust] helpers have, which is what a call of it asks for.
        ("is_callable", [Array(items)]) if matches!(items.as_slice(), [(_, Text(class)), (_, Text(method))] if helper(&format!("{}::{}", short(&String::from_utf8_lossy(class)), String::from_utf8_lossy(method))).is_some()) => Bool(true),
        ("class_exists", [Text(name)] | [Text(name), _]) if data::class_line(&String::from_utf8_lossy(name)).is_some() => Bool(data::class_line(&String::from_utf8_lossy(name)).is_some_and(|line| !line.is_empty())),
        ("is_a" | "is_subclass_of", [Text(given), Text(class), rest @ ..]) => {
            // By a name alone only when it is asked for, which for is_subclass_of() is the usual.
            if !rest.first().map_or(name == "is_subclass_of", Value::truthy) {
                return Ok(Some(Bool(false)));
            }
            let (given, class) = (String::from_utf8_lossy(given), String::from_utf8_lossy(class));
            let line = data::class_line(&given).ok_or_else(|| format!("needs PHP (whether {given} is a {class})"))?;
            Bool(line.iter().skip(usize::from(name == "is_subclass_of")).any(|one| one.eq_ignore_ascii_case(class.trim_start_matches('\\'))))
        }
        ("mb_strlen", [value]) => Int(string(value)?.chars().count() as i64),
        ("value", [value]) if !matches!(value, Callback(_)) => value.clone(),
        ("withEntry", [items, Array(keys), value]) => with_entry(items, &keys.iter().map(|(_, key)| key.clone()).collect::<Vec<_>>(), Some(value))?,
        ("withoutEntry", [items, Array(keys)]) => with_entry(items, &keys.iter().map(|(_, key)| key.clone()).collect::<Vec<_>>(), None)?,
        ("equality", [actual, method, expected, ..]) if *method == text("toEqual") => Bool(equal(actual, expected)?),
        ("containsValue", [Text(subject), needle]) => Bool(String::from_utf8_lossy(subject).contains(&string(needle)?)),
        ("containsValue", [Array(items), needle]) => Bool(items.iter().any(|(_, item)| item == needle)),
        ("valuePredicate", [Text(matcher), actual, wanted @ ..]) => return value_predicate(&String::from_utf8_lossy(matcher), actual, wanted),
        ("instanceMatches", [value, class]) => {
            let class = string(class)?;
            let is = |actual: &str| actual.trim_start_matches('\\') == class.trim_start_matches('\\');
            if let Some(is) = super::doubles::is_a(value, &class) {
                return Ok(Some(Bool(is)));
            }
            if let Some(is) = data::is_relation(value, &class)? {
                return Ok(Some(Bool(is)));
            }
            match (model(value).map(|found| found.class).or_else(|| plain_object(value).map(|(class, _)| class)), value) {
                (Some(actual), _) if is(&actual) || language::is_kind(&actual, &class) => Bool(true),
                // An exception, whose parents are known.
                (Some(actual), _) if language::known_parents(&actual).is_some() => Bool(false),
                (Some(_), _) if info(&class).is_ok() => Bool(false),
                (None, Null | Bool(_) | Int(_) | Float(_)) => Bool(false),
                _ => return Err(format!("whether {} is a {}", shown(value), short(&class)).into()),
            }
        }
        ("pendingCommand" | "textResponse" | "apiResponse", [value]) => value.clone(),
        ("responseJson", [response, key]) => {
            let response = response_of(response).ok_or("the JSON of a value that is no response")?;
            if *key == Null { response.json().clone() } else { descend(response.json(), &string(key)?) }
        }
        ("ob_start", _) => {
            STATE.with_borrow_mut(|state| state.buffers.push(Vec::new()));
            Bool(true)
        }
        ("ob_get_clean", []) => STATE.with_borrow_mut(|state| state.buffers.pop()).map_or(Bool(false), Text),
        ("imagecreatetruecolor" | "imagecreate", [width, height]) => object(IMAGE, vec![("width".into(), width.clone()), ("height".into(), height.clone())]),
        ("getimagesizefromstring", [Text(bytes)]) => super::images::image_size(bytes)?,
        ("imagecolorallocate", [_, _, _, _]) => Int(0),
        ("imagefill" | "imagefilledrectangle" | "imagedestroy", _) => Bool(true),
        ("imagepng" | "imagejpeg", [image, rest @ ..]) => {
            let (_, size) = plain_object(image).ok_or("an image")?;
            let (width, height) = (int_of(property(&size, "width"))?, int_of(property(&size, "height"))?);
            let bytes = if name == "imagepng" { png(width, height)? } else { jpeg(width, height)? };
            match rest.first() {
                Some(path) if *path != Null => super::rust_backend::write_file(path, &bytes, &format!("{name}()"))?,
                _ => STATE.with_borrow_mut(|state| state.buffers.last_mut().map(|buffer| buffer.extend(bytes))).ok_or("an image written outside of ob_start()")?,
            }
            Bool(true)
        }
        _ => return Ok(None),
    }))
}

// --- Images -------------------------------------------------------------------------

/// The black image that GD writes of a new canvas.
fn png(width: i64, height: i64) -> Result<Vec<u8>> {
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 }))
    }
    if !(1..=20_000).contains(&width) || !(1..=20_000).contains(&height) {
        return Err("an image of this size".into());
    }
    let size = (width as usize * 3 + 1) * height as usize;
    // Zeros, packed as they are in GD's file: the first one, then repeats of it. An application may compare the
    // file with the picture that it holds.
    let mut bits = Bits::default();
    bits.push(0b1, 1);
    bits.push(0b01, 2);
    bits.code(0b0011_0000, 8);
    for _ in 0..(size - 1) / 258 {
        // 258 bytes from one byte back.
        bits.code(0b1100_0101, 8);
        bits.code(0, 5);
    }
    for _ in 0..(size - 1) % 258 {
        bits.code(0b0011_0000, 8);
    }
    bits.code(0, 7);
    let mut packed = vec![0x78, 0x01];
    packed.extend(bits.bytes);
    // Adler-32 of zeros: only its second half counts them.
    packed.extend((((size % 65_521) as u32) << 16 | 1).to_be_bytes());
    let mut image = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    for (kind, data) in [(b"IHDR", header), (b"IDAT", packed), (b"IEND", Vec::new())] {
        image.extend((data.len() as u32).to_be_bytes());
        let mut chunk = kind.to_vec();
        chunk.extend(data);
        let sum = crc(&chunk);
        image.extend(chunk);
        image.extend(sum.to_be_bytes());
    }
    Ok(image)
}

/// The bits of a deflate block, from the lowest of each byte.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    used: usize,
}

impl Bits {
    fn push(&mut self, value: u32, count: usize) {
        for at in 0..count {
            if self.used % 8 == 0 {
                self.bytes.push(0);
            }
            if let Some(last) = self.bytes.last_mut() {
                *last |= ((value >> at & 1) as u8) << (self.used % 8);
            }
            self.used += 1;
        }
    }

    /// A Huffman code, which goes from its highest bit.
    fn code(&mut self, value: u32, count: usize) {
        for at in (0..count).rev() {
            self.push(value >> at & 1, 1);
        }
    }
}

/// The black image of this size as a JPEG: one colour, so each block has only its mean, the same as the one before.
fn jpeg(width: i64, height: i64) -> Result<Vec<u8>> {
    let (Ok(wide @ 1..), Ok(high @ 1..)) = (u16::try_from(width), u16::try_from(height)) else { return Err("an image of this size".into()) };
    let mut image = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\x01\0\x60\0\x60\0\0".to_vec();
    // All the frequencies in steps of 8.
    image.extend(b"\xff\xdb\0\x43\0");
    image.extend([8; 64]);
    image.extend(b"\xff\xc0\0\x11\x08");
    image.extend(high.to_be_bytes());
    image.extend(wide.to_be_bytes());
    image.extend(b"\x03\x01\x11\0\x02\x11\0\x03\x11\0");
    // The codes: 0 for the same mean, 10 for another one of 8 bits; and 0 for a block without more.
    image.extend(b"\xff\xc4\0\x15\0\x01\x01");
    image.extend([0; 14]);
    image.extend([0, 8]);
    image.extend(b"\xff\xc4\0\x14\x10\x01");
    image.extend([0; 15]);
    image.push(0);
    image.extend(b"\xff\xda\0\x0c\x03\x01\0\x02\0\x03\0\0\x3f\0");
    let blocks = usize::from(wide).div_ceil(8) * usize::from(high).div_ceil(8);
    // The first one goes down from the middle grey, 128 steps; the colours stay in their middle.
    let first = [true, false, false, true, true, true, true, true, true, true, false, false, false, false, false];
    let bits: Vec<bool> = first.into_iter().chain(std::iter::repeat_n(false, (blocks - 1) * 6)).collect();
    image.extend(bits.chunks(8).map(|bits| (0..8).fold(0u8, |byte, at| byte << 1 | u8::from(bits.get(at).copied().unwrap_or(true)))));
    image.extend(b"\xff\xd9");
    Ok(image)
}

/// A black GIF. Its codes stay of 8 bits, one byte each, as a clear goes before they would need another bit.
fn gif(width: i64, height: i64) -> Result<Vec<u8>> {
    const CLEAR: u8 = 128;
    const END: u8 = 129;
    let (across, down) = (u16::try_from(width)?.to_le_bytes(), u16::try_from(height)?.to_le_bytes());
    let mut image = b"GIF89a".to_vec();
    // The size, and a table of 128 colors, all black.
    image.extend(across.iter().chain(&down).chain(&[0xf6, 0, 0]));
    image.extend([0; 128 * 3]);
    image.push(b',');
    image.extend([0; 4]);
    image.extend(across.iter().chain(&down).chain(&[0, 7]));
    let pixels = usize::try_from(width * height)?;
    let mut codes = Vec::with_capacity(pixels + pixels / 100 + 2);
    for row in vec![0; pixels].chunks(100) {
        codes.push(CLEAR);
        codes.extend_from_slice(row);
    }
    codes.push(END);
    for block in codes.chunks(255) {
        image.push(u8::try_from(block.len())?);
        image.extend_from_slice(block);
    }
    image.extend(b"\0;");
    Ok(image)
}

// --- Files that a request uploads ------------------------------------------------------

fn file(name: &Value, content: Vec<u8>, mime: Value) -> Value {
    object(FILE, vec![("name".into(), name.clone()), ("content".into(), Text(content)), ("mime".into(), mime)])
}

/// A fake file whose size is only said: what PHP has in it, and stores, is another content.
fn sized(name: &Value, content: Vec<u8>, mime: Value, stored: Value) -> Value {
    object(FILE, vec![("name".into(), name.clone()), ("content".into(), Text(content)), ("mime".into(), mime), ("stored".into(), stored)])
}

/// How a file of each type begins.
const STARTS: [(&str, &[u8]); 5] = [
    ("application/pdf", b"%PDF-1.4\n"),
    ("image/png", b"\x89PNG\r\n\x1a\n"),
    ("image/jpeg", b"\xff\xd8\xff\xe0\0\x10JFIF\0"),
    ("image/gif", b"GIF89a"),
    ("application/zip", b"PK\x03\x04"),
];

/// Whether it is what content_of() gives, which PHP stores as an empty file, or what says as little: nothing, or only
/// zeros or spaces.
pub fn is_filling(content: &[u8]) -> bool {
    let is_only = |bytes: &[u8], filling: u8| bytes.iter().all(|byte| *byte == filling);
    match STARTS.iter().find_map(|(_, start)| content.strip_prefix(*start)) {
        Some(rest) => !rest.is_empty() && is_only(rest, 0),
        None => is_only(content, 0) || is_only(content, b' '),
    }
}

/// Content of a size that reads as its type. PHP's fake file says that it is of the type it is asked for, or of the one
/// of its name, whatever it has; the application in Rust gets only the content.
fn content_of(mime: &str, size: usize) -> Vec<u8> {
    let start = STARTS.iter().find(|(kind, _)| *kind == mime).map_or(&b""[..], |(_, start)| *start);
    let filling = if mime.starts_with("text/") { b' ' } else { 0 };
    let mut content = vec![filling; size];
    if let Some(head) = content.get_mut(..start.len()) {
        head.copy_from_slice(start);
    }
    content
}

fn factory(name: &str, args: &[Value]) -> Result<Value> {
    Ok(match (name, args) {
        ("create" | "createWithContent", [name, content @ Text(_), rest @ ..]) => file(name, bytes_of(content)?, rest.first().cloned().unwrap_or(Null)),
        ("create", [name, rest @ ..]) => {
            let kilobytes = rest.first().map(Value::number).transpose()?.unwrap_or(0.0);
            let mime = rest.get(1).cloned().unwrap_or(Null);
            let kind = if mime == Null { mime_type(&string(name)?).unwrap_or("application/octet-stream").to_owned() } else { string(&mime)? };
            sized(name, content_of(&kind, (kilobytes * 1024.0) as usize), mime, text(""))
        }
        ("image", [name, rest @ ..]) => {
            let side = |at: usize| rest.get(at).map(int_of).transpose().map(|side| side.unwrap_or(10));
            let content = match path_parts(&string(name)?)[2].as_deref() {
                Some("png") => png(side(0)?, side(1)?)?,
                None | Some("jpg" | "jpeg") => jpeg(side(0)?, side(1)?)?,
                Some("gif") => gif(side(0)?, side(1)?)?,
                Some(other) => return Err(format!("an image of the type {other}").into()),
            };
            file(name, content, Null)
        }
        _ => return Err(format!("UploadedFile::fake()->{name}() with these arguments").into()),
    })
}

/// Whether the body of a request has a file, at any depth.
pub fn has_file(body: &Value) -> bool {
    match body {
        Array(items) => items.iter().any(|(_, item)| has_file(item)),
        other => plain_object(other).is_some_and(|(class, _)| class == FILE),
    }
}

/// Whether it has a value that JSON tells from its text, and a form doesn't.
pub fn typed(body: &Value) -> bool {
    match body {
        Array(items) => items.is_empty() || items.iter().any(|(_, item)| typed(item)),
        other => matches!(other, Null | Bool(_) | Int(_) | Float(_)),
    }
}

/// The files of a form with their names, and its other fields: `photos[0]`, `data[title]`.
#[allow(clippy::type_complexity)]
pub fn form(prefix: Option<&str>, body: &Value, fields: &mut Vec<(String, String)>, files: &mut Vec<(String, String, Vec<u8>, Option<String>)>) -> Result<()> {
    let Array(items) = body else { return Err("a form body is an array".into()) };
    for (key, value) in items {
        let key = string(key)?;
        let name = prefix.map_or_else(|| key.clone(), |prefix| format!("{prefix}[{key}]"));
        match plain_object(value) {
            Some((class, parts)) if class == FILE => {
                let mime = property(&parts, "mime");
                files.push((name, string(property(&parts, "name"))?, bytes_of(property(&parts, "content"))?, (*mime != Null).then(|| string(mime)).transpose()?));
            }
            _ => match value {
                Array(_) => form(Some(&name), value, fields, files)?,
                Null => fields.push((name, String::new())),
                value => fields.push((name, string(value)?)),
            },
        }
    }
    Ok(())
}

/// The rows that the models of a factory take by turns: `new Sequence([...], [...])`.
pub const ROWS: &str = "Illuminate\\Database\\Eloquent\\Factories\\Sequence";

/// A response that a test makes for a middleware that it calls.
const RESPONSE: &str = "Symfony\\Component\\HttpFoundation\\Response";
const JSON_RESPONSE: &str = "Illuminate\\Http\\JsonResponse";

pub fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (facade(class), args) {
        ("UploadedFile", [path, name, rest @ ..]) => file(name, std::fs::read(string(path)?).map_err(|error| format!("the file {}: {error}", shown(path)))?, rest.first().cloned().unwrap_or(Null)),
        ("PendingCommand", [_, _, command, arguments]) => pending(command, arguments),
        ("Collection", rest @ ([] | [Array(_)])) if class.trim_start_matches('\\').starts_with("Illuminate\\") => rest.first().cloned().unwrap_or_else(|| list![]),
        // A collection of a package, which is an array here as Laravel's own is.
        (_, rest @ ([] | [Array(_)])) if crate::factories::COLLECTIONS.contains(&class.trim_start_matches('\\')) => rest.first().cloned().unwrap_or_else(|| list![]),
        ("IsEqual", [wanted]) => object(EQUAL, vec![("wanted".into(), wanted.clone()), ("delta".into(), Float(0.0))]),
        ("IsEqualWithDelta", [wanted, delta]) => object(EQUAL, vec![("wanted".into(), wanted.clone()), ("delta".into(), Float(delta.number()?))]),
        ("IsEqualCanonicalizing", [wanted]) => object(CANONICALIZING, vec![("wanted".into(), wanted.clone())]),
        // A route that the test makes, for a request that it makes too.
        ("Route", [_, uri, _]) if class.trim_start_matches('\\') == ROUTE => object(ROUTE, vec![("uri".into(), uri.clone()), ("parameters".into(), list![])]),
        ("ChannelManager", [_]) if class.trim_start_matches('\\') == jobs::CHANNELS => object(jobs::CHANNELS, Vec::new()),
        ("Factory", []) if class.trim_start_matches('\\') == CLIENT => object(CLIENT, Vec::new()),
        ("stdClass", []) => object("stdClass", Vec::new()),
        ("ReflectionClass", [name @ Text(_)]) => object(REFLECTED, vec![("name".into(), name.clone())]),
        // A test calls a method that isn't public with it.
        ("ReflectionMethod", [class @ Text(_), name @ Text(_)]) => reflected_method(class.clone(), name),
        ("ReflectionMethod", [on, name @ Text(_)]) if plain_object(on).is_some() => reflected_method(plain_object(on).map_or(Null, |(class, _)| text(&class)), name),
        ("Sequence", rows) if class.ends_with("Factories\\Sequence") && !rows.is_empty() => object(ROWS, vec![("rows".into(), list_of(rows.iter().cloned()))]),
        ("Response", [_, _, ..] | [_] | []) if class.trim_start_matches('\\') == RESPONSE && args.len() <= 3 => {
            let part = |at: usize, other: Value| args.get(at).cloned().unwrap_or(other);
            object(RESPONSE, vec![("status".into(), part(1, Int(200))), ("headers".into(), part(2, list![])), ("body".into(), part(0, Null))])
        }
        ("JsonResponse", given) if class.trim_start_matches('\\') == JSON_RESPONSE && given.len() <= 3 => {
            let part = |at: usize, other: Value| given.get(at).cloned().unwrap_or(other);
            // Laravel writes an object for no data at all.
            let body = if let None | Some(Null) = given.first() { text("{}") } else { super::rust_backend::php("json_encode($data)", vec![given[0].clone()])? };
            object(JSON_RESPONSE, vec![("status".into(), part(1, Int(200))), ("headers".into(), part(2, list![])), ("body".into(), body)])
        }
        // A tool of a server of laravel/mcp, which a test may give by an object of it.
        (_, []) if crate::factories::MCP.iter().any(|(known, ..)| *known == class.trim_start_matches('\\')) => object(class, Vec::new()),
        // What an agent of laravel/ai asks a tool for: the tool is the application's.
        ("Request", asked) if class.trim_start_matches('\\') == "Laravel\\Ai\\Tools\\Request" && asked.len() <= 1 => {
            object("Laravel\\Ai\\Tools\\Request", vec![("arguments".into(), asked.first().cloned().unwrap_or_else(|| list![]))])
        }
        ("Factory", []) if class.trim_start_matches('\\') == super::facades::HTTP_FACTORY => object(super::facades::HTTP_FACTORY, Vec::new()),
        _ => match jobs::construct(class, args)?.or_else(|| jobs::thrown(class, args)).or_else(|| fixtures::construct(class, args)).map_or_else(|| super::support::construct(class, args), |made| Ok(Some(made)))? {
            Some(value) => value,
            None => return Ok(None),
        },
    }))
}

// --- The application, who acts and the console ------------------------------------------

pub fn application() -> Value {
    object(APPLICATION, Vec::new())
}

fn locale(name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("setLocale", [locale]) => {
            let locale = string(locale)?;
            STATE.with_borrow_mut(|state| state.locale = Some(locale));
            Null
        }
        ("getLocale" | "currentLocale", []) => match STATE.with_borrow(|state| state.locale.clone()).or_else(crate::browser_data::locale) {
            Some(locale) => text(&locale),
            None => text(&current_locale()),
        },
        ("isLocale", [locale]) => Bool(self::locale("getLocale", &[])?.as_ref() == Some(locale)),
        _ => return Ok(None),
    }))
}

/// `app()->environment()`: `testing`, or what `detectEnvironment()` said.
fn environment() -> Value {
    STATE.with_borrow(|state| state.config_set.iter().find(|(key, _)| key == "app.env").map_or_else(|| text("testing"), |(_, name)| name.clone()))
}

/// `resolve(Hasher::class)`: what the facade Hash calls.
pub fn service(name: &str) -> Result<Option<Value>> {
    let Some((_, facade)) = SERVICES.iter().find(|(known, _)| *known == name) else { return Ok(None) };
    Ok(Some(match *facade {
        "auth" => object(AUTH, Vec::new()),
        "config" => super::rust_backend::function("config", Vec::new())?,
        facade => object(name, vec![(FACADE.into(), text(facade))]),
    }))
}

/// The facade that answers for a service that the container gave.
pub fn facade_of(properties: &[(String, Value)]) -> Option<String> {
    properties.iter().find(|(name, _)| name == FACADE).and_then(|(_, facade)| string(facade).ok())
}

/// `app()->build($concrete)`: a new one, whatever is bound in the place of the class itself.
fn build(target: &Value, concrete: &Value) -> Result<Value> {
    if let Callback(_) = concrete {
        return invoke(concrete, vec![target.clone(), list![]]);
    }
    let class = string(concrete)?;
    let name = class.trim_start_matches('\\');
    if !super::doubles::is_bound(name) {
        return super::rust_backend::function("resolve", vec![text(name)]);
    }
    super::doubles::unbound()?;
    match super::language::of_application(name, &[])? {
        Some(made) => Ok(made),
        None => super::language::injected(name, &[])?.ok_or_else(|| format!("needs PHP (app()->build({}) with another one bound in its place)", short(name)).into()),
    }
}

const VIEW: &str = "Illuminate\\View\\View";

/// `view($name, $data)->render()`: the application in Rust renders its own template of that name.
#[cfg(not(php_application))]
fn rendered(name: &str, data: &Value) -> Result<Value> {
    fn has_objects(value: &Value) -> bool {
        match value {
            Array(items) => items.iter().any(|(_, item)| has_objects(item)),
            value => matches!(value, Object(_) | Callback(_)),
        }
    }
    for (key, value) in array_items(data.clone()) {
        if has_objects(&value) {
            return Err(format!("needs PHP (view(\"{name}\") with an object in ${}: the template of the application in Rust takes what its own type gives)", string(&key)?).into());
        }
    }
    super::events::unheard()?;
    app()?;
    if !here(|| laravel::view::exists(name)) {
        return Err(format!("needs PHP (view(\"{name}\"): the application in Rust has no view of that name, nor the helper `view`)").into());
    }
    let mut values = std::collections::BTreeMap::new();
    for (key, value) in array_items(data.clone()) {
        values.insert(string(&key)?, serde_json::from_str::<serde_json::Value>(&super::rust_backend::json_text(&value)?)?);
    }
    here(|| laravel::view::view(name, values).render()).map(|html| text(html.as_str())).map_err(|error| Box::new(Failed(format!("view(\"{name}\") in Rust: {error}"))).into())
}

/// `Auth::guard($guard)` of one that isn't the default. laravel-rust keeps one guard with a session, so who is signed in
/// with another is known only until the application answers a request.
#[cfg(not(php_application))]
fn guard(target: &Value, guard: &str, name: &str, args: &[Value]) -> Result<Value> {
    let signed = STATE.with_borrow(|state| state.guards.iter().find(|(known, _)| known == guard).map(|(_, user)| user.clone()));
    let has_session = crate::app_facts::GUARDS.iter().any(|(known, driver)| *known == guard && *driver == "session");
    let forget = || STATE.with_borrow_mut(|state| state.guards.retain(|(known, _)| known != guard));
    let why = |why: &str| -> Result<Value> { Err(format!("needs PHP (Auth::guard(\"{guard}\")->{name}(){why})").into()) };
    let is_told = !STATE.with_borrow(|state| state.served);
    Ok(match (name, args) {
        ("setUser", [user]) | ("login", [user]) if is_model(user) && (name == "setUser" || has_session) => {
            forget();
            STATE.with_borrow_mut(|state| state.guards.push((guard.to_owned(), user.clone())));
            if name == "login" { Null } else { target.clone() }
        }
        ("forgetUser", []) if is_told => {
            // The session still has who signed in.
            if has_session && signed.is_some() {
                return why(" of a guard with a session");
            }
            forget();
            target.clone()
        }
        ("logout", []) if has_session && is_told => {
            forget();
            Null
        }
        ("user" | "id" | "check" | "guest" | "hasUser", []) => {
            if !is_told {
                return why(" after a request: laravel-rust keeps one guard with a session, which is the default one");
            }
            let key = super::facades::login_key(guard);
            if signed.is_none() && (!has_session || super::facades::session_has(&key)) {
                return why(": who signs in with it is not the test");
            }
            match name {
                "user" => signed.unwrap_or(Null),
                "id" => signed.as_ref().map(self::key).transpose()?.unwrap_or(Null),
                "guest" => Bool(signed.is_none()),
                _ => Bool(signed.is_some()),
            }
        }
        _ => return why(""),
    })
}

/// Before a request: who is signed in with another guard than the default one, as the project puts them in it.
#[cfg(not(php_application))]
pub fn guarded() -> Result<()> {
    for (guard, user) in STATE.with_borrow(|state| state.guards.clone()) {
        let Some(helper) = helper("Auth::guard") else {
            return Err(format!("needs PHP (a request of who is signed in with Auth::guard(\"{guard}\"): laravel-rust's tests sign in the default guard, and a helper `Auth::guard` can sign in another)").into());
        };
        if !helper(vec![text(&guard), user])?.truthy() {
            return Err(format!("needs PHP (a request of who is signed in with Auth::guard(\"{guard}\"), which the helper `Auth::guard` doesn't sign in)").into());
        }
    }
    Ok(())
}

fn who(name: &str, args: &[Value]) -> Result<Value> {
    let actor = match STATE.with_borrow(|state| state.actor.as_ref().map(|(user, _)| user.clone())) {
        None if matches!(name, "user" | "id" | "check" | "guest") => super::facades::remembered()?.filter(|user| *user != Null),
        actor => actor,
    };
    // Only the application knows whom a session of its own has.
    let known = || -> Result<()> {
        if actor.is_some() {
            return Ok(());
        }
        if cfg!(php_application) && STATE.with_borrow(|state| state.requested) {
            return Err(format!("needs PHP (auth()->{name}() after the application signed someone in or out)").into());
        }
        super::facades::untold(name)
    };
    Ok(match (name, args) {
        ("guard", [] | [Null]) => object(AUTH, Vec::new()),
        // The user of the test is the one of these: of another guard, only PHP knows.
        ("guard", [guard]) if matches!(string(guard)?.as_str(), "web" | "sanctum") || read_config("auth.defaults.guard", None).is_ok_and(|default| default == *guard) => object(AUTH, Vec::new()),
        #[cfg(not(php_application))]
        ("guard", [Text(guard)]) if !crate::browser_data::PAGE && crate::app_facts::GUARDS.iter().any(|(name, _)| name.as_bytes() == guard) => object(AUTH, vec![("guard".into(), Text(guard.clone()))]),
        ("guard", [guard]) => return Err(format!("needs PHP (Auth::guard({}))", shown(guard)).into()),
        ("shouldUse", [_]) => Null,
        ("forgetGuards" | "forgetUser", []) => {
            super::facades::forget_guards()?;
            Null
        }
        ("setUser" | "login" | "loginUsingId", [user, ..]) if is_model(user) => {
            acting_as(user.clone(), list!["*"], &Null)?;
            Null
        }
        ("logout" | "logoutCurrentDevice", []) if actor.is_some() || cfg!(not(php_application)) => {
            super::facades::log_out()?;
            Null
        }
        ("getName", []) => text(&super::facades::login_key("web")),
        ("getRecallerName", []) => text(&super::facades::login_key("web").replacen("login", "remember", 1)),
        ("user", []) => {
            known()?;
            actor.unwrap_or(Null)
        }
        ("id", []) => {
            known()?;
            actor.as_ref().map(key).transpose()?.unwrap_or(Null)
        }
        ("check" | "guest", []) => {
            known()?;
            Bool(actor.is_some() == (name == "check"))
        }
        _ => return Err(format!("needs PHP (auth()->{name}())").into()),
    })
}

fn pending(command: &Value, arguments: &Value) -> Value {
    object(COMMAND, vec![("command".into(), command.clone()), ("arguments".into(), arguments.clone()), ("expects".into(), list![])])
}

/// The words of a command, as Symfony's StringInput reads them: a quote that isn't closed is a letter. A command with a
/// backslash doesn't come here.
#[cfg(not(php_application))]
fn words(command: &str) -> Vec<String> {
    let (mut words, mut word) = (Vec::new(), None::<String>);
    let mut rest = command;
    while let Some(letter) = rest.chars().next() {
        rest = &rest[letter.len_utf8()..];
        if letter.is_ascii_whitespace() {
            words.extend(word.take());
            continue;
        }
        let word = word.get_or_insert_default();
        match rest.split_once(letter).filter(|_| matches!(letter, '"' | '\'')) {
            Some((inside, after)) => {
                word.push_str(inside);
                rest = after;
            }
            None => word.push(letter),
        }
    }
    words.extend(word);
    words
}

#[cfg(not(php_application))]
pub fn run_command(command: &Value, arguments: &Value, answers: &[(String, Value, Value)]) -> Result<(i64, String)> {
    use laravel::testing::MakesConsoleRequests;
    events::unheard()?;
    let _turn = Turn::of_application();
    let mut command = string(command)?;
    if command.contains('\\') {
        // Laravel runs it by the name that the class says.
        let found = crate::factories::COMMANDS.iter().find(|(class, _)| *class == command.trim_start_matches('\\'));
        let (_, name) = found.ok_or_else(|| format!("needs PHP (the command {}, by its class)", short(&command)))?;
        command = (*name).to_owned();
    }
    // The values that config([...]) set, as before a request.
    if let Err(restart) = configured() {
        raise(restart);
    }
    // A command of a package that the application in Rust has otherwise, `artisan model:prune`: the helper gets its
    // arguments and gives the exit code.
    if let Some(helper) = helper(&format!("artisan {command}")) {
        let code = int_of(&helper(vec![arguments.clone()])?)?;
        STATE.with_borrow_mut(|state| (state.output, state.hides_output, state.requested) = (String::new(), true, true));
        return Ok((code, String::new()));
    }
    // A command of laravel-rust begins outside of any transaction, so it would wait for that of the test.
    let is_open = wait(async { laravel_core::db::callbacks::current().is_some() });
    if is_open && !super::connections::is_shared() {
        return Err(again_with(super::connections::SHARED, Bool(true)));
    }
    let mut line = words(&command);
    for (name, value) in array_items(arguments.clone()) {
        let name = string(&name)?;
        let values = if let Array(items) = value { items.into_iter().map(|(_, item)| item).collect() } else { vec![value] };
        for value in values {
            match (&value, name.starts_with('-')) {
                (Bool(false), true) | (Null, false) => {}
                // An option that comes without its value.
                (Null, true) => line.push(name.clone()),
                (Bool(true), true) => line.push(name.clone()),
                (value, true) => line.push(format!("{name}={}", string(value)?)),
                (value, false) => line.push(string(value)?),
            }
        }
    }
    let mut run = app()?.command_args(line.clone());
    for (kind, question, answer) in answers {
        run = match kind.as_str() {
            "expectsConfirmation" => run.expects_confirmation(string(question)?, string(answer)?.eq_ignore_ascii_case("yes")),
            _ => run.expects_question(string(question)?, string(answer)?),
        };
    }
    let reported = super::facades::reported_count();
    let unknown = |said: &str| said.contains("unrecognized subcommand") || said.contains("unknown command");
    let absent = |said: &str| unknown(said) || said.contains("unexpected argument");
    // The test needs nothing of PHP to run a command that the application doesn't have yet.
    let lacks = |said: &str| -> Box<dyn std::error::Error> {
        let first = said.lines().next().unwrap_or_default();
        if unknown(said) {
            return Box::new(Failed(format!("{NO_COMMAND} `{}`, which the application in PHP has", line.first().map_or("", String::as_str))));
        }
        format!("needs PHP (the command `{}` of the application in Rust takes other arguments: {first})", line.join(" ")).into()
    };
    // A command that isn't there asks nothing either, and what the test awaits it to ask ends the case before its answer.
    let done = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wait(std::future::IntoFuture::into_future(run)))) {
        Ok(done) => done,
        Err(unmet) => {
            let said = unmet.downcast_ref::<String>().cloned().unwrap_or_default();
            match said.lines().find(|line| absent(line)) {
                Some(line) => return Err(lacks(line)),
                None => std::panic::resume_unwind(unmet),
            }
        }
    };
    events::heard()?;
    let said = format!("{}{}", done.output(), done.error_output());
    if done.exit_code() != 0 && absent(&said) {
        return Err(lacks(&said));
    }
    if is_open && done.exit_code() != 0 && said.contains("couldn't acquire a connection") {
        return Err(format!("needs PHP (the command `{}` inside a transaction that only the application can join)", line.join(" ")).into());
    }
    STATE.with_borrow_mut(|state| (state.output, state.hides_output, state.requested) = (said.clone(), false, true));
    // The error that ends a command reaches the test in PHP: of these, a constraint that a row breaks has its exception.
    if done.exit_code() != 0 {
        for message in super::facades::reported_after(reported) {
            let is_the_end = message.lines().next().is_some_and(|line| done.error_output().contains(line));
            let thrown = super::data::database_error(laravel::Error::msg(message));
            if is_the_end && thrown.is::<ServiceException>() {
                return Err(thrown);
            }
        }
    }
    Ok((i64::from(done.exit_code()), said))
}

#[cfg(php_application)]
pub fn run_command(command: &Value, _: &Value, _: &[(String, Value, Value)]) -> Result<(i64, String)> {
    Err(format!("needs PHP (the command {} of the application in PHP)", shown(command)).into())
}

fn command(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    if !matches!(name, "run" | "execute") {
        let mut expects = property(properties, "expects").clone();
        expects.push_item(list![name, list_of(args.iter().cloned())])?;
        set_property(target, "expects", expects);
        return Ok(target.clone());
    }
    let expects: Vec<(String, Vec<Value>)> = array_items(property(properties, "expects").clone())
        .into_iter()
        .map(|(_, expect)| {
            let parts = array_items(expect);
            Ok((string(&parts[0].1)?, array_items(parts[1].1.clone()).into_iter().map(|(_, arg)| arg).collect()))
        })
        .collect::<Result<_>>()?;
    let named = string(property(properties, "command"))?;
    let of_code = |name: &str| matches!(name, "assertSuccessful" | "assertOk" | "assertFailed" | "assertExitCode" | "assertNotExitCode");
    if let Some((name, _)) = expects.iter().find(|(name, _)| !of_code(name)).filter(|_| helper(&format!("artisan {named}")).is_some()) {
        return Err(format!("needs PHP (->{name}() of the command {named}, whose helper gives only its exit code)").into());
    }
    let answers: Vec<(String, Value, Value)> = expects
        .iter()
        .filter(|(name, _)| matches!(name.as_str(), "expectsQuestion" | "expectsConfirmation"))
        .map(|(name, args)| (name.clone(), args.first().cloned().unwrap_or(Null), args.get(1).cloned().unwrap_or_else(|| text("no"))))
        .collect();
    let (code, output) = run_command(property(properties, "command"), property(properties, "arguments"), &answers)?;
    // The console in Rust folds no lines, and the one in PHP folds those of a test as wide as they are.
    let printed: Vec<&str> = output.lines().map(str::trim_end).collect();
    // PHP expects each line once, and one after the other.
    let mut after = 0;
    let lines: Vec<String> = expects.iter().filter(|(name, args)| name == "expectsOutput" && args.len() == 1).map(|(_, args)| string(&args[0])).collect::<Result<_>>()?;
    for line in &lines {
        let wanted: Vec<&str> = line.trim_end().split('\n').map(str::trim_end).collect();
        let found = |from: usize| (from..printed.len()).find(|at| printed[*at..].starts_with(&wanted));
        after = match found(after) {
            Some(at) => at + wanted.len(),
            None if found(0).is_some() => return failed(format!("Output {line:?} was not printed after the one before, or not as many times: {output}")),
            None => return failed(format!("Output {line:?} was not printed: {output}")),
        };
        let times = lines.iter().filter(|other| *other == line).count();
        if !line.trim().is_empty() && wanted.len() == 1 && printed.iter().filter(|said| **said == wanted[0]).count() > times {
            return failed(format!("Output {line:?} was printed more than {times} times: {output}"));
        }
    }
    for (name, args) in expects {
        match (name.as_str(), args.as_slice()) {
            ("expectsQuestion" | "expectsConfirmation", _) => {}
            ("assertSuccessful" | "assertOk", []) if code != 0 => return failed(format!("Expected status code 0 but received {code}: {output}")),
            ("assertFailed", []) if code == 0 => return failed(format!("Expected a failure of the command: {output}")),
            ("assertSuccessful" | "assertOk" | "assertFailed", []) => {}
            ("assertExitCode", [wanted]) if *wanted != Int(code) => return failed(format!("Expected status code {} but received {code}: {output}", shown(wanted))),
            ("assertNotExitCode", [wanted]) if *wanted == Int(code) => return failed(format!("Unexpected status code [{code}] was received.")),
            ("assertExitCode" | "assertNotExitCode", [_]) => {}
            ("expectsOutput", []) if output.trim().is_empty() => return failed("Output was expected and there was none."),
            ("doesntExpectOutput", [line]) if printed.contains(&string(line)?.trim_end()) => return failed(format!("Output {} was printed: {output}", shown(line))),
            ("expectsOutputToContain", [part]) if !output.contains(&string(part)?) => return failed(format!("Output does not contain {}: {output}", shown(part))),
            ("doesntExpectOutput", []) if !output.trim().is_empty() => return failed(format!("Output was printed: {output}")),
            ("doesntExpectOutputToContain", [part]) if output.contains(&string(part)?) => return failed(format!("Output contains {}: {output}", shown(part))),
            ("expectsTable", [headers, rows]) => {
                if let Some(row) = super::answers::missing_row(&output, headers, rows)? {
                    return failed(format!("Output has no table with the row {row:?}: {output}"));
                }
            }
            ("expectsOutput" | "expectsOutputToContain" | "doesntExpectOutput" | "doesntExpectOutputToContain", _) => {}
            (other, _) => return Err(format!("->{other}() of a command").into()),
        }
    }
    Ok(Int(code))
}

const CONTEXT: &str = "Illuminate\\Support\\Facades\\Context";

/// Laravel's `Context`: what the test and the listeners that it runs keep there, and apart what they hide.
fn context(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let (name, hidden) = match name.strip_suffix("Hidden") {
        Some(name) => (name, 1),
        None => (name, 0),
    };
    let get = |key: &str| {
        let found = STATE.with_borrow(|state| state.context[hidden].iter().find(|(name, _)| name == key).map(|(_, value)| value.clone()));
        // The application in PHP keeps its own in the same place.
        if found.is_none() && STATE.with_borrow(|state| state.ran) {
            return Err(Box::<dyn std::error::Error>::from(format!("needs PHP (Context::get('{key}') after the application ran, which may have kept it)")));
        }
        Ok(found)
    };
    let put = |key: String, value: Value| {
        STATE.with_borrow_mut(|state| match state.context[hidden].iter_mut().find(|(name, _)| *name == key) {
            Some((_, own)) => *own = value,
            None => state.context[hidden].push((key, value)),
        });
    };
    let forget = |keys: &Value| -> Result<()> {
        let keys: Vec<String> = match keys {
            Array(keys) => keys.iter().map(|(_, key)| string(key)).collect::<Result<_>>()?,
            key => vec![string(key)?],
        };
        STATE.with_borrow_mut(|state| state.context[hidden].retain(|(name, _)| !keys.contains(name)));
        Ok(())
    };
    let or = |default: Option<&Value>| match default {
        Some(function @ Callback(_)) => invoke(function, Vec::new()),
        default => Ok(default.cloned().unwrap_or(Null)),
    };
    let kept = || object("Illuminate\\Log\\Context\\Repository", Vec::new());
    Ok(Some(match (name, args) {
        ("get", [key, default @ ..]) if default.len() <= 1 => match get(&string(key)?)? {
            // `??` takes null for nothing.
            None | Some(Null) => or(default.first())?,
            Some(value) => value,
        },
        ("pull", [key, default @ ..]) if default.len() <= 1 => {
            let found = get(&string(key)?)?;
            forget(key)?;
            match found {
                None | Some(Null) => or(default.first())?,
                Some(value) => value,
            }
        }
        ("has", [key]) => Bool(get(&string(key)?)?.is_some()),
        ("missing", [key]) => Bool(get(&string(key)?)?.is_none()),
        ("add", [Array(values)]) => {
            for (key, value) in values {
                put(string(key)?, value.clone());
            }
            kept()
        }
        ("add", [key]) => {
            put(string(key)?, Null);
            kept()
        }
        ("add", [key, value]) => {
            put(string(key)?, value.clone());
            kept()
        }
        ("addIf", [key, value]) => {
            let key = string(key)?;
            if get(&key)?.is_none() {
                put(key, value.clone());
            }
            kept()
        }
        ("forget", [keys]) => {
            forget(keys)?;
            kept()
        }
        _ => return Err(format!("needs PHP (Context::{name}())").into()),
    }))
}

pub fn static_call_of(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if crate::factories::MCP_SERVERS.iter().any(|(server, _)| *server == class.trim_start_matches('\\')) {
        let server = object(mcp::PENDING, vec![("server".into(), text(class.trim_start_matches('\\'))), ("user".into(), Null)]);
        return mcp::pending(&server, name, args).map(Some);
    }
    if let Some(value) = jobs::static_call(class, name, args)? {
        return Ok(Some(value));
    }
    if let Some(value) = fixtures::static_call_of(class, name, args)? {
        return Ok(Some(value));
    }
    if let Some(value) = super::support::static_call(class, name, args)? {
        return Ok(Some(value));
    }
    Ok(Some(match (facade(class), name, args) {
        ("Context", ..) if class.trim_start_matches('\\') == CONTEXT => return context(name, args),
        ("JsonApi", "server", [name @ Text(_)]) if class.trim_start_matches('\\') == "LaravelJsonApi\\Core\\Facades\\JsonApi" => resources::server(name)?,
        ("UploadedFile", "fake", []) => object(FILES, Vec::new()),
        ("Request", "create", [uri, rest @ ..]) if class.trim_start_matches('\\') == REQUEST && rest.len() <= 6 => super::forms::request(&std::iter::once(uri).chain(rest).cloned().collect::<Vec<_>>())?,
        ("UploadedFile" | "File", "image", args) => factory("image", args)?,
        ("File", "create", args) => factory("create", args)?,
        ("App", "setLocale" | "getLocale" | "currentLocale" | "isLocale", args) => return locale(name, args),
        ("App", "environment" | "runningUnitTests" | "isProduction" | "isLocal", args) => return method_of(&application(), APPLICATION, &[], name, args),
        ("Auth", name, args) => who(name, args)?,
        // `Artisan::shouldReceive()`: what the double doesn't answer isn't run either.
        ("Artisan", ..) if super::doubles::resolved(class).is_some_and(|one| super::doubles::is_double(&one)) => return Ok(None),
        ("Artisan", "call", [command, rest @ ..]) if rest.len() <= 1 => Int(run_command(command, rest.first().unwrap_or(&list![]), &[])?.0),
        ("Artisan", "output", []) if STATE.with_borrow(|state| state.hides_output) => {
            return Err("needs PHP (Artisan::output() of a command whose helper gives only its exit code)".into());
        }
        ("Artisan", "output", []) => text(&STATE.with_borrow(|state| state.output.clone())),
        ("FixtureBuffer", "start", []) => return function("ob_start", args),
        ("FixtureBuffer", "output", [encoder, image, options @ ..]) => {
            invoke(encoder, std::iter::once(image.clone()).chain(options.iter().cloned()).collect())?
        }
        // Sanctum's: `id|text` by its key, and any other text by its hash.
        (_, "findToken", [token]) if class.trim_start_matches('\\') == crate::factories::TOKEN_MODEL => {
            let token = string(token)?;
            let (id, plain) = token.split_once('|').map_or((None, token.as_str()), |(id, plain)| (Some(id), plain));
            let hash = text(&sha256_hex(plain.as_bytes()));
            let mut query = super::rust_backend::static_call(class, "query", Vec::new())?;
            query = super::data::query_method(&query, "where", &[text("token"), hash])?;
            if let Some(id) = id {
                query = super::data::query_method(&query, "whereKey", &[text(id)])?;
            }
            super::data::query_method(&query, "first", &[])?
        }
        ("FixtureBuffer", "take", []) => return function("ob_get_clean", args),
        ("Collection", "times", [count, function @ Callback(_)]) => {
            Array((1..=int_of(count)?).map(|index| Ok((Int(index - 1), invoke(function, vec![Int(index)])?))).collect::<Result<_>>()?)
        }
        ("Schema", "getTableListing", args) if args.len() <= 2 => {
            let schemas = match args.first() {
                None => Vec::new(),
                Some(schema) if !schema.truthy() => Vec::new(),
                Some(Array(schemas)) => schemas.iter().map(|(_, schema)| string(schema)).collect::<Result<_>>()?,
                Some(schema) => vec![string(schema)?],
            };
            list_of(super::data::table_names(&schemas, args.get(1).is_none_or(Value::truthy))?)
        }
        ("Schema", "hasTable", [table]) => Bool(super::data::has_table(&string(table)?)?),
        ("Schema", "hasColumn", [table, column]) => {
            let table = string(table)?;
            Bool(super::data::has_table(&table)? && super::data::table_columns(&table)?.contains(&string(column)?))
        }
        ("Schema", "hasColumns", [table, Array(columns)]) => {
            let known = super::data::table_columns(&string(table)?)?;
            Bool(columns.iter().all(|(_, column)| string(column).is_ok_and(|column| known.contains(&column))))
        }
        // What PHP keeps as a value the application in Rust may keep as a lock, which a flush leaves: the project says so.
        ("Cache", "flush", []) if helper("Cache::flush").is_some() => return helper("Cache::flush").ok_or("a helper")?(Vec::new()).map(Some),
        ("Cache", "flush", []) if cfg!(not(php_application)) => {
            app()?;
            wait(laravel::cache::flush()).map_err(|error| format!("Cache::flush(): {error:#}"))?;
            Bool(true)
        }
        // The application in Rust has one store of its test, which is the one that the configuration of PHP's names.
        ("Cache", "store" | "driver", [] | [Null]) if cfg!(not(php_application)) => object(STORE, Vec::new()),
        ("Cache", "store" | "driver", [name]) if cfg!(not(php_application)) => match read_config("cache.default", None)? {
            default if default == *name => object(STORE, Vec::new()),
            _ => return Err(format!("needs PHP (Cache::store({}): not the store of the test)", shown(name)).into()),
        },
        ("Cache", "has", [key]) if cfg!(not(php_application)) => {
            app()?;
            Bool(wait(laravel::cache::has(&string(key)?)).map_err(|error| format!("Cache::has(): {error:#}"))?)
        }
        ("Cache", "missing", [key]) if cfg!(not(php_application)) => {
            app()?;
            Bool(!wait(laravel::cache::has(&string(key)?)).map_err(|error| format!("Cache::missing(): {error:#}"))?)
        }
        #[cfg(not(php_application))]
        ("Cache", "get" | "pull", [key, rest @ ..]) if rest.len() <= 1 => super::caches::get(name, key, rest.first())?,
        #[cfg(not(php_application))]
        ("Cache", "put" | "set" | "add", [key, value, rest @ ..]) if rest.len() <= 1 && !matches!(key, Array(_)) => super::caches::put(name, key, value, rest.first())?,
        #[cfg(not(php_application))]
        ("Cache", "forever", [key, value]) => super::caches::put(name, key, value, None)?,
        #[cfg(not(php_application))]
        ("Cache", "remember", [key, ttl, made @ Callback(_)]) => super::caches::remember(key, Some(ttl), made)?,
        #[cfg(not(php_application))]
        ("Cache", "rememberForever" | "sear", [key, made @ Callback(_)]) => super::caches::remember(key, None, made)?,
        ("Cache", "forget" | "delete", [key]) if cfg!(not(php_application)) => {
            app()?;
            Bool(wait(laravel::cache::forget(&string(key)?)).map_err(|error| format!("Cache::forget(): {error:#}"))?)
        }
        ("Limit", "none", []) if class.trim_start_matches('\\') == LIMIT => object(UNLIMITED, Vec::new()),
        // The limiters of the application in Rust are in its code. Without a limit the test only sees that no request is
        // refused, and that no header tells of one: when it sees something else, PHP runs it.
        ("RateLimiter", "for", [Text(limiter), limit @ Callback(_)]) if cfg!(not(php_application)) => {
            let limiter = String::from_utf8_lossy(limiter);
            if !plain_object(&invoke(limit, Vec::new())?).is_some_and(|(class, _)| class == UNLIMITED) {
                return Err(format!("needs PHP (RateLimiter::for('{limiter}') with a limit: the application in Rust has its own)").into());
            }
            skip(format!("RateLimiter::for('{limiter}') without a limit: the application in Rust keeps its own"));
            STATE.with_borrow_mut(|state| state.unlimited = true);
            Null
        }
        // The key of a named limiter is a hash in PHP, and another one in the application in Rust.
        ("RateLimiter", "clear", [key]) if cfg!(not(php_application)) => {
            let key = string(key)?;
            if key.len() == 32 && key.bytes().all(|letter| letter.is_ascii_hexdigit()) {
                return Err("needs PHP (RateLimiter::clear() of the key of a named limiter)".into());
            }
            wait(laravel::rate_limit::clear(&key)).map_err(|error| format!("RateLimiter::clear(): {error:#}"))?;
            Null
        }
        // The locks of the store that the application in Rust locks in.
        ("Cache", "lock", [name, rest @ ..]) if rest.len() <= 1 && cfg!(not(php_application)) => {
            app()?;
            #[cfg(rust_data)]
            if super::jobs::locks_apart(&string(name)?) {
                return Err("needs PHP (Cache::lock() of a unique job, whose lock laravel-rust's fake keeps apart)".into());
            }
            // One without its seconds never ends in PHP: none of a test lives for a day.
            let seconds = match rest.first().map(int_of).transpose()? {
                None | Some(0) => 86_400,
                Some(seconds) => seconds,
            };
            let ttl = laravel::time::SignedDuration::from_secs(seconds);
            let lock = laravel::cache::lock(&string(name)?, ttl).map_err(|error| format!("Cache::lock(): {error:#}"))?;
            lock_of(lock)
        }
        ("DB", "listen", [listener @ Callback(_)]) => {
            queries()?;
            listen()?;
            STATE.with_borrow_mut(|state| state.query_listeners.push(listener.clone()));
            STATE.with_borrow(|state| state.listened.0.store(true, std::sync::atomic::Ordering::Relaxed));
            Null
        }
        ("DB", "enableQueryLog", []) => {
            queries()?;
            listen()?;
            STATE.with_borrow_mut(|state| (state.logs_queries, _) = (true, state.query_log.get_or_insert_with(Vec::new)));
            STATE.with_borrow(|state| state.listened.0.store(true, std::sync::atomic::Ordering::Relaxed));
            Null
        }
        ("DB", "disableQueryLog", []) => {
            queries()?;
            STATE.with_borrow_mut(|state| state.logs_queries = false);
            STATE.with_borrow(|state| state.listened.0.store(!state.query_listeners.is_empty(), std::sync::atomic::Ordering::Relaxed));
            Null
        }
        ("DB", "flushQueryLog", []) => {
            queries()?;
            STATE.with_borrow_mut(|state| state.query_log = state.query_log.take().map(|_| Vec::new()));
            Null
        }
        ("DB", "getQueryLog", []) => {
            queries()?;
            list_of(STATE.with_borrow(|state| state.query_log.clone().unwrap_or_default()))
        }
        ("Assert", name, args) => return assertion(name, args),
        _ => return Ok(None),
    }))
}

fn assertion(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let holds = match (name, args) {
        ("assertStringContainsString", [needle, value, ..]) => text(&string(value)?).check("toContain", &text(&string(needle)?))?,
        ("assertStringNotContainsString", [needle, value, ..]) => !string(value)?.contains(&string(needle)?),
        ("assertStringStartsWith", [start, value, ..]) => text(&string(value)?).check("toStartWith", &text(&string(start)?))?,
        ("assertStringEndsWith", [end, value, ..]) => text(&string(value)?).check("toEndWith", &text(&string(end)?))?,
        ("assertSame", [expected, actual, ..]) => expected == actual,
        ("assertNotSame", [expected, actual, ..]) => expected != actual,
        ("assertEquals", [expected, actual, ..]) => equal(expected, actual)?,
        ("assertNotEquals", [expected, actual, ..]) => !equal(expected, actual)?,
        ("assertTrue", [value, ..]) => *value == Bool(true),
        ("assertFalse", [value, ..]) => *value == Bool(false),
        ("assertNull", [value, ..]) => *value == Null,
        ("assertNotNull", [value, ..]) => *value != Null,
        ("assertCount", [count, Array(items), ..]) => *count == Int(items.len() as i64),
        ("assertSameSize", [Array(expected), Array(actual), ..]) => expected.len() == actual.len(),
        ("assertNotSameSize", [Array(expected), Array(actual), ..]) => expected.len() != actual.len(),
        ("assertObjectHasProperty" | "assertObjectNotHasProperty", [property, target, ..]) if plain_object(target).is_some_and(|(class, _)| class == "stdClass") => {
            let property = string(property)?;
            plain_object(target).is_some_and(|(_, properties)| properties.iter().any(|(name, _)| *name == property)) == (name == "assertObjectHasProperty")
        }
        ("assertArrayHasKey" | "assertArrayNotHasKey", [key, array @ Array(_), ..]) => super::entry(array, key)?.is_some() == (name == "assertArrayHasKey"),
        ("assertContains", [needle, Array(items), ..]) => items.iter().any(|(_, item)| item == needle),
        ("assertNotContains", [needle, Array(items), ..]) => !items.iter().any(|(_, item)| item == needle),
        ("fail", args) => return failed(args.first().map(string).transpose()?.unwrap_or_default()),
        _ => return Ok(None),
    };
    if holds { Ok(Some(Null)) } else { failed(format!("{name}({})", args.iter().map(shown).collect::<Vec<_>>().join(", "))) }
}

const SEQUENCE: &str = "Illuminate\\Http\\Client\\ResponseSequence";
const CLIENT_RESPONSE: &str = "Illuminate\\Http\\Client\\Response";

type Answers = std::sync::Arc<std::sync::Mutex<(std::collections::VecDeque<laravel::http::client::FakeHandler>, Option<Value>)>>;

thread_local! {
    static SEQUENCES: std::cell::RefCell<Vec<Answers>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `Http::sequence()`.
pub fn sequence(given: &[Value]) -> Result<Value> {
    let index = SEQUENCES.with_borrow_mut(|all| {
        all.push(Answers::default());
        all.len() - 1
    });
    let sequence = object(SEQUENCE, vec![("index".into(), Int(index as i64))]);
    for answer in given {
        sequence_method(&sequence, "pushResponse", std::slice::from_ref(answer))?;
    }
    Ok(sequence)
}

fn answers(sequence: &Value) -> Option<Answers> {
    let (class, properties) = plain_object(sequence)?;
    let index = int_of(property(&properties, "index")).ok()? as usize;
    (class == SEQUENCE).then(|| SEQUENCES.with_borrow(|all| all.get(index).cloned())).flatten()
}

/// What gives the answers of a sequence one by one. An empty one fails to answer, as PHP's throws.
pub fn next_answer(sequence: &Value) -> Option<impl Fn() -> laravel::http::client::FakeHandler + Send + Sync + 'static> {
    let answers = answers(sequence)?;
    let failures = connection_failures();
    Some(move || {
        let mut answers = locked(&answers);
        let last = |last: &Value| match facades::failed_reason(last) {
            Some(reason) => Some(super::failing(reason, failures.clone())),
            None => http_handler(last).ok(),
        };
        let next = answers.0.pop_front();
        next.or_else(|| answers.1.as_ref().and_then(last)).unwrap_or_else(|| super::failing(None, failures.clone()))
    })
}

fn sequence_method(target: &Value, name: &str, args: &[Value]) -> Result<Value> {
    let answers = answers(target).ok_or("a sequence")?;
    let answer = |body: Value, status: Value, headers: Value| array!["__http_response" => list![body, status, headers]];
    let or = |index: usize, other: Value| args.get(index).cloned().unwrap_or(other);
    let next = match name {
        "push" => http_handler(&answer(or(0, text("")), or(1, Int(200)), or(2, list![])))?,
        "pushStatus" => http_handler(&answer(text(""), or(0, Int(200)), or(1, list![])))?,
        "pushResponse" => http_handler(&or(0, Null))?,
        "pushFailedConnection" => http_handler(&facades::static_call("Http", "failedConnection", args)?.ok_or("->pushFailedConnection() of a sequence of answers")?)?,
        "whenEmpty" | "dontFailWhenEmpty" => {
            locked(&answers).1 = Some(or(0, answer(text(""), Int(200), list![])));
            return Ok(target.clone());
        }
        "isEmpty" => return Ok(Bool(locked(&answers).0.is_empty())),
        _ => return Err(format!("->{name}() of a sequence of answers").into()),
    };
    locked(&answers).0.push_back(next);
    Ok(target.clone())
}

const REFLECTED: &str = "ReflectionClass";
const REFLECTED_METHOD: &str = "ReflectionMethod";
const LOCK: &str = "Illuminate\\Cache\\Lock";

/// A lock as the test has it, also for a helper whose PHP gives one that the application in Rust makes.
pub fn lock_of(lock: laravel::cache::Lock) -> Value {
    LOCKS.with_borrow_mut(|locks| {
        locks.push(lock);
        object(LOCK, vec![("index".into(), Int(locks.len() as i64 - 1))])
    })
}
pub const STORE: &str = "Illuminate\\Cache\\Repository";

thread_local! {
    static LOCKS: std::cell::RefCell<Vec<laravel::cache::Lock>> = const { std::cell::RefCell::new(Vec::new()) };
}

const EQUAL: &str = "PHPUnit\\Framework\\Constraint\\IsEqual";
const CANONICALIZING: &str = "PHPUnit\\Framework\\Constraint\\IsEqualCanonicalizing";

/// `==` with the numbers no further apart than the delta, at every depth. PHPUnit compares two texts as texts.
fn near(a: &Value, b: &Value, delta: f64) -> Result<bool> {
    let number = |value: &Value| match value {
        Int(_) | Float(_) => value.number().ok(),
        Text(text) => std::str::from_utf8(text).ok().and_then(|text| text.trim().parse::<f64>().ok()).filter(|number| number.is_finite()),
        _ => None,
    };
    comparable(a, b)?;
    match (a, b) {
        (Array(items), Array(others)) if items.len() == others.len() => items.iter().try_fold(true, |same, (key, item)| {
            let other = others.iter().find(|(name, _)| name == key).map(|(_, other)| near(item, other, delta));
            Ok(same && other.transpose()?.unwrap_or(false))
        }),
        (Text(_), Text(_)) => equal(a, b),
        _ => match (number(a), number(b)) {
            (Some(one), Some(other)) => Ok((one - other).abs() <= delta || equal(a, b)?),
            _ => equal(a, b),
        },
    }
}

pub const CLIENT: &str = "Illuminate\\Http\\Client\\Factory";
const ROUTE: &str = "Illuminate\\Routing\\Route";
const REQUEST: &str = "Illuminate\\Http\\Request";

/// The parameters that a path has of `/users/{user}`; none when it isn't of that address.
fn path_parameters(uri: &str, path: &str) -> Option<Vec<(Value, Value)>> {
    let (uri, path) = (uri.trim_matches('/').split('/'), path.trim_matches('/').split('/'));
    if uri.clone().count() != path.clone().count() {
        return None;
    }
    let mut parameters = Vec::new();
    for (wanted, part) in uri.zip(path) {
        match wanted.strip_prefix('{').and_then(|name| name.strip_suffix('}')) {
            Some(name) if name.ends_with('?') || name.contains(':') => return None,
            Some(name) => parameters.push((text(name), text(part))),
            None if wanted == part && !wanted.contains('{') => {}
            None => return None,
        }
    }
    Some(parameters)
}

/// `new ReflectionMethod($class, 'name')`.
pub fn reflected_method(class: Value, name: &Value) -> Value {
    object(REFLECTED_METHOD, vec![("class".into(), class), ("name".into(), name.clone())])
}


pub fn method_of(target: &Value, class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some(value) = jobs::method(target, class, properties, name, args)? {
        return Ok(Some(value));
    }
    if let Some(value) = fixtures::method_of(target, class, properties, name, args)? {
        return Ok(Some(value));
    }
    if let Some(value) = super::support::method_of(target, class, properties, name, args)? {
        return Ok(Some(value));
    }
    Ok(Some(match class {
        RESPONSE | JSON_RESPONSE => match (name, args) {
            ("getStatusCode" | "status", []) => property(properties, "status").clone(),
            ("getData", [] | [Bool(_)]) if class == JSON_RESPONSE => {
                let arrays = args.first().cloned().unwrap_or(Bool(false));
                let data = super::rust_backend::php("json_decode($body, $arrays)", vec![property(properties, "body").clone(), arrays])?;
                #[cfg(rust_data)]
                super::data::objects::listed_by_helper(&data);
                data
            }
            ("getContent", []) => match property(properties, "body") {
                Null => text(""),
                body => body.clone(),
            },
            _ => return Ok(None),
        },
        // What Http::recorded() has of an answer.
        CLIENT_RESPONSE => {
            let status = int_of(property(properties, "status"))?;
            let decoded = || -> Result<Value> { Ok(parse_json(&bytes_of(property(properties, "body"))?).unwrap_or(Null)) };
            match (name, args) {
                ("status", []) => Int(status),
                ("body", []) => property(properties, "body").clone(),
                ("json", [] | [Null]) => decoded()?,
                ("json", [key, rest @ ..]) if rest.len() <= 1 => super::function("data_get", vec![decoded()?, key.clone(), rest.first().cloned().unwrap_or(Null)])?,
                ("ok", []) => Bool(status == 200),
                ("successful", []) => Bool((200..300).contains(&status)),
                ("failed", []) => Bool(status >= 400),
                ("header", [name]) => {
                    let name = string(name)?;
                    let headers = array_items(property(properties, "headers").clone());
                    let line = headers.into_iter().find(|(known, _)| string(known).is_ok_and(|known| known.eq_ignore_ascii_case(&name)));
                    line.map_or_else(|| text(""), |(_, line)| line)
                }
                _ => return Err(format!("needs PHP (->{name}() of a response of the HTTP client)").into()),
            }
        }
        // One that the test made: `new Route('GET', '/users/{user}', [])`.
        ROUTE => {
            let mut parameters = array_items(property(properties, "parameters").clone());
            match (name, args) {
                ("bind", [request]) => {
                    let path = string(&super::rust_backend::method(request, &Expr::Literal(Null), "path", Vec::new())?)?;
                    parameters = path_parameters(&string(property(properties, "uri"))?, &path).ok_or("needs PHP (->bind() of a route to a request of another address)")?;
                }
                ("setParameter", [name, value]) => {
                    parameters.retain(|(known, _)| known != name);
                    parameters.push((name.clone(), value.clone()));
                }
                _ => return Ok(None),
            }
            super::rust_backend::set_property(target, "parameters", Array(parameters));
            target.clone()
        }
        FILES => factory(name, args)?,
        SEQUENCE => sequence_method(target, name, args)?,
        EQUAL => match (name, args) {
            ("evaluate", [value, rest @ ..]) => {
                let (wanted, delta) = (property(properties, "wanted"), property(properties, "delta").number()?);
                let holds = near(wanted, value, delta)?;
                if !holds && !rest.get(1).is_some_and(Value::truthy) {
                    return failed(format!("{} is not equal to {}", shown(value), shown(wanted)));
                }
                Bool(holds)
            }
            _ => return Ok(None),
        },
        LOCK => {
            let index = int_of(property(properties, "index"))? as usize;
            let lock = LOCKS.with_borrow(|locks| locks.get(index).cloned()).ok_or("a lock")?;
            let done = match (name, args) {
                ("get" | "acquire", []) => wait(lock.acquire()),
                ("release", []) => wait(lock.release()),
                ("forceRelease", []) => wait(lock.force_release()).map(|()| true),
                ("owner", []) => return Ok(Some(text(lock.owner()))),
                ("get", [function @ Callback(_)]) => {
                    if !wait(lock.acquire()).map_err(|error| format!("Cache::lock(): {error:#}"))? {
                        return Ok(Some(Bool(false)));
                    }
                    let answer = invoke(function, Vec::new());
                    wait(lock.release()).map_err(|error| format!("Cache::lock(): {error:#}"))?;
                    return answer.map(Some);
                }
                _ => return Err(format!("->{name}() of a lock").into()),
            };
            Bool(done.map_err(|error| format!("Cache::lock(): {error:#}"))?)
        }
        REFLECTED => match (name, args) {
            ("newInstanceWithoutConstructor", []) => language::of_application(&string(property(properties, "name"))?, &[])?.ok_or_else(|| format!("needs PHP (an object of {})", shown(property(properties, "name"))))?,
            ("getMethod", [method @ Text(_)]) => {
                let of = plain_object(property(properties, "object")).map(|(class, _)| text(&class));
                reflected_method(of.unwrap_or_else(|| property(properties, "name").clone()), method)
            }
            _ => return Ok(None),
        },
        // A method that is private in PHP: the project says which function of the application it is.
        REFLECTED_METHOD => match (name, args) {
            ("setAccessible", [_]) => Null,
            ("invokeArgs", [on]) => return method_of(target, class, properties, "invoke", std::slice::from_ref(on)),
            // A text key is the name of a parameter.
            ("invokeArgs", [on, Array(given)]) if given.iter().all(|(key, _)| matches!(key, Int(_))) => {
                let args: Vec<Value> = std::iter::once(on).chain(given.iter().map(|(_, value)| value)).cloned().collect();
                return method_of(target, class, properties, "invoke", &args);
            }
            ("invoke", [on, given @ ..]) => {
                let class = string(property(properties, "class"))?;
                let method = string(property(properties, "name"))?;
                let shared = *on == Null;
                let named = format!("{}{}{method}", short(&class), if shared { "::" } else { "->" });
                match helper(&named) {
                    Some(helper) => {
                        let answer = helper(if shared { given.to_vec() } else { args.to_vec() })?;
                        // As when the test calls the method by its name: PHP's array, and no collection.
                        #[cfg(rust_data)]
                        super::data::objects::listed_by_helper(&answer);
                        answer
                    }
                    None if shared => return Err(format!("needs PHP ({named}(), by reflection)").into()),
                    None => super::rust_backend::call_method(on, &method, given.to_vec())?,
                }
            }
            _ => return Ok(None),
        },
        CANONICALIZING => match (name, args) {
            ("evaluate", [value, rest @ ..]) => {
                let wanted = property(properties, "wanted");
                let holds = language::equal_in_any_order(wanted, value, &equal)?;
                if !holds && !rest.get(1).is_some_and(Value::truthy) {
                    return failed(format!("{} is not equal, in any order, to {}", shown(value), shown(wanted)));
                }
                Bool(holds)
            }
            _ => return Ok(None),
        },
        FILE => {
            let stored = || Some(property(properties, "stored")).filter(|stored| **stored != Null).unwrap_or_else(|| property(properties, "content")).clone();
            match (name, args) {
                ("getClientOriginalName" | "name", []) => property(properties, "name").clone(),
                ("getContent" | "get", []) => stored(),
                ("getSize", []) => Int(bytes_of(property(properties, "content"))?.len() as i64),
                // The first one that Symfony has for the type.
                ("extension", []) => {
                    let kind = match property(properties, "mime") {
                        Null => match super::mime_type(&string(property(properties, "name"))?) {
                            None => return Err("needs PHP (->extension() of a file whose name doesn't tell its type)".into()),
                            Some(kind) => kind.to_owned(),
                        },
                        kind => string(kind)?,
                    };
                    text(match kind.as_str() {
                        "application/pdf" => "pdf",
                        "image/png" => "png",
                        "image/jpeg" => "jpg",
                        "image/gif" => "gif",
                        "image/webp" => "webp",
                        "image/svg+xml" => "svg",
                        "text/plain" => "txt",
                        "text/csv" => "csv",
                        "text/html" => "html",
                        "text/css" => "css",
                        "text/javascript" | "application/javascript" => "js",
                        "application/json" => "json",
                        "text/xml" | "application/xml" => "xml",
                        "application/zip" => "zip",
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
                        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
                        "application/octet-stream" => "bin",
                        _ => return Err(format!("needs PHP (->extension() of a file of the type {kind})").into()),
                    })
                }
                ("getClientOriginalExtension", []) => text(&path_parts(&string(property(properties, "name"))?)[2].clone().unwrap_or_default()),
                ("getMimeType" | "getClientMimeType", []) if *property(properties, "mime") != Null => property(properties, "mime").clone(),
                ("getRealPath" | "path" | "getPathname", []) => {
                    let path = own_file("")?;
                    std::fs::write(&path, bytes_of(&stored())?)?;
                    text(&path.display().to_string())
                }
                ("size", [kilobytes]) => sized(property(properties, "name"), vec![0; (kilobytes.number()? * 1024.0) as usize], property(properties, "mime").clone(), stored()),
                ("mimeType", [mime]) => sized(property(properties, "name"), bytes_of(property(properties, "content"))?, mime.clone(), stored()),
                ("storeAs", [folder @ Text(_), given @ Text(_), rest @ ..]) if matches!(rest, [] | [Text(_) | Null]) => {
                    let path = text(format!("{}/{}", string(folder)?, string(given)?).trim_matches('/'));
                    match rest.first() {
                        Some(disk @ Text(_)) => super::rust_backend::evaluated("\\Illuminate\\Support\\Facades\\Storage::disk($value0)->put($value1, $value2)", vec![disk.clone(), path.clone(), stored()])?,
                        _ => super::rust_backend::evaluated("\\Illuminate\\Support\\Facades\\Storage::put($value0, $value1)", vec![path.clone(), stored()])?,
                    };
                    path
                }
                _ => return Err(format!("->{name}() of an uploaded file").into()),
            }
        }
        APPLICATION => match (name, args) {
            ("build", [concrete]) => build(target, concrete)?,
            ("make" | "get", [class]) => super::rust_backend::function("resolve", vec![class.clone()])?,
            ("make" | "makeWith", [class, given]) => super::rust_backend::function("resolve", vec![class.clone(), given.clone()])?,
            // What the application in Rust or the test has for it is bound. What neither has may be so in PHP alone.
            ("bound" | "has", [class @ Text(_)]) => {
                let named = string(class)?;
                let known = super::rust_backend::doubles::resolved(&named).is_some();
                // resolve() also makes a class that nobody bound.
                if !known && (named.contains('\\') || super::rust_backend::function("resolve", vec![class.clone()]).is_err()) {
                    return Err(format!("needs PHP (app()->{name}({}))", shown(class)).into());
                }
                Bool(true)
            }
            ("call", [callable]) if jobs::called(callable)?.is_some() => Null,
            ("runningUnitTests", []) => Bool(true),
            ("environment", []) => environment(),
            ("environment", [Array(patterns)]) => super::rust_backend::static_call("Str", "is", vec![Array(patterns.clone()), environment()])?,
            ("environment", patterns) => super::rust_backend::static_call("Str", "is", vec![list_of(patterns.iter().cloned()), environment()])?,
            ("isProduction", []) => Bool(environment() == text("production")),
            ("isLocal", []) => Bool(environment() == text("local")),
            // laravel-rust only rolls a database back in the environment `testing`, so the project's `configure` sets
            // what another one changes in its application, or says that it can't.
            ("detectEnvironment", [function @ Callback(_)]) => {
                let environment = invoke(function, Vec::new())?;
                if environment != text("testing") {
                    super::rust_backend::function("config", vec![array!["app.env" => environment.clone()]])?;
                }
                environment
            }
            // The application in Rust makes the services of a request for that request.
            ("forgetScopedInstances", []) => Null,
            ("basePath", args) => super::rust_backend::function("base_path", args.to_vec())?,
            _ => match locale(name, args)? {
                Some(value) => value,
                None => match super::rust_backend::helper(&format!("Application->{name}")) {
                    Some(helper) => helper([&[target.clone()], args].concat())?,
                    None => return Err(format!("needs PHP (app()->{name}())").into()),
                },
            },
        },
        #[cfg(not(php_application))]
        AUTH if !properties.is_empty() => guard(target, &string(property(properties, "guard"))?, name, args)?,
        AUTH => who(name, args)?,
        #[cfg(not(php_application))]
        VIEW => match (name, args) {
            ("name" | "getName", []) => property(properties, "name").clone(),
            ("getData", []) => property(properties, "data").clone(),
            ("with", [key, value @ ..]) if value.len() <= 1 => {
                let mut data = property(properties, "data").clone();
                let given = if let Array(all) = key { all.clone() } else { vec![(key.clone(), value.first().cloned().unwrap_or(Null))] };
                for (key, value) in given {
                    data.put(key, value)?;
                }
                set_property(target, "data", data);
                target.clone()
            }
            ("render" | "toHtml" | "__toString", []) => rendered(&string(property(properties, "name"))?, property(properties, "data"))?,
            _ => return Err(format!("needs PHP (view()->{name}())").into()),
        },
        STORE => match static_call_of("Illuminate\\Support\\Facades\\Cache", name, args)? {
            Some(value) => value,
            None => return Err(format!("needs PHP (Cache::store()->{name}())").into()),
        },
        COMMAND => command(target, properties, name, args)?,
        schedule::SCHEDULE => schedule::events(name, args)?,
        schedule::EVENT => schedule::event(properties, name, args)?,
        // A project without that helper may have its own for these classes.
        resources::SERVERS | resources::SERVER | resources::SCHEMAS | resources::SCHEMA | resources::ID if resources::is_known(properties) => resources::of(class, properties, name, args)?,
        mcp::PENDING => mcp::pending(target, name, args)?,
        mcp::ANSWER => mcp::answered(target, properties, name, args)?,
        mcp::LISTED => mcp::listed(target, properties, name, args)?,
        _ => return Ok(None),
    }))
}

// --- Queries that the test listens to -----------------------------------------------------

pub type Heard = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

/// Whether the evaluator made this query, or a helper of the project.
pub fn own_query(location: &std::panic::Location) -> bool {
    // The files of the evaluator are in one folder, which has nothing of the application.
    let folder = |file| std::path::Path::new(file).parent();
    folder(location.file()) == folder(file!()) || location.file() == crate::HELPERS_FILE
}

thread_local! {
    /// The query of the application, by its place among them, whose listeners run before it and not after: one that
    /// throws after the last query of a transaction has none left to fail. The case runs again for it.
    static AHEAD: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// The query for which a listener threw, and whether it was in a transaction of the application.
    static THREW_AT: std::cell::RefCell<std::sync::Arc<std::sync::Mutex<Option<(usize, bool)>>>> = std::cell::RefCell::default();
    static AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A case begins, which is not one that runs again.
pub fn no_listener_ahead() {
    AHEAD.set(None);
    AGAIN.set(false);
}

/// Whether the case runs again with that listener before its query, whatever the step made of the error.
pub fn runs_ahead() -> bool {
    AGAIN.take()
}

/// The process of PostgreSQL that serves the case, whose messages the relay sees. None: another database.
pub fn server_process() -> Option<u32> {
    let connection = laravel::db::default_connection().ok()?;
    wait(connection.query("SELECT pg_backend_pid()").scalar::<i32>()).ok().flatten().and_then(|process| u32::try_from(process).ok())
}

fn listen() -> Result<()> {
    if STATE.with_borrow_mut(|state| std::mem::replace(&mut state.listening, true)) {
        return Ok(());
    }
    if STATE.with_borrow(|state| state.queries.is_some()) {
        return Ok(());
    }
    if cfg!(php_application) {
        return Err("needs PHP (the queries of the application in PHP)".into());
    }
    let heard = Heard::default();
    STATE.with_borrow_mut(|state| state.queries = Some(heard.clone()));
    super::bindings::watch(server_process());
    // A listener of PHP hears every connection, as what counts the queries does, and only their log is of one.
    let manager = laravel::db::manager();
    let (listened, threw) = STATE.with_borrow(|state| state.listened.clone());
    let home = super::asks::Home::here();
    let throws = threw.clone();
    let (ahead, made) = (AHEAD.get(), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let threw_at = std::sync::Arc::new(std::sync::Mutex::new(None));
    THREW_AT.set(threw_at.clone());
    let transactions = super::facades::transaction_counter();
    let (now, asked, hears) = (made.clone(), home.clone(), listened.clone());
    let (own, serving) = STATE.with_borrow(|state| state.own_queries.clone());
    let (left, still_open) = (threw_at.clone(), super::facades::transaction_counter());
    manager.listen(move |query| {
        // Those of the application: the evaluator's own have no place in PHP's.
        if own_query(query.location) {
            if !serving.load(std::sync::atomic::Ordering::SeqCst) && !super::facades::is_of_transaction(&query.sql) && !is_of_the_catalog(&query.sql) {
                own.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            return;
        }
        // PHP begins and ends a transaction by itself, and tells nobody.
        if super::facades::is_of_transaction(&query.sql) {
            return;
        }
        let (sql, time, connection) = (query.sql.clone(), query.elapsed.as_secs_f64() * 1000.0, query.connection.clone());
        let bindings = query.bindings.clone();
        locked(&heard).push(sql.clone());
        let place = now.load(std::sync::atomic::Ordering::SeqCst);
        if !listened.load(std::sync::atomic::Ordering::Relaxed) || ahead == Some(place) {
            return;
        }
        // They run now, in the transaction of the query: what they write is there for the next one.
        let work = move || super::data::objects::aside(|| tell_listeners(&sql, &bindings, Some(time), &connection));
        if let Err(why) = asked.run("DB::listen()", work) {
            *locked(&threw_at) = Some((place, transactions() > 0));
            locked(&throws).get_or_insert(why);
        }
    });
    // laravel-rust's listener can't fail its query, as one that throws does in PHP: the next one fails for it.
    manager.before_executing(move |query| {
        if own_query(query.location) {
            return Ok(());
        }
        let is_ahead = ahead == Some(made.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1) && hears.load(std::sync::atomic::Ordering::Relaxed);
        if is_ahead {
            let (sql, bindings, connection) = (query.sql.clone(), query.bindings.clone(), query.connection.clone());
            let work = move || super::data::objects::aside(|| tell_listeners(&sql, &bindings, None, &connection));
            if let Err(why) = home.run("DB::listen()", work) {
                locked(&threw).get_or_insert(why);
            }
        }
        // The transaction that it had to undo is stored already, and failing this one undoes nothing: the case runs again.
        if ahead.is_none() && locked(&left).is_some_and(|(_, in_transaction)| in_transaction) && still_open() == 0 {
            return Ok(());
        }
        let threw = locked(&threw).take();
        threw.map_or(Ok(()), |why| Err(super::refusal(&home, why)))
    });
    Ok(())
}

/// What the evaluator asks of the schema, which PHP doesn't.
fn is_of_the_catalog(sql: &str) -> bool {
    ["pg_class", "pg_attribute", "pg_catalog", "pg_backend_pid", "information_schema", "sqlite_master", "pragma_table_info"].iter().any(|name| sql.contains(name))
}

/// Whether the test made queries itself, and whether the application is at work now, whose turn the evaluator's queries
/// belong to.
pub type OwnQueries = (std::sync::Arc<std::sync::atomic::AtomicBool>, std::sync::Arc<std::sync::atomic::AtomicBool>);

/// Until it is dropped, the turn is of the application, or of the test that it calls.
pub struct Turn(std::sync::Arc<std::sync::atomic::AtomicBool>, bool);

impl Turn {
    pub fn of_application() -> Self {
        Self::begin(true)
    }

    pub fn of_test() -> Self {
        Self::begin(false)
    }

    fn begin(serves: bool) -> Self {
        if serves {
            super::logs::worked();
        }
        let serving = STATE.with_borrow(|state| state.own_queries.1.clone());
        let before = serving.swap(serves, std::sync::atomic::Ordering::SeqCst);
        Self(serving, before)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.store(self.1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Does something for a helper of the project that isn't the work under test, such as reading the user that it passes
/// as an argument: its queries aren't told to the test, which has that user already.
#[cfg(rust_data)]
pub fn unheard<T>(work: impl FnOnce() -> T) -> T {
    let (listened, heard) = STATE.with_borrow(|state| (state.listened.0.clone(), state.queries.clone()));
    let _turn = Turn::of_application();
    let count = || heard.as_ref().map_or(0, |heard| locked(&heard).len());
    let (told, before) = (listened.swap(false, std::sync::atomic::Ordering::Relaxed), count());
    let done = work();
    listened.store(told, std::sync::atomic::Ordering::Relaxed);
    if let Some(heard) = &heard {
        locked(&heard).truncate(before);
    }
    done
}

/// Whether the test listens to the queries, and what a listener of its own threw.
pub type Listened = (std::sync::Arc<std::sync::atomic::AtomicBool>, std::sync::Arc<std::sync::Mutex<Option<String>>>);

/// The use of a token, which an application notes once a second.
fn is_token_use(sql: &str) -> bool {
    let sql = super::relay::wire::plain_sql(sql);
    sql.starts_with("update personal_access_tokens set last_used_at")
}

/// `actingAs()` signs in with a token, where PHP's guard has the user and makes no query.
fn of_sign_in(sql: &str) -> bool {
    STATE.with_borrow(|state| state.actor.is_some()) && is_token_use(sql)
}

/// A query as Eloquent writes it. laravel-rust names each column of a model that it reads, where Eloquent asks for `*`.
fn as_eloquent(sql: &str) -> String {
    let sql = super::answers::as_built(sql);
    let Some((columns, rest)) = sql.strip_prefix("select ").and_then(|read| read.split_once(" from ")) else { return sql };
    let table = rest.split([' ', ',']).next().unwrap_or_default();
    let prefix = format!("{table}.");
    let named: Option<std::collections::BTreeSet<&str>> = columns.split(", ").map(|column| Some(column.strip_prefix(&prefix)?.trim_matches('"'))).collect();
    let of_table = |class: &str| info(class).is_ok_and(|info| table.trim_matches('"') == info.table);
    let whole = named.is_some_and(|named| data::MODELS.iter().any(|typed| of_table(typed.class) && (typed.columns)().into_iter().collect::<std::collections::BTreeSet<_>>() == named));
    if whole { format!("select * from {rest}") } else { sql }
}

/// The query as the listeners of the test look for it. The application in Rust may do the work of one of PHP's queries
/// with another text: the helper `QueryExecuted::sql` gets the text that it has and gives the one of PHP, or null.
fn as_php(sql: &str) -> std::result::Result<String, String> {
    let sql = as_eloquent(sql);
    let Some(helper) = helper("QueryExecuted::sql") else { return Ok(sql) };
    match helper(vec![text(&sql)]).map_err(|error| error.to_string())? {
        Null => Ok(sql),
        php => string(&php).map_err(|error| error.to_string()),
    }
}

/// The update of a model that the test itself saved, which its listeners hear as any other. The evaluator writes it with
/// SQL of its own, so they get that of Eloquent.
pub fn tell_update(table: &str, key: (&str, &Value), changed: &[(String, Value)], stamp: Option<&str>) -> Result<()> {
    if !STATE.with_borrow(|state| state.listened.0.load(std::sync::atomic::Ordering::Relaxed)) {
        return Ok(());
    }
    let stamp = stamp.filter(|stamp| !changed.iter().any(|(column, _)| column == stamp)).map(|stamp| (stamp.to_owned(), text(&now())));
    let written: Vec<&(String, Value)> = changed.iter().chain(&stamp).collect();
    let columns = written.iter().map(|(column, _)| format!("\"{column}\" = ?")).collect::<Vec<_>>().join(", ");
    let bindings = list_of(written.iter().map(|(_, value)| value).chain([key.1]).cloned());
    let event = object("Illuminate\\Database\\Events\\QueryExecuted", vec![
        ("sql".into(), text(&format!("update \"{table}\" set {columns} where \"{}\" = ?", key.0))),
        ("bindings".into(), bindings),
        ("time".into(), Float(0.0)),
        ("connectionName".into(), text(&laravel::db::manager().default_connection_name())),
    ]);
    for listener in STATE.with_borrow(|state| state.query_listeners.clone()) {
        invoke(&listener, vec![event.clone()])?;
    }
    logged(&event);
    Ok(())
}

/// Runs the listeners of the test for a query. What one throws starts with a zero byte, the reasons don't.
fn tell_listeners(ran: &str, bindings: &[laravel::db::Binding], time: Option<f64>, connection: &str) -> std::result::Result<(), String> {
    if of_sign_in(ran) {
        return Ok(());
    }
    let own = as_eloquent(ran);
    let sql = as_php(ran)?;
    let (spread, bindings) = super::bindings::spread(&own, ran, &super::bindings::list(bindings, time.map(|_| ran)));
    // The one that a helper gives is of PHP already.
    let sql = if sql == own { &spread } else { &sql };
    let event = vec![("sql".into(), text(sql)), ("bindings".into(), bindings), ("time".into(), Float(time.unwrap_or_default())), ("connectionName".into(), text(connection))];
    let event = object("Illuminate\\Database\\Events\\QueryExecuted", event);
    STATE.with_borrow_mut(|state| state.told_queries += 1);
    for listener in STATE.with_borrow(|state| state.query_listeners.clone()) {
        catching(|| invoke(&listener, vec![event.clone()]).and_then(|_| super::bindings::ended())).map_err(super::told_of)?;
    }
    if connection == laravel::db::manager().default_connection_name() {
        logged(&event);
    }
    Ok(())
}

/// Laravel logs a query once its listeners heard it.
fn logged(event: &Value) {
    let Some((_, told)) = plain_object(event) else { return };
    let of = |wanted: &str| told.iter().find(|(name, _)| name == wanted).map_or(Null, |(_, value)| value.clone());
    STATE.with_borrow_mut(|state| {
        if let Some(log) = state.query_log.as_mut().filter(|_| state.logs_queries) {
            log.push(array!["query" => of("sql"), "bindings" => of("bindings"), "time" => of("time")]);
        }
    });
}

/// What to say first of a failure in a case that heard queries of the application in Rust: their number and their text
/// are its own, so the test may be right about PHP and the application right too. That is for the project to decide.
pub fn heard_queries() -> String {
    match STATE.with_borrow(|state| state.told_queries) {
        0 => String::new(),
        count => format!("the test looks at the queries, and the {count} that it heard are those of the application in Rust: "),
    }
}

/// `$this->expectsDatabaseQueryCount($count)`: those from here to the end of the case.
pub fn expect_queries(count: i64) -> Result<()> {
    queries()?;
    listen()?;
    STATE.with_borrow(|state| {
        if state.query_counts.is_empty() {
            state.own_queries.0.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    });
    STATE.with_borrow_mut(|state| state.query_counts.push((count, 0)));
    Ok(())
}

/// What each `expectsDatabaseQueryCount()` of the case asserts at its end.
pub fn counted_queries() -> Result<()> {
    if STATE.with_borrow(|state| state.query_counts.is_empty()) {
        return Ok(());
    }
    queries()?;
    if STATE.with_borrow(|state| state.own_queries.0.load(std::sync::atomic::Ordering::SeqCst)) {
        return Err("needs PHP (expectsDatabaseQueryCount() of a case that makes queries of its own)".into());
    }
    let connection = laravel::db::manager().default_connection_name();
    match STATE.with_borrow_mut(|state| std::mem::take(&mut state.query_counts)).into_iter().find(|(expected, actual)| expected != actual) {
        Some((expected, actual)) => Err(Box::new(Failed(format!("Expected {expected} database queries on the [{connection}] connection. {actual} occurred.")))),
        None => Ok(()),
    }
}

fn threw_in_transaction() -> Option<usize> {
    let threw_at = THREW_AT.with_borrow(Clone::clone);
    let found = *threw_at.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    found.filter(|(_, in_transaction)| *in_transaction).map(|(place, _)| place)
}

/// Counts the queries that the application made since the last step, and gives what a listener of the test threw.
pub fn queries() -> Result<()> {
    let Some(heard) = STATE.with_borrow(|state| state.queries.clone()) else { return Ok(()) };
    let made = std::mem::take(&mut *locked(&heard));
    STATE.with_borrow_mut(|state| {
        let counted = made.iter().filter(|sql| state.actor.is_none() || !is_token_use(sql)).count();
        state.query_counts.iter_mut().for_each(|(_, count)| *count += counted as i64);
        if !state.query_counts.is_empty() {
            state.told_queries += counted;
        }
    });
    match STATE.with_borrow(|state| locked(&state.listened.1).take()) {
        None => Ok(()),
        Some(why) => Err(match why.strip_prefix('\0') {
            // The rows that the query wrote are undone with its transaction, as if it had failed.
            Some(_) if AHEAD.get().is_none() && threw_in_transaction().is_some() => {
                AHEAD.set(threw_in_transaction());
                AGAIN.set(true);
                "the case runs again".into()
            }
            Some(message) => format!("needs PHP (DB::listen(): its function throws {message:?} after the last query, and laravel-rust can't fail it)").into(),
            None => why.into(),
        }),
    }
}

// --- The schedule --------------------------------------------------------------------------

/// `resolve(Schedule::class)->events()`: the tasks of the application in Rust, as its `schedule:list` tells them.
pub mod schedule {
    use super::*;

    pub const SCHEDULE: &str = "Illuminate\\Console\\Scheduling\\Schedule";
    pub const EVENT: &str = "Illuminate\\Console\\Scheduling\\Event";
    /// How laravel-rust writes a command of the application, and how Laravel does.
    const COMMAND: (&str, &str) = ("app ", "'php' 'artisan' ");
    /// The name that the list of the application gives a task, which its helpers get.
    const LISTED: &str = "__listed";

    pub fn events(name: &str, args: &[Value]) -> Result<Value> {
        if (name, args.len()) != ("events", 0) {
            return Err(format!("needs PHP (Schedule->{name}())").into());
        }
        Ok(list_of(tasks()?.into_iter().map(|(_, task)| told(&task)).collect::<Result<Vec<_>>>()?))
    }

    fn tasks() -> Result<Vec<(Value, Value)>> {
        let (status, listed) = super::run_command(&text("schedule:list"), &array!["--json" => true], &[])?;
        // The warnings of the command come before the list.
        let listed = listed.lines().find(|line| line.starts_with('[')).filter(|_| status == 0).ok_or("needs PHP (the application in Rust doesn't list its schedule)")?;
        Ok(array_items(parse_json(listed.as_bytes()).ok_or("the list of the schedule")?))
    }

    fn told(task: &Value) -> Result<Value> {
        let of = |name: &str| task.plain_entry(&text(name)).cloned().unwrap_or(Null);
        let shown = string(&of("command"))?;
        let command = shown.strip_prefix(COMMAND.0).map(|line| format!("{}{line}", COMMAND.1));
        let description = if command.is_none() && of("description") == Null { text(&shown) } else { of("description") };
        let mut properties = vec![
            ("expression".to_owned(), of("expression")),
            ("command".to_owned(), command.as_deref().map_or(Null, text)),
            ("description".to_owned(), description),
            ("timezone".to_owned(), of("timezone")),
            ("onOneServer".to_owned(), of("on_one_server")),
        ];
        // laravel-rust lists who holds the lock of a task, and not whether the task takes one.
        if let Some(minutes) = helper("Schedule::overlap").map(|helper| helper(vec![text(&shown)])).transpose()? {
            match minutes {
                Null => {}
                Bool(false) => properties.push(("withoutOverlapping".to_owned(), Bool(false))),
                minutes => {
                    properties.push(("withoutOverlapping".to_owned(), Bool(true)));
                    properties.push(("expiresAt".to_owned(), minutes));
                }
            }
        }
        // What an application has otherwise than the list says, such as an hour that it reads on the clock of a zone.
        for (name, value) in helper("Schedule::told").map(|helper| helper(vec![text(&shown)])).transpose()?.map(array_items).unwrap_or_default() {
            let name = string(&name)?;
            match properties.iter_mut().find(|(known, _)| *known == name) {
                Some((_, known)) => *known = value,
                None => properties.push((name, value)),
            }
        }
        properties.push((LISTED.to_owned(), text(&shown)));
        Ok(object(EVENT, properties))
    }

    /// Whether the scheduler of the application would run the task at this moment, of its own clock.
    fn is_due(task: &str) -> Result<bool> {
        match helper("Schedule::due").map(|helper| helper(vec![text(task)])).transpose()? {
            Some(Bool(due)) => Ok(due),
            _ => Err(format!("needs PHP (when {task} is due, which the helper Schedule::due doesn't know)").into()),
        }
    }

    /// `$event->nextRunDate($from, $nth)`: the times that the application lists, of which only those count at which its
    /// scheduler runs the task.
    #[cfg(rust_data)]
    fn next_run(task: &str, from: laravel::time::Timestamp, nth: i64) -> Result<Value> {
        const TRIES: usize = 20_000;
        let mut moment = from;
        let mut left = nth;
        for _ in 0..TRIES {
            app()?.travel_to(moment);
            let listed = tasks()?.into_iter().find(|(_, listed)| listed.plain_entry(&text("command")) == Some(&text(task)));
            let next = listed.and_then(|(_, listed)| listed.plain_entry(&text("next_due_date")).cloned()).ok_or("a task that is no longer listed")?;
            moment = laravel::time::Timestamp::strptime("%Y-%m-%d %H:%M:%S %:z", string(&next)?)?;
            app()?.travel_to(moment);
            if !is_due(task)? {
                continue;
            }
            if left == 0 {
                return super::super::language::told_in(moment, "UTC");
            }
            left -= 1;
        }
        Err(format!("needs PHP (->nextRunDate() of {task}, which doesn't run in the next {TRIES} times of its schedule)").into())
    }

    pub fn event(properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
        let task = property(properties, "description");
        match (name, args) {
            ("run", [_]) => match (property(properties, "command"), helper("Schedule::run")) {
                (Text(command), _) => {
                    let command = String::from_utf8_lossy(command).into_owned();
                    super::run_command(&text(command.strip_prefix(COMMAND.1).unwrap_or(&command)), &Null, &[])?;
                    Ok(Null)
                }
                (_, Some(helper)) if helper(vec![task.clone()])? == Bool(true) => Ok(Null),
                _ => Err(format!("needs PHP (the scheduled {}, which the helper Schedule::run doesn't know)", super::shown(task)).into()),
            },
            ("isDue", [_]) => Ok(Bool(is_due(&string(property(properties, LISTED))?)?)),
            #[cfg(rust_data)]
            ("nextRunDate", [from, rest @ ..]) if matches!(rest, [] | [Int(0..)]) => {
                let nth = rest.first().map_or(Ok(0), int_of)?;
                let (task, from) = (string(property(properties, LISTED))?, parse_time(&string(from)?)?);
                let stopped = laravel::now().timestamp();
                let found = next_run(&task, from, nth);
                // The clock of the case goes on from where it was.
                app()?.travel_to(stopped);
                found
            }
            _ => Err(format!("needs PHP (->{name}() of a scheduled task)").into()),
        }
    }
}

// --- The resources of JSON:API -------------------------------------------------------------

/// `resolve(Repository::class)->server('v1')->schemas()` of laravel-json-api: the resources that the helper
/// `Server::resources` reads from the server of the application in Rust, given its name.
pub mod resources {
    use super::*;

    pub const SERVERS: &str = "LaravelJsonApi\\Contracts\\Server\\Repository";
    pub const SERVER: &str = "LaravelJsonApi\\Contracts\\Server\\Server";
    pub const SCHEMAS: &str = "LaravelJsonApi\\Contracts\\Schema\\Container";
    pub const SCHEMA: &str = "LaravelJsonApi\\Eloquent\\Schema";
    pub const ID: &str = "LaravelJsonApi\\Eloquent\\Fields\\ID";
    const PAGINATOR: &str = "LaravelJsonApi\\Contracts\\Pagination\\Paginator";

    /// Whether these are objects of this module: by the helper of the project, or by the server that the test names.
    pub fn is_known(properties: &[(String, Value)]) -> bool {
        helper("Server::resources").is_some() || properties.iter().any(|(name, _)| name == "server")
    }

    /// `JsonApi::server($name)`: what each of its resources pages needs the helper of the project, and the resource of
    /// a model does not.
    pub fn server(name: &Value) -> Result<Value> {
        let mut properties = vec![("server".to_owned(), name.clone())];
        if let Some(resources) = helper("Server::resources") {
            properties.push(("resources".to_owned(), resources(vec![name.clone()])?));
        }
        Ok(object(SERVER, properties))
    }

    /// The resource that the container of the server has for the model, or for one of its parents.
    fn of_model(server: &Value, model: &Value, resources: &Value) -> Result<Value> {
        let class = if let Text(_) = model { string(model)? } else { string(&super::super::rust_backend::function("get_class", vec![model.clone()])?)? };
        let server = string(server)?;
        let found = crate::factories::RESOURCES_OF_MODELS.iter().find(|(of, known, ..)| *of == server && *known == class.trim_start_matches('\\'));
        let Some((_, _, kind, _, column)) = found else {
            return Err(format!("needs PHP (->schemaForModel({}) of the JSON:API server {server})", short(&class)).into());
        };
        let mut properties = vec![("server".to_owned(), text(&server)), ("type".to_owned(), text(kind)), ("column".to_owned(), if column.is_empty() { Null } else { text(column) })];
        if let Some(pages) = resources.plain_entry(&text(kind)) {
            properties.push(("pages".to_owned(), pages.clone()));
        }
        Ok(object(SCHEMA, properties))
    }

    pub fn of(class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
        let has = |name: &str| property(properties, name).clone();
        Ok(match (class, name, args) {
            (SERVERS, "server", [server @ Text(_)]) => {
                let resources = helper("Server::resources").ok_or("the helper Server::resources")?(vec![server.clone()])?;
                if !matches!(resources, Array(_)) {
                    return Err(format!("needs PHP (the JSON:API server {}, which the helper Server::resources doesn't know)", shown(server)).into());
                }
                object(SERVER, vec![("resources".to_owned(), resources)])
            }
            (SCHEMAS, "schemaForModel", [model]) if has("server") != Null => of_model(&has("server"), model, &has("resources"))?,
            (SCHEMA, "id", []) if has("server") != Null => object(ID, vec![("server".to_owned(), has("server")), ("column".to_owned(), has("column"))]),
            (ID, "column", []) => has("column"),
            (SERVER, "schemas", []) => object(SCHEMAS, properties.to_vec()),
            (SCHEMAS, "types" | "exists" | "schemaFor", _) if has("resources") == Null => return Err(format!("needs PHP (->{name}() of the resources of a JSON:API server, without the helper Server::resources)").into()),
            (SCHEMA, "pagination" | "defaultPagination", []) if !properties.iter().any(|(name, _)| name == "pages") => return Err(format!("needs PHP (->{name}() of a JSON:API resource, without the helper Server::resources)").into()),
            (SCHEMAS, "types", []) => list_of(array_items(has("resources")).into_iter().map(|(kind, _)| kind)),
            (SCHEMAS, "exists", [kind]) => Bool(has("resources").plain_entry(kind).is_some()),
            (SCHEMAS, "schemaFor", [kind]) => match has("resources").plain_entry(kind) {
                Some(pages) => object(SCHEMA, vec![("type".to_owned(), kind.clone()), ("pages".to_owned(), pages.clone())]),
                None => return Err(format!("needs PHP (->schemaFor({}), a type that the application in Rust doesn't register)", shown(kind)).into()),
            },
            (SCHEMA, "type", []) => has("type"),
            (SCHEMA, "pagination", []) => if has("pages") == Null { Null } else { object(PAGINATOR, Vec::new()) },
            // The page of a request that asks for none.
            (SCHEMA, "defaultPagination", []) => match has("pages") {
                Null | Bool(_) => Null,
                size => array!["size" => size],
            },
            _ => return Err(format!("needs PHP (->{name}() of the resources of a JSON:API server)").into()),
        })
    }
}

// --- The MCP server ------------------------------------------------------------------------

/// `Server::actingAs($user)->tool(Tool::class, [...])`: the call as an assistant sends it to the application. Its
/// token has the abilities of the helper `Server::abilities`, since the one of PHP's test has none and may do it all.
pub mod mcp {
    use super::*;

    pub const PENDING: &str = "Laravel\\Mcp\\Server\\Testing\\PendingTestResponse";
    pub const ANSWER: &str = "Laravel\\Mcp\\Server\\Testing\\TestResponse";
    pub const LISTED: &str = "Laravel\\Mcp\\Server\\Testing\\TestListResponse";

    pub fn is_answer(value: &Value) -> bool {
        plain_object(value).is_some_and(|(class, _)| class == ANSWER)
    }

    /// The kind of a tool, a prompt or a resource, and its name or its address.
    fn primitive(class: &Value) -> Result<(&'static str, &'static str)> {
        let class = match plain_object(class) {
            Some((class, _)) => class,
            None => string(class)?,
        };
        let found = crate::factories::MCP.iter().find(|(known, ..)| *known == class.trim_start_matches('\\'));
        found.map(|(_, kind, name)| (*kind, *name)).ok_or_else(|| format!("needs PHP ({}: the application names no such tool)", short(&class)).into())
    }

    fn ask(server: &str, user: &Value, method: &str, parameters: &str) -> Result<Value> {
        let (_, uri) = crate::factories::MCP_SERVERS.iter().find(|(class, _)| *class == server).ok_or("a server")?;
        if uri.is_empty() {
            return Err(format!("needs PHP ({}: the application has no route to this server)", short(server)).into());
        }
        let actor = if *user == Null { STATE.with_borrow(|state| state.actor.clone().map(|(user, _)| user)) } else { Some(user.clone()) };
        if let Some(user) = &actor {
            let abilities = match helper(&format!("{}::abilities", short(server))) {
                Some(abilities) => abilities(Vec::new())?,
                None => list!["*"],
            };
            acting_as(user.clone(), abilities, &Null)?;
        }
        let message = format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"{method}\",\"params\":{parameters}}}");
        let headers = array!["content-type" => "application/json", "accept" => "application/json, text/event-stream"];
        let path = format!("/{}", uri.trim_start_matches('/'));
        let response = request(vec![text("POST"), text(&path), text("raw"), text(&message), headers, Null, Null])?;
        // The requests that follow are of the user, as the guard has it in PHP.
        if let Some(user) = actor {
            acting_as(user, list!["*"], &Null)?;
        }
        let response = response_of(&response).ok_or("the answer of the server")?;
        let body = response.body.clone().unwrap_or_default();
        let last = String::from_utf8_lossy(&body).lines().filter_map(|line| line.strip_prefix("data:").map(|line| line.trim().to_owned())).last();
        let answer = last.map_or_else(|| parse_json(&body), |line| parse_json(line.as_bytes()));
        answer.filter(|answer| matches!(answer, Array(_))).ok_or_else(|| -> Box<dyn std::error::Error> {
            Box::new(Failed(format!("{path} answered {} to {method}: {}", response.status, String::from_utf8_lossy(&body).chars().take(300).collect::<String>())))
        })
    }

    pub fn pending(target: &Value, name: &str, args: &[Value]) -> Result<Value> {
        let (_, properties) = plain_object(target).ok_or("a server")?;
        let server = string(property(&properties, "server"))?;
        let user = property(&properties, "user").clone();
        Ok(match (name, args) {
            ("actingAs", [user, ..]) => object(PENDING, vec![("server".into(), text(&server)), ("user".into(), user.clone())]),
            ("tool" | "prompt" | "resource", [class, rest @ ..]) if rest.len() <= 1 => {
                let (kind, named) = primitive(class)?;
                let mut arguments = String::new();
                match rest.first() {
                    Some(given @ Array(items)) if !items.is_empty() => encode_json(given, &mut arguments)?,
                    _ => arguments.push_str("{}"),
                }
                let (method, member) = match kind {
                    "tool" => ("tools/call", "name"),
                    "prompt" => ("prompts/get", "name"),
                    _ => ("resources/read", "uri"),
                };
                let mut named = named.to_owned();
                if kind == "resource" {
                    for (key, value) in array_items(rest.first().cloned().unwrap_or(Null)) {
                        named = named.replace(&format!("{{{}}}", string(&key)?), &string(&value)?);
                    }
                }
                let quoted = json_text(&text(&named))?;
                let answer = ask(&server, &user, method, &format!("{{\"{member}\":{quoted},\"arguments\":{arguments}}}"))?;
                object(ANSWER, vec![("response".into(), answer), ("kind".into(), text(kind)), ("primitive".into(), text(&named))])
            }
            ("tools" | "prompts" | "resources", []) => {
                let mut items = Vec::new();
                let mut cursor = Null;
                loop {
                    let mut parameters = String::from("{}");
                    if cursor != Null {
                        parameters = json_text(&array!["cursor" => cursor.clone()])?;
                    }
                    let answer = ask(&server, &user, &format!("{name}/list"), &parameters)?;
                    items.extend(array_items(descend(&answer, &format!("result.{name}"))).into_iter().map(|(_, item)| item));
                    cursor = descend(&answer, "result.nextCursor");
                    if cursor == Null {
                        break;
                    }
                }
                object(LISTED, vec![("items".into(), list_of(items))])
            }
            _ => return Err(format!("needs PHP ({}->{name}() of an MCP server)", short(&server)).into()),
        })
    }

    pub fn listed(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
        let names: Vec<Value> = array_items(property(properties, "items").clone()).iter().map(|(_, item)| descend(item, "name")).collect();
        let [classes] = args else { return Err(format!("->{name}() of the tools of a server").into()) };
        let classes = if let Array(items) = classes { items.iter().map(|(_, class)| class.clone()).collect() } else { vec![classes.clone()] };
        for class in classes {
            let has = names.contains(&text(primitive(&class)?.1));
            match name {
                "assertRegistered" if !has => return failed(format!("The expected class [{}] was not found in the response content.", string(&class)?)),
                "assertNotRegistered" if has => return failed(format!("The expected class [{}] was found in the response content.", string(&class)?)),
                "assertRegistered" | "assertNotRegistered" => {}
                _ => return Err(format!("->{name}() of the tools of a server").into()),
            }
        }
        Ok(target.clone())
    }

    pub fn answered(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
        let answer = property(properties, "response");
        let kind = string(property(properties, "kind"))?;
        let texts = |path: &str, members: [&str; 2]| -> Vec<String> {
            array_items(descend(answer, path)).iter().filter_map(|(_, item)| members.iter().find_map(|member| string(&descend(item, member)).ok().filter(|said| !said.is_empty()))).collect()
        };
        let content = match kind.as_str() {
            "tool" => texts("result.content", ["text", "data"]),
            "prompt" => texts("result.messages", ["content.text", "content.data"]),
            _ => texts("result.contents", ["text", "blob"]),
        };
        let errors = if descend(answer, "result.isError").truthy() {
            content.clone()
        } else {
            string(&descend(answer, "error.message")).ok().filter(|message| !message.is_empty()).into_iter().collect()
        };
        let several = |value: &Value| -> Result<Vec<String>> { if let Array(items) = value { items.iter().map(|(_, item)| string(item)).collect() } else { Ok(vec![string(value)?]) } };
        let said = || content.iter().chain(&errors).cloned().collect::<Vec<_>>().join("\n").chars().take(600).collect::<String>();
        let structured = || descend(answer, "result.structuredContent");
        match (name, args) {
            ("assertOk" | "assertHasNoErrors" | "assertSuccessful", []) => {
                if !errors.is_empty() {
                    return failed(format!("The response has errors: {}", errors.join("; ")));
                }
            }
            ("assertHasErrors", rest) if rest.len() <= 1 => {
                if errors.is_empty() {
                    return failed(format!("The response has no errors: {}", said()));
                }
                for message in rest.first().map(several).transpose()?.unwrap_or_default() {
                    if !errors.iter().any(|error| error.contains(&message)) {
                        return failed(format!("The expected error message [{message}] was not found in the response: {}", errors.join("; ")));
                    }
                }
            }
            ("assertSee" | "assertDontSee", [wanted, ..]) => {
                for wanted in several(wanted)? {
                    if content.iter().chain(&errors).any(|said| said.contains(&wanted)) != (name == "assertSee") {
                        return failed(format!("The {} text [{wanted}] in the response content: {}", if name == "assertSee" { "expected" } else { "unexpected" }, said()));
                    }
                }
            }
            ("assertNotRegistered", []) => {
                let named = string(property(properties, "primitive"))?;
                if !errors.iter().any(|error| error.contains(&named) && error.contains("not found")) {
                    return failed(format!("The {kind} [{named}] is registered: {}", said()));
                }
            }
            ("assertStructuredContent", [wanted @ Array(_)]) => {
                if structured() != *wanted {
                    return failed(format!("The expected structured content does not match the actual one: {}", shown(&structured())));
                }
            }
            ("assertStructuredContentPath", [path, wanted]) => {
                let found = descend(&structured(), &string(path)?);
                let holds = if matches!(wanted, Callback(_)) { invoke(wanted, vec![found.clone()])?.truthy() } else { found == *wanted };
                if !holds {
                    return failed(format!("The expected structured content at [{}] does not match {}", string(path)?, shown(&found)));
                }
            }
            ("assertStructuredContentPaths", [Array(paths)]) => {
                for (path, wanted) in paths {
                    answered(target, properties, "assertStructuredContentPath", &[path.clone(), wanted.clone()])?;
                }
            }
            ("assertStructuredContentCount", [count, rest @ ..]) => {
                let found = rest.first().map_or_else(|| Ok(structured()), |path| string(path).map(|path| descend(&structured(), &path)))?;
                if *count != Int(array_items(found).len() as i64) {
                    return failed("The expected structured content count does not match the actual count.");
                }
            }
            _ => return Err(format!("needs PHP (->{name}() of the answer of an MCP server)").into()),
        }
        Ok(target.clone())
    }
}
