// The data objects of spatie/laravel-data that a model has as a cast or that a test makes, from what the package itself
// says of their properties. A class with PHP of its own on the way has none of this: factories.php says why.

const OPTIONAL: &str = "Spatie\\LaravelData\\Optional";

/// A property: its name, the types that it takes (`?` before an enum whose cast gives null for what is no case, and `!cast` for a cast or a transformer that only PHP has), whether it is Optional or null when nobody gives it, and its default
/// as JSON (`optional` for `new Optional`, and `new SomeData {...}` for another data object). Then its other name in what makes the object, the one in what the object gives,
/// and the data class of its items: empty without them.
pub type Property = (&'static str, &'static [&'static str], bool, bool, Option<&'static str>, [&'static str; 3]);

/// A data class.
pub struct DataClass {
    pub name: &'static str,
    /// What of it has no Rust form.
    pub gap: &'static str,
    /// Its `fromUser(User $user)` and the like, in order: the name, the types that it takes and its PHP, or nothing for
    /// one that has no Rust form.
    pub own: &'static [(&'static str, &'static [&'static str], &'static str)],
    /// Why its toArray() has none.
    pub array: &'static str,
    /// What its constructor does with the object, in PHP, and the methods that it calls.
    pub constructor: &'static str,
    pub methods: &'static [(&'static str, &'static str)],
    /// Why `new` of it has no Rust form.
    pub new: &'static str,
    /// In order.
    pub properties: &'static [Property],
    /// What the application does with the array before the package, as functions of the array and of the class.
    pub before: &'static [&'static str],
}

impl DataClass {
    pub const NONE: Self = Self { name: "", gap: "", own: &[], array: "", constructor: "", methods: &[], new: "", properties: &[], before: &[] };
}

pub fn class_of(name: &str) -> Option<&'static DataClass> {
    let name = name.trim_start_matches('\\');
    crate::factories::DATA_CLASSES.iter().find(|class| class.name == name)
}

/// The enum whose case a property of a data object is. One that can also be a text or a number of its own says nothing.
#[cfg(rust_data)]
pub fn enum_of(class: &str, property: &str) -> Option<&'static str> {
    let (_, types, ..) = class_of(class)?.properties.iter().find(|(name, ..)| *name == property)?;
    let own = types.iter().any(|kind| matches!(*kind, "mixed" | "string" | "int"));
    let mut enums = types.iter().filter(|kind| crate::factories::ENUMS.iter().any(|(owner, ..)| owner == *kind));
    enums.next().filter(|_| !own && enums.next().is_none()).copied()
}

fn is_optional(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == OPTIONAL)
}

fn refused(class: &str, property: &str, value: &Value) -> Box<dyn std::error::Error> {
    Box::new(Failed(format!("{class}::__construct(): Argument ${property} can't be {}", shown(value))))
}

