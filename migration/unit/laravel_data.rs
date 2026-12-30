// The data objects of spatie/laravel-data that a model has as a cast or that a test makes, from what the package itself
// says of their properties. A class with PHP of its own on the way has none of this: factories.php says why.

const OPTIONAL: &str = "Spatie\\LaravelData\\Optional";

/// A property: its name, the types that it takes, whether it is Optional or null when nobody gives it, and its default
/// as JSON (`optional` for `new Optional`).
pub type Property = (&'static str, &'static [&'static str], bool, bool, Option<&'static str>);

/// A data class: its name, what of it has no Rust form, the same of its toArray(), what its constructor does with the
/// object, in PHP, and its properties in order.
pub type DataClass = (&'static str, &'static str, &'static str, &'static str, &'static [Property]);

pub fn class_of(name: &str) -> Option<&'static DataClass> {
    let name = name.trim_start_matches('\\');
    crate::factories::DATA_CLASSES.iter().find(|(class, ..)| *class == name)
}

fn is_optional(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == OPTIONAL)
}

fn refused(class: &str, property: &str, value: &Value) -> Box<dyn std::error::Error> {
    Box::new(Failed(format!("{class}::__construct(): Argument ${property} can't be {}", shown(value))))
}

/// What a parameter of these types gets of a value: PHP turns a scalar into another one of its type, the package makes
/// the enums and the inner data.
fn taken(class: &str, (name, types, optional, nullable, _): &Property, value: &Value) -> Result<Value> {
    let takes = |kind: &str| types.contains(&kind);
    if *value == Null {
        return if *nullable || takes("mixed") { Ok(Null) } else { Err(refused(class, name, value)) };
    }
    if is_optional(value) {
        return if *optional { Ok(value.clone()) } else { Err(refused(class, name, value)) };
    }
    for kind in types.iter().filter(|kind| class_of(kind).is_some()) {
        if matches!(value, Array(_)) || plain_object(value).is_some_and(|(given, _)| given == *kind) {
            return from(kind, value);
        }
    }
    for kind in types.iter().filter(|kind| kind.contains('\\') && class_of(kind).is_none()) {
        // A case of an enum is its value here.
        let mut cases = crate::factories::ENUMS.iter().filter(|(owner, ..)| owner == kind);
        if cases.any(|(.., case)| parse_json(case.as_bytes()).as_ref() == Some(value)) {
            return Ok(value.clone());
        }
        return Err(Box::new(Failed(format!("Could not cast enum: `{}` into a `{kind}`", shown(value)))));
    }
    let own = match value {
        Int(_) => "int",
        Float(_) => "float",
        Bool(_) => "bool",
        Text(_) => "string",
        Array(_) => "array",
        _ => "",
    };
    if takes("mixed") || takes(own) {
        return Ok(value.clone());
    }
    let number = || -> Option<Value> {
        let digits = String::from_utf8(if let Text(digits) = value { digits.clone() } else { return None }).ok()?;
        let digits = digits.trim();
        if !value.numeric() {
            return None;
        }
        match digits.parse::<i64>() {
            Ok(whole) if takes("int") => Some(Int(whole)),
            _ if takes("float") => digits.parse().ok().map(Float),
            _ => None,
        }
    };
    let turned = match value {
        Int(number) if takes("float") => Some(Float(*number as f64)),
        Float(number) if takes("int") && number.fract() == 0.0 && number.abs() < 9e15 => Some(Int(*number as i64)),
        Bool(is) if takes("int") => Some(Int(*is as i64)),
        Bool(is) if takes("float") => Some(Float(f64::from(u8::from(*is)))),
        Text(_) if number().is_some() => number(),
        Int(_) | Float(_) | Bool(_) if takes("string") => Some(text(&string(value)?)),
        Int(_) | Float(_) | Text(_) if takes("bool") => Some(Bool(value.truthy())),
        _ => None,
    };
    turned.ok_or_else(|| refused(class, name, value))
}