/// What a parameter of these types gets of a value: PHP turns a scalar into another one of its type, the package makes
/// the enums and the inner data.
fn taken(class: &str, (name, types, optional, nullable, _, [.., items]): &Property, value: &Value) -> Result<Value> {
    let takes = |kind: &str| types.contains(&kind);
    if *value == Null {
        return if *nullable || takes("mixed") { Ok(Null) } else { Err(refused(class, name, value)) };
    }
    if is_optional(value) {
        return if *optional { Ok(value.clone()) } else { Err(refused(class, name, value)) };
    }
    if let Some(kind) = types.iter().find_map(|kind| kind.strip_prefix('?')) {
        let cases: Vec<Value> = crate::factories::ENUMS.iter().filter(|(owner, ..)| *owner == kind).filter_map(|(.., case)| parse_json(case.as_bytes())).collect();
        return match (value, cases.first()) {
            (Int(_), Some(Text(_))) | (Text(_), Some(Int(_))) => Err(refused(class, name, value)),
            _ => Ok(if cases.contains(value) { value.clone() } else { Null }),
        };
    }
    if let (Array(entries), false) = (value, items.is_empty()) {
        return Ok(Array(entries.iter().map(|(key, item)| Ok((key.clone(), from(items, item)?))).collect::<Result<_>>()?));
    }
    for kind in types.iter().filter(|kind| class_of(kind).is_some()) {
        if matches!(value, Array(_)) || plain_object(value).is_some_and(|(given, _)| given == *kind) {
            #[cfg(rust_data)]
            if class_of(kind).is_some_and(|class| !class.own.is_empty()) && data::objects::is_given_collection(value) {
                return Err(format!("needs PHP ({}::from() of a Collection, which has a {}() of its own)", short(kind), class_of(kind).map_or("", |class| class.own[0].0)).into());
            }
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
    turned(&takes, value)?.ok_or_else(|| refused(class, name, value))
}

/// The scalar that PHP makes of another one for a place that takes these types.
fn turned(takes: &dyn Fn(&str) -> bool, value: &Value) -> Result<Option<Value>> {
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
    Ok(match value {
        Int(number) if takes("float") => Some(Float(*number as f64)),
        Float(number) if takes("int") && number.fract() == 0.0 && number.abs() < 9e15 => Some(Int(*number as i64)),
        Bool(is) if takes("int") => Some(Int(*is as i64)),
        Bool(is) if takes("float") => Some(Float(f64::from(u8::from(*is)))),
        Text(_) if number().is_some() => number(),
        Int(_) | Float(_) | Bool(_) if takes("string") => Some(text(&string(value)?)),
        Int(_) | Float(_) | Text(_) if takes("bool") => Some(Bool(value.truthy())),
        _ => None,
    })
}

/// What the package gives to `from()` of the only enum of a property: PHP makes `'1'` the 1 of a case there.
fn cased(types: &[&str], value: &Value) -> Result<Value> {
    let mut enums = types.iter().filter(|kind| crate::factories::ENUMS.iter().any(|(owner, ..)| owner == *kind));
    let (Some(kind), None, false) = (enums.next(), enums.next(), types.iter().any(|kind| matches!(*kind, "mixed" | "string" | "int"))) else { return Ok(value.clone()) };
    let cases: Vec<Value> = crate::factories::ENUMS.iter().filter(|(owner, ..)| owner == kind).filter_map(|(.., case)| parse_json(case.as_bytes())).collect();
    let own = if matches!(cases.first(), Some(Int(_))) { "int" } else { "string" };
    if cases.contains(value) || !matches!(value, Int(_) | Float(_) | Bool(_) | Text(_)) {
        return Ok(value.clone());
    }
    Ok(turned(&|kind| kind == own, value)?.filter(|turned| cases.contains(turned)).unwrap_or_else(|| value.clone()))
}

/// A property whose cast or transformer is a class of PHP, which is not asked for null.
fn has_cast((_, types, ..): &Property, value: &Value) -> bool {
    types.contains(&"!cast") && *value != Null && !is_optional(value)
}

fn value_of_default(default: &str) -> Result<Value> {
    if default == "optional" {
        return Ok(object(OPTIONAL, Vec::new()));
    }
    let read = |json: &str| parse_json(json.as_bytes()).ok_or("a default of a data class");
    match default.strip_prefix("new ").and_then(|made| made.split_once(' ')) {
        Some((class, json)) => from(class, &read(json)?),
        None => Ok(read(default)?),
    }
}

/// Whether a parameter of these types takes a value as the package says it, which turns none into another. A text, a number
/// and an array are what they look like: `is_plain` says so before. None for an object whose parents nobody wrote down.
fn accepts(types: &[&str], value: &Value) -> Option<bool> {
    let own = match value {
        _ if types.contains(&"mixed") => return Some(true),
        Null => "null",
        Bool(_) => "bool",
        Int(_) => "int",
        Float(_) => "float",
        Text(_) => "string",
        Array(_) => "array",
        other => {
            let is = |kind: &&str| match (model(other), plain_object(other)) {
                (Some(found), _) => Some(found.class == **kind || info(&found.class).ok()?.ancestors.contains(kind)),
                (_, Some((class, _))) if class == **kind => Some(true),
                // No data object is a model or a collection.
                (_, Some((class, _))) if class_of(&class).is_some() && (info(kind).is_ok() || kind.starts_with("Illuminate\\")) => Some(false),
                (_, Some((class, _))) => super::language::kind_of(&class, kind),
                _ => None,
            };
            let known: Vec<Option<bool>> = types.iter().filter(|kind| kind.starts_with(|first: char| first.is_ascii_uppercase())).map(is).collect();
            return if known.contains(&Some(true)) { Some(true) } else { (!known.contains(&None)).then_some(false) };
        }
    };
    Some(types.contains(&own))
}

/// Whether what goes to the `from()` of a class with a `fromArray()` of its own is what it looks like here: PHP gives
/// that one no collection, and no case or date to one that takes a text.
#[cfg(rust_data)]
pub(super) fn is_plain(class: &str, given: &Expr, value: &Value, is_collection: bool) -> Result<()> {
    let Some(found) = class_of(class).filter(|class| !class.own.is_empty()) else { return Ok(()) };
    if matches!(given, Expr::Array(_)) || data::objects::is_written(given, value) {
        return Ok(());
    }
    let is_dated = matches!(value, Text(date) if date.len() >= 10 && date[..4].iter().all(u8::is_ascii_digit) && date[4] == b'-');
    let kinds: &[&str] = match value {
        Array(_) => &["Illuminate\\Support\\Collection"],
        Text(_) if is_dated => &["UnitEnum", "DateTimeInterface"],
        Text(_) | Int(_) => &["UnitEnum"],
        _ => &[],
    };
    for kind in kinds {
        if is_collection || data::objects::instance(given, value, kind)? == Some(true) {
            return Err(format!("needs PHP ({}::from() of a {}, which has a {}() of its own)", short(found.name), short(kind), found.own[0].0).into());
        }
    }
    Ok(())
}

/// What a `fromUser()` of the class makes: as the helper of the project says it, or its PHP.
fn made_by(class: &str, name: &str, code: &str, args: &[Value]) -> Result<Value> {
    if let Some(helper) = helper(&format!("{}::{name}", short(class))) {
        return helper(args.to_vec());
    }
    // A class that the data of the tests has whole.
    if code.is_empty() {
        if let Some(made) = super::language::static_method(class, name, args)? {
            return Ok(made);
        }
    }
    let refused = |why: &str| format!("needs PHP ({}::{name}() of {}{why}: a helper `{}::{name}` gets the same and gives the data object)", short(class), args.iter().map(shown).collect::<Vec<_>>().join(", "), short(class));
    if code.is_empty() {
        return Err(refused("").into());
    }
    let function = php(code, Vec::new())?;
    #[cfg(rust_data)]
    if let [value] = args {
        data::objects::passing_written(value);
    }
    let made = invoke(&function, args.to_vec());
    match made.map_err(|error| if is_refusal(&error.to_string()) || error.is::<ServiceException>() || error.is::<Failed>() { error } else { refused(&format!(": {error}")).into() })? {
        made if plain_object(&made).is_some_and(|(made, _)| class_of(&made).is_some()) => Ok(made),
        other => Err(refused(&format!(", which gives {}", shown(&other))).into()),
    }
}

/// `SomeData::from([...])`.
pub fn from(class: &str, value: &Value) -> Result<Value> {
    let &DataClass { name: class, gap, own, constructor, properties, before, .. } = class_of(class).ok_or_else(|| format!("needs PHP ({}: no data class of the application)", short(class)))?;
    // The package hands the value to the first of them that takes it.
    for &(name, types, code) in own {
        if accepts(types, value).ok_or_else(|| format!("needs PHP (whether {}::from() gives {} to its {name}())", short(class), shown(value)))? {
            return made_by(class, name, code, std::slice::from_ref(value));
        }
    }
    if !gap.is_empty() {
        return Err(format!("needs PHP (the data class {} has {gap})", short(class)).into());
    }
    let mut items = match value {
        Array(items) => items.clone(),
        Text(json) => match parse_json(json) {
            Some(Array(items)) => items,
            _ => return Err(format!("needs PHP ({}::from() of a text)", short(class)).into()),
        },
        // Another object with the same values.
        other => match plain_object(other) {
            Some((given, properties)) if given == class => return Ok(object(class, properties)),
            _ => return Err(format!("needs PHP ({}::from() of {})", short(class), shown(other)).into()),
        },
    };
    for first in before {
        let named = |property: &Property| object("stdClass", vec![("name".into(), text(property.0)), ("inputMappedName".into(), if property.5[0].is_empty() { Null } else { text(property.5[0]) })]);
        let of = object("stdClass", vec![("name".into(), text(class)), ("properties".into(), make_list(properties.iter().map(named).collect()))]);
        match invoke(&php(first, Vec::new())?, vec![Array(items), of])? {
            Array(left) => items = left,
            other => return Err(format!("needs PHP (what {} makes of its array: {})", short(class), shown(&other)).into()),
        }
    }
    let mut made = Vec::new();
    for property in properties {
        let (name, types, optional, nullable, default, [other, ..]) = property;
        // The name that it has outside goes before its own.
        let named = |name: &str| items.iter().find(|(key, _)| !name.is_empty() && *key == text(name));
        let value = match (named(other).or_else(|| named(name)), default) {
            (Some((_, given)), _) if has_cast(property, given) => return Err(format!("needs PHP (the data class {} has a cast in {name})", short(class)).into()),
            (Some((_, given)), _) => taken(class, property, &cased(types, given)?)?,
            (None, Some(default)) => value_of_default(default)?,
            (None, None) if *optional => object(OPTIONAL, Vec::new()),
            (None, None) if *nullable => Null,
            (None, None) => return Err(Box::new(Failed(format!("Could not create `{class}`: the constructor requires {name}, which was not given")))),
        };
        made.push(((*name).to_owned(), value));
    }
    constructed(class, constructor, object(class, made))
}

fn constructed(class: &str, constructor: &str, made: Value) -> Result<Value> {
    if !constructor.is_empty() {
        let given = plain_object(&made).map(|(_, properties)| properties.into_iter().map(|(_, value)| value)).into_iter().flatten();
        let own = php(constructor, Vec::new()).and_then(|function| invoke(&function, std::iter::once(made.clone()).chain(given).collect()));
        own.map_err(|error| if is_refusal(&error.to_string()) || error.is::<ServiceException>() { error } else { format!("needs PHP (the constructor of {}: {error})", short(class)).into() })?;
    }
    Ok(made)
}

/// `new SomeData($first, other: $second)`: PHP's own constructor, that turns no array into data and no text into a case.
pub fn new(class: &str, given: Vec<(Option<String>, Value)>) -> Result<Value> {
    let &DataClass { name: class, constructor, properties, new: gap, .. } = class_of(class).ok_or("a data class")?;
    if !gap.is_empty() {
        return Err(format!("needs PHP (new {}: its constructor has {gap})", short(class)).into());
    }
    let mut slots: Vec<Option<Value>> = vec![None; properties.len()];
    for (at, (name, value)) in given.into_iter().enumerate() {
        let place = match &name {
            Some(name) => properties.iter().position(|(own, ..)| own == name).ok_or_else(|| Failed(format!("Unknown named parameter ${name}")))?,
            None => at,
        };
        // PHP leaves out the arguments that a constructor doesn't have.
        if let Some(slot) = slots.get_mut(place) {
            if let (Some(_), Some(name)) = (&slot, &name) {
                return Err(exception_of("Error", &format!("Named parameter ${name} overwrites previous argument")));
            }
            *slot = Some(value);
        }
    }
    let mut made = Vec::new();
    for (property, given) in properties.iter().zip(slots) {
        let (name, types, _, _, default, [.., items]) = property;
        let value = match (given, default) {
            // An object of the application or a date: the type is what PHP looks at.
            (Some(value), _) if types.iter().any(|kind| kind.contains('\\') && class_of(kind).is_none() && !crate::factories::ENUMS.iter().any(|(owner, ..)| owner == kind)) => value,
            (Some(value @ Array(_)), _) if types.contains(&"array") && !items.is_empty() => value,
            (Some(value @ Array(_)), _) if !types.contains(&"array") && !types.contains(&"mixed") => return Err(refused(class, name, &value)),
            (Some(value), _) => taken(class, property, &value)?,
            (None, Some(default)) => value_of_default(default)?,
            (None, None) => return Err(Box::new(Failed(format!("Too few arguments to function {class}::__construct(): ${name}")))),
        };
        made.push(((*name).to_owned(), value));
    }
    constructed(class, constructor, object(class, made))
}

/// `$data->toArray()`: what is Optional is not in it.
pub fn to_array(value: &Value) -> Result<Value> {
    let (class, properties) = plain_object(value).filter(|(class, _)| class_of(class).is_some()).ok_or("expected a data object")?;
    let own = class_of(&class).ok_or("a data class")?.properties;
    let given = |name: &str, value: &Value| match plain_object(value) {
        Some((inner, _)) if class_of(&inner).is_some() => to_array(value),
        Some((inner, _)) => Err(format!("needs PHP (->{name} of {} is a {})", short(&class), short(&inner)).into()),
        None if model(value).is_some() => Err(format!("needs PHP (->{name} of {} is a model)", short(&class)).into()),
        None => Ok(value.clone()),
    };
    let mut items = Vec::new();
    for (name, value) in properties.iter().filter(|(_, value)| !is_optional(value)) {
        let property = own.iter().find(|(own, ..)| own == name);
        if property.is_some_and(|property| has_cast(property, value)) {
            return Err(format!("needs PHP (the data class {} has a cast in {name})", short(&class)).into());
        }
        let known = property.map(|(.., names)| names);
        let value = match (value, known) {
            (Array(entries), Some([_, _, of])) if !of.is_empty() => Array(entries.iter().map(|(key, item)| Ok((key.clone(), given(name, item)?))).collect::<Result<_>>()?),
            _ => given(name, value)?,
        };
        let outside = known.map(|[_, outside, _]| *outside).filter(|outside| !outside.is_empty());
        items.push((text(outside.unwrap_or(name)), value));
    }
    Ok(Array(items))
}

pub fn to_json(value: &Value) -> Result<Value> {
    super::function("json_encode", vec![to_array(value)?])
}

/// The class and the arguments of a cast that is a data class.
fn cast_parts(cast: &str) -> Option<(&'static str, Vec<&str>)> {
    let (class, arguments) = cast.split_once(':').unwrap_or((cast, ""));
    Some((class_of(class)?.name, arguments.split(',').collect()))
}

/// The package's own cast for a list of data objects: `DataCollection::class.':'.SomeData::class`.
pub const COLLECTION: &str = "Spatie\\LaravelData\\DataCollection";

/// The class of the items and the other arguments of a cast that is a list of data objects. An abstract class keeps which
/// one each item is, and has no entry here.
fn list_parts(cast: &str) -> Option<(&'static str, Vec<&str>)> {
    let (class, rest) = cast.trim_start_matches('\\').strip_prefix(COLLECTION)?.strip_prefix(':')?.split_once(',').unwrap_or((cast.split_once(':')?.1, ""));
    Some((class_of(class)?.name, rest.split(',').collect()))
}

/// The items of a list as their arrays, and any other value as it is.
pub fn items_to_array(value: Value) -> Result<Value> {
    let is_data = |item: &Value| plain_object(item).is_some_and(|(class, _)| class_of(&class).is_some());
    match value {
        Array(items) if items.iter().any(|(_, item)| is_data(item)) => {
            Ok(Array(items.into_iter().map(|(key, item)| Ok((key, if is_data(&item) { method(&item, "toArray", &[])?.unwrap_or(Null) } else { item }))).collect::<Result<_>>()?))
        }
        value => Ok(value),
    }
}

/// What the column stores for a value, when its cast is a data class.
pub fn stored(cast: &str, value: &Value) -> Result<Option<Value>> {
    if let Some((class, arguments)) = list_parts(cast) {
        let items = match value {
            Null => return Ok(Some(Null)),
            Array(items) if plain_object(value).is_none() => items,
            other => return Err(format!("needs PHP ({} in a column of data objects)", shown(other)).into()),
        };
        let items = items.iter().map(|(key, item)| Ok((key.clone(), to_array(&if matches!(item, Array(_)) { from(class, item)? } else { item.clone() })?))).collect::<Result<_>>()?;
        let json = super::function("json_encode", vec![Array(items)])?;
        return Ok(Some(if arguments.contains(&"encrypted") { text(&encrypt_string(&string(&json)?)?) } else { json }));
    }
    let Some((class, arguments)) = cast_parts(cast) else { return Ok(None) };
    if *value == Null {
        return Ok(Some(Null));
    }
    let json = to_json(&from(class, value)?)?;
    Ok(Some(if arguments.contains(&"encrypted") { text(&encrypt_string(&string(&json)?)?) } else { json }))
}

/// What the model reads of the column, when its cast is a data class.
pub fn read(cast: &str, value: &Value) -> Result<Option<Value>> {
    if let Some((class, arguments)) = list_parts(cast) {
        let json = match value {
            Null => return Ok(Some(if arguments.contains(&"default") { list![] } else { Null })),
            value if arguments.contains(&"encrypted") => decrypt_string(&string(value)?)?,
            value => string(value)?,
        };
        let Some(Array(items)) = parse_json(json.as_bytes()) else { return Err(format!("needs PHP (a column of data objects that holds {json})").into()) };
        return Ok(Some(Array(items.iter().map(|(key, item)| Ok((key.clone(), from(class, item)?))).collect::<Result<_>>()?)));
    }
    let Some((class, arguments)) = cast_parts(cast) else { return Ok(None) };
    let value = match value {
        Null if arguments.contains(&"default") => list![],
        Null => return Ok(Some(Null)),
        Text(_) if arguments.contains(&"encrypted") => text(&decrypt_string(&string(value)?)?),
        value => value.clone(),
    };
    // The package decodes the column itself, so a fromArray() of the class gets its array.
    let decoded = if let Text(json) = &value { parse_json(json).filter(|items| matches!(items, Array(_))) } else { None };
    from(class, &decoded.unwrap_or(value)).map(Some)
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if class.trim_start_matches('\\') == OPTIONAL && name == "create" {
        return Ok(Some(object(OPTIONAL, Vec::new())));
    }
    let Some(&DataClass { name: class, own, .. }) = class_of(class) else { return Ok(None) };
    if let Some((_, _, code)) = own.iter().find(|(known, ..)| *known == name) {
        return made_by(class, name, code, args).map(Some);
    }
    match (name, args) {
        ("from", []) if !own.is_empty() => Err(format!("needs PHP ({}::from() of nothing, which has a {}() of its own)", short(class), own[0].0).into()),
        ("from", []) => from(class, &list![]).map(Some),
        ("from", [value]) => from(class, value).map(Some),
        ("optional", [Null]) => Ok(Some(Null)),
        ("optional", [value]) => from(class, value).map(Some),
        _ => Ok(None),
    }
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    let Some(&DataClass { name: class, array: own_array, methods, .. }) = class_of(&class) else { return Ok(None) };
    if let Some((_, function)) = methods.iter().find(|(own, _)| *own == name) {
        return invoke(&php(function, Vec::new())?, std::iter::once(target.clone()).chain(args.iter().cloned()).collect()).map(Some);
    }
    // A helper of the project says what a method of its class does, as with any other class.
    if let Some(helper) = helper(&format!("{}->{name}", short(class))) {
        return helper(std::iter::once(target.clone()).chain(args.iter().cloned()).collect()).map(Some);
    }
    Ok(Some(match (name, args) {
        ("toArray", []) if own_array.is_empty() => to_array(target)?,
        ("transform" | "jsonSerialize", []) => to_array(target)?,
        ("toJson", []) => to_json(target)?,
        ("all", []) => Array(properties.into_iter().filter(|(_, value)| !is_optional(value)).map(|(name, value)| (text(&name), value)).collect()),
        _ => return Err(format!("needs PHP ({}->{name}(){}{own_array})", short(class), if own_array.is_empty() { "" } else { ": " }).into()),
    }))
}