/// `SomeData::from([...])`.
pub fn from(class: &str, value: &Value) -> Result<Value> {
    let (class, gap, _, constructor, properties) = class_of(class).ok_or_else(|| format!("needs PHP ({}: no data class of the application)", short(class)))?;
    if !gap.is_empty() {
        return Err(format!("needs PHP (the data class {} has {gap})", short(class)).into());
    }
    let items = match value {
        Array(items) => items.clone(),
        Text(json) => match parse_json(json) {
            Some(Array(items)) => items,
            _ => return Err(format!("needs PHP ({}::from() of a text)", short(class)).into()),
        },
        // Another object with the same values.
        other => match plain_object(other) {
            Some((given, properties)) if given == *class => return Ok(object(class, properties)),
            _ => return Err(format!("needs PHP ({}::from() of {})", short(class), shown(other)).into()),
        },
    };
    let mut made = Vec::new();
    for property in *properties {
        let (name, _, optional, nullable, default) = property;
        let value = match (items.iter().find(|(key, _)| *key == text(name)), default) {
            (Some((_, given)), _) => taken(class, property, given)?,
            (None, Some("optional")) => object(OPTIONAL, Vec::new()),
            (None, Some(json)) => parse_json(json.as_bytes()).ok_or("a default of a data class")?,
            (None, None) if *optional => object(OPTIONAL, Vec::new()),
            (None, None) if *nullable => Null,
            (None, None) => return Err(Box::new(Failed(format!("Could not create `{class}`: the constructor requires {name}, which was not given")))),
        };
        made.push(((*name).to_owned(), value));
    }
    let made = object(class, made);
    if !constructor.is_empty() {
        let own = php(constructor, Vec::new()).and_then(|function| invoke(&function, vec![made.clone()]));
        own.map_err(|error| if error.to_string().contains("needs PHP") || error.is::<ServiceException>() { error } else { format!("needs PHP (the constructor of {}: {error})", short(class)).into() })?;
    }
    Ok(made)
}

/// `$data->toArray()`: what is Optional is not in it.
pub fn to_array(value: &Value) -> Result<Value> {
    let (class, properties) = plain_object(value).filter(|(class, _)| class_of(class).is_some()).ok_or("expected a data object")?;
    let mut items = Vec::new();
    for (name, value) in properties.iter().filter(|(_, value)| !is_optional(value)) {
        let value = match plain_object(value) {
            Some((inner, _)) if class_of(&inner).is_some() => to_array(value)?,
            Some((inner, _)) => return Err(format!("needs PHP (->{name} of {} is a {})", short(&class), short(&inner)).into()),
            None => value.clone(),
        };
        items.push((text(name), value));
    }
    Ok(Array(items))
}

pub fn to_json(value: &Value) -> Result<Value> {
    super::function("json_encode", vec![to_array(value)?])
}

/// The class and the arguments of a cast that is a data class.
fn cast_parts(cast: &str) -> Option<(&'static DataClass, Vec<&str>)> {
    let (class, arguments) = cast.split_once(':').unwrap_or((cast, ""));
    Some((class_of(class)?, arguments.split(',').collect()))
}

/// What the column stores for a value, when its cast is a data class.
pub fn stored(cast: &str, value: &Value) -> Result<Option<Value>> {
    let Some(((class, ..), arguments)) = cast_parts(cast) else { return Ok(None) };
    if *value == Null {
        return Ok(Some(Null));
    }
    let json = to_json(&from(class, value)?)?;
    Ok(Some(if arguments.contains(&"encrypted") { text(&encrypt_string(&string(&json)?)?) } else { json }))
}

/// What the model reads of the column, when its cast is a data class.
pub fn read(cast: &str, value: &Value) -> Result<Option<Value>> {
    let Some(((class, ..), arguments)) = cast_parts(cast) else { return Ok(None) };
    let value = match value {
        Null if arguments.contains(&"default") => list![],
        Null => return Ok(Some(Null)),
        Text(_) if arguments.contains(&"encrypted") => text(&decrypt_string(&string(value)?)?),
        value => value.clone(),
    };
    from(class, &value).map(Some)
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if class.trim_start_matches('\\') == OPTIONAL && name == "create" {
        return Ok(Some(object(OPTIONAL, Vec::new())));
    }
    let Some((class, ..)) = class_of(class) else { return Ok(None) };
    match (name, args) {
        ("from", []) => from(class, &list![]).map(Some),
        ("from", [value]) => from(class, value).map(Some),
        ("optional", [Null]) => Ok(Some(Null)),
        ("optional", [value]) => from(class, value).map(Some),
        _ => Ok(None),
    }
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    let Some((class, _, own_array, ..)) = class_of(&class) else { return Ok(None) };
    Ok(Some(match (name, args) {
        ("toArray", []) if own_array.is_empty() => to_array(target)?,
        ("transform" | "jsonSerialize", []) => to_array(target)?,
        ("toJson", []) => to_json(target)?,
        ("all", []) => Array(properties.into_iter().filter(|(_, value)| !is_optional(value)).map(|(name, value)| (text(&name), value)).collect()),
        _ => return Err(format!("needs PHP ({}->{name}(){}{own_array})", short(class), if own_array.is_empty() { "" } else { ": " }).into()),
    }))
}
