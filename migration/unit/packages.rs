// What the tests ask of packages of PHP that keep their data in the database: the roles and permissions of
// spatie/laravel-permission, the texts of spatie/laravel-translatable and the features of laravel/pennant. Compiled inside backend.rs, as models.rs.
use super::answers::list_of;
use super::data::{delete_rows, has_own, model_property, put_row, query_method};

/// What `Feature::for(...)` gives.
const SCOPED: &str = "Laravel\\Pennant\\PendingScopedFeatureInteraction";

/// `collect($given)->flatten()`.
fn flat(values: &[Value]) -> Result<Vec<Value>> {
    let items: Vec<_> = values.iter().map(|value| (Null, value.clone())).collect();
    Ok(super::answers::wrapped(&collected(&items, "flatten", &[])?.ok_or("a list")?))
}

/// An exception of a package, which says it in the language of the application.
fn refused(class: &str, line: &str, values: &[(&str, &str)]) -> Result<Box<dyn std::error::Error>> {
    let values = Array(values.iter().map(|(name, value)| (text(name), text(value))).collect());
    let message = function("__", vec![text(line), values])?;
    let classes = list![class, "InvalidArgumentException", "LogicException", "Exception", "Throwable"];
    Ok(Box::new(ServiceException { binding: None, code: None, classes, message, exception: Null }))
}

// --- Texts in each language ---------------------------------------------------------

type Translatable = (&'static str, &'static [&'static str], bool, Option<&'static str>, bool, bool);

/// The settings of a model whose column has a text for each language.
pub fn translatable(info: &ModelInfo, column: &str) -> Option<&'static Translatable> {
    crate::app_facts::TRANSLATABLE.iter().find(|(class, columns, ..)| *class == info.class && columns.contains(&column))
}

fn fallback(settings: &Translatable) -> Result<translations::Fallback> {
    let locale = match settings.3 {
        Some(locale) => Some(locale.to_owned()),
        None => match function("config", vec![text("app.fallback_locale")])? {
            Null => None,
            locale => Some(string(&locale)?),
        },
    };
    Ok(translations::Fallback { locale, any: settings.4 })
}

/// The text of a language, or with `falls` the one that the settings say in its place, which are read only then.
fn text_of(settings: &Translatable, stored: &Value, locale: &str, falls: bool) -> Result<Value> {
    let has_it = translations::all(stored)?.iter().any(|(known, _)| *known == text(locale));
    let fallback = if falls && !has_it { Some(fallback(settings)?) } else { None };
    translations::one(stored, locale, fallback.as_ref())
}

fn language() -> Result<String> {
    string(&static_call("App", "getLocale", Vec::new())?)
}

/// What a column of those reads: the text of the language of the application.
pub fn translation(info: &ModelInfo, column: &str, stored: &Value) -> Result<Option<Value>> {
    if crate::app_facts::UNTRANSLATED.iter().any(|(class, columns)| *class == info.class && columns.contains(&column)) {
        return Err(format!("needs PHP (the {column} of {}, which reads its texts in a way of its own)", short(info.class)).into());
    }
    // Another package may read the columns of a model, which then gives all the texts.
    let Some(settings) = translatable(info, column).filter(|settings| settings.5) else { return Ok(None) };
    text_of(settings, stored, &language()?, settings.2).map(Some)
}

/// What a column of those stores for a value, over what it had.
pub fn translated(info: &ModelInfo, column: &str, before: Option<&Value>, value: &Value) -> Result<Option<Value>> {
    if translatable(info, column).is_none() {
        return Ok(None);
    }
    translations::set(before.unwrap_or(&Null), &language()?, value).map(Some)
}

fn texts(target: &Value, info: &ModelInfo, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((_, columns, ..)) = crate::app_facts::TRANSLATABLE.iter().find(|(class, ..)| *class == info.class) else { return Ok(None) };
    if has_own(info, name) {
        return Ok(None);
    }
    let of = |column: &Value| -> Result<(String, Value, &'static Translatable)> {
        let column = string(column)?;
        let settings = translatable(info, &column).ok_or_else(|| format!("needs PHP (->{name}() of {column}, which {} doesn't translate)", short(info.class)))?;
        let stored = attribute(target, &column)?;
        Ok((column, stored, settings))
    };
    let read = |column: &Value, locale: &Value, falls: bool| -> Result<Value> {
        let (_, stored, settings) = of(column)?;
        text_of(settings, &stored, &string(locale)?, falls)
    };
    Ok(Some(match (name, args) {
        ("getTranslation" | "translate" | "getTranslationWithFallback", [column, locale]) => read(column, locale, true)?,
        ("translate", [column]) => read(column, &text(""), true)?,
        ("getTranslation" | "translate", [column, locale, falls]) => read(column, locale, falls.truthy())?,
        ("getTranslationWithoutFallback", [column, locale]) => read(column, locale, false)?,
        ("getTranslations", [column @ Text(_)]) => Array(translations::all(&of(column)?.1)?),
        ("getTranslations", [] | [Null]) => Array(columns.iter().map(|column| Ok((text(column), Array(translations::all(&of(&text(column))?.1)?)))).collect::<Result<_>>()?),
        ("getTranslatedLocales", [column]) => list_of(translations::all(&of(column)?.1)?.into_iter().map(|(locale, _)| locale)),
        ("hasTranslation", [column, rest @ ..]) if rest.len() <= 1 => {
            let locale = match rest.first().filter(|locale| locale.truthy()) {
                Some(locale) => string(locale)?,
                None => language()?,
            };
            Bool(translations::all(&of(column)?.1)?.iter().any(|(known, _)| *known == text(&locale)))
        }
        ("isTranslatableAttribute", [column]) => Bool(translatable(info, &string(column)?).is_some()),
        ("getTranslatableAttributes", []) => list_of(columns.iter().map(|column| text(column))),
        ("setTranslation", [column, locale, value]) => {
            let (_, stored, _) = of(column)?;
            // An array is the text of one language here, whatever its keys are.
            let mut texts = Array(translations::all(&stored)?);
            texts.put(locale.clone(), value.clone())?;
            put_texts(target, column, texts)?
        }
        ("setTranslations", [column, Array(given)]) => {
            of(column)?;
            fill(target, &[(column.clone(), Array(given.clone()))])?;
            target.clone()
        }
        ("replaceTranslations", [column, Array(given)]) => {
            of(column)?;
            put_texts(target, column, Array(given.clone()))?
        }
        _ => return Ok(None),
    }))
}

/// Gives a column these texts and no other.
fn put_texts(target: &Value, column: &Value, texts: Value) -> Result<Value> {
    fill(target, &[(column.clone(), Array(Vec::new())), (column.clone(), texts)])?;
    Ok(target.clone())
}

/// What `app(PermissionRegistrar::class)` gives.
pub const REGISTRAR: &str = "Spatie\\Permission\\PermissionRegistrar";

/// The registrar, with the names of the columns that its tables of many to many have for a permission and for a role.
pub fn registrar() -> Value {
    // A key that the configuration doesn't have is one without a name of its own.
    let named = |key: &str, default: &str| super::read_config(&format!("permission.column_names.{key}"), Some(&Null)).ok().filter(Value::truthy).unwrap_or_else(|| text(default));
    object(REGISTRAR, vec![("pivotPermission".into(), named("permission_pivot_key", "permission_id")), ("pivotRole".into(), named("role_pivot_key", "role_id"))])
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some((class, properties)) = plain_object(target) {
        return match (class.as_str(), name) {
            (SCOPED, _) => features(&properties, name, args).map(Some),
            // It keeps the roles and the permissions of PHP; each question here reads the rows again.
            (REGISTRAR, "forgetCachedPermissions") if args.is_empty() => Ok(Some(Bool(true))),
            _ => Ok(None),
        };
    }
    let Some(found) = model(target) else { return Ok(None) };
    if of_cached_query(&found.class, name, args) {
        let class = info(&found.class)?;
        return Ok(Some(query_new(text(class.class), class.table)));
    }
    if let Some(value) = texts(target, info(&found.class)?, name, args)? {
        return Ok(Some(value));
    }
    let Some(guards) = crate::app_facts::GUARDED.iter().find(|(class, ..)| *class == found.class) else { return Ok(None) };
    // What the application writes over the package's is of its PHP.
    if !NAMES.contains(&name) || has_own(info(&found.class)?, name) {
        return Ok(None);
    }
    permissions(target, guards, name, args)
}

/// What the package that keeps queries in the cache adds to one. The evaluator reads the database each
/// time, so nothing is kept to forget, and it gives the query again, as Laravel does with what its own
/// builder doesn't answer.
pub fn of_cached_query(class: &str, name: &str, args: &[Value]) -> bool {
    let known = match (name, args) {
        ("dontCache" | "doNotCache", [] | [Bool(true)]) | ("flushQueryCache", [] | [Array(_)]) | ("flushQueryCacheWithTag", [Text(_)]) => true,
        _ => false,
    };
    known && crate::app_facts::CACHED.contains(&class) && info(class).is_ok_and(|info| !has_own(info, name))
}

pub fn static_call_of(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let class = class.trim_start_matches('\\');
    if matches!(class, "Feature" | "Laravel\\Pennant\\Feature") && has_features() {
        // The project may say how the application in Rust has what the test defines.
        if name == "define" && helper("Feature::define").is_some() {
            return Ok(None);
        }
        return Ok(Some(match (name, args) {
            ("for", scopes) => object(SCOPED, vec![("scope".into(), list_of(scopes.to_vec()))]),
            // What a scope has in the table stays: only a scope without a value asks a definition again.
            ("flushCache", _) => {
                STATE.with_borrow_mut(|state| state.asked_features = false);
                #[cfg(all(rust_data, not(php_application)))]
                if in_memory() {
                    super::features::purge(None)?;
                }
                Null
            }
            // The next one has the features that are classes, and none that the test defined before.
            ("forgetDrivers", []) => {
                STATE.with_borrow_mut(|state| {
                    state.asked_features = false;
                    state.features.clear();
                });
                #[cfg(all(rust_data, not(php_application)))]
                if in_memory() {
                    super::features::purge(None)?;
                }
                Null
            }
            // A scope of this store has every name of its model.
            ("useMorphMap", [] | [Bool(_)]) if in_memory() => Null,
            ("useMorphMap", [] | [Bool(_)]) if crate::app_facts::PENNANT.first().is_some_and(|(_, by_map)| args.first().is_none_or(Value::truthy) == *by_map) => Null,
            ("useMorphMap", _) => return Err("needs PHP (Feature::useMorphMap() that the application in Rust doesn't have)".into()),
            // The class answers for itself, as it does without this.
            ("define", [feature]) if definition(&string(feature)?).is_none() => Null,
            ("define", [feature, resolver]) => define(&string(feature)?, resolver)?,
            ("activateForEveryone", [names]) => for_everyone(names, Bool(true))?,
            ("activateForEveryone", [names, value]) => for_everyone(names, value.clone())?,
            ("deactivateForEveryone", [names]) => for_everyone(names, Bool(false))?,
            #[cfg(all(rust_data, not(php_application)))]
            ("purge", []) if in_memory() => {
                super::features::purge(None)?;
                Null
            }
            #[cfg(all(rust_data, not(php_application)))]
            ("purge", [names]) if in_memory() => {
                super::features::purge(Some(&names_of(names)?))?;
                Null
            }
            ("purge", []) => {
                delete_rows(crate::app_facts::PENNANT[0].0, &[])?;
                Null
            }
            ("purge", [names]) => {
                let names: Vec<Value> = names_of(names)?.iter().map(|name| text(name)).collect();
                delete_rows(crate::app_facts::PENNANT[0].0, &[list!["name", "in", list_of(names)]])?;
                Null
            }
            // Without a scope, that of who is signed in.
            _ if crate::app_facts::OWN_SCOPE => return Err("needs PHP (Feature::resolveScopeUsing(), which says who a feature without a scope is for)".into()),
            _ => features(&[("scope".into(), list![steps_user()])], name, args)?,
        }));
    }
    let Some(&(permission, role)) = crate::app_facts::ROLES.first() else { return Ok(None) };
    let known = |known: &'static str| (class == known || !class.contains('\\') && class == short(known)).then_some(known);
    // A test may name the class of the package, which that of the application extends.
    let own = |package: &str, own: &'static str| (class == package).then_some(own);
    let given = known(permission).or_else(|| known(role)).or_else(|| own("Spatie\\Permission\\Models\\Permission", permission)).or_else(|| own("Spatie\\Permission\\Models\\Role", role));
    match given {
        Some(class) if !crate::factories::MODEL_METHODS.iter().any(|(owner, method, _)| *owner == class && *method == name) => catalogue(class, class == permission, name, args),
        _ => Ok(None),
    }
}

pub fn steps_user() -> Value {
    STATE.with_borrow(|state| state.actor.as_ref().map(|(user, _)| user.clone())).unwrap_or(Null)
}

// --- Roles and permissions -----------------------------------------------------------------

const NAMES: &[&str] = &[
    "givePermissionTo", "syncPermissions", "revokePermissionTo", "assignRole", "syncRoles", "removeRole", "hasPermissionTo", "checkPermissionTo", "hasAnyPermission",
    "hasAllPermissions", "hasDirectPermission", "getPermissionNames", "getPermissionsViaRoles", "getDirectPermissions", "getAllPermissions",
    "forgetCachedPermissions",
];

fn permissions(target: &Value, guards: &(&'static str, &'static str, &'static [&'static str]), name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some(&(permission, role)) = crate::app_facts::ROLES.first() else { return Ok(None) };
    let of_role = guards.0 == role;
    // A role has the guard of its row.
    let own = attribute(target, "guard_name").ok().filter(|guard| *guard != Null).map(|guard| string(&guard)).transpose()?;
    let all: Vec<String> = own.clone().map_or_else(|| guards.2.iter().map(|&guard| guard.to_owned()).collect(), |guard| vec![guard]);
    let guard = own.unwrap_or_else(|| guards.1.to_owned());
    let (class, relation) = if matches!(name, "assignRole" | "syncRoles" | "removeRole") { (role, "roles") } else { (permission, "permissions") };
    // The keys of those that the call names, whose guard is one of the model's.
    let collected = |values: &[Value]| -> Result<Vec<Value>> {
        let mut keys = Vec::new();
        for value in flat(values)? {
            if value == Null || value == text("") {
                continue;
            }
            let found = one_of(class, class == permission, None, &value, &guard)?;
            let id = key(&found)?;
            if keys.contains(&id) {
                continue;
            }
            let has = string(&attribute(&found, "guard_name")?)?;
            if !all.contains(&has) {
                return Err(refused("Spatie\\Permission\\Exceptions\\GuardDoesNotMatch", "The given role or permission should use guard `:expected` instead of `:given`.", &[("expected", &all.join(", ")), ("given", &has)])?);
            }
            keys.push(id);
        }
        Ok(keys)
    };
    let saved = model(target).is_some_and(|found| found.exists);
    let attach = |keys: Vec<Value>| -> Result<()> {
        if !saved {
            return Err(format!("needs PHP ({name}() of a model that is not saved)").into());
        }
        let mut has = Vec::new();
        for (_, one) in array_items(model_property(target, relation)?) {
            has.push(key(&one)?);
        }
        pivot(target, relation, "attach", &[list_of(keys.into_iter().filter(|key| !has.contains(key)))])?;
        #[cfg(rust_events)]
        events::forget(target, relation);
        Ok(())
    };
    let detach = |keys: Option<Vec<Value>>| -> Result<()> {
        pivot(target, relation, "detach", &keys.map(list_of).into_iter().collect::<Vec<_>>())?;
        #[cfg(rust_events)]
        events::forget(target, relation);
        Ok(())
    };
    // Those that it has of its own, and through its roles.
    let direct = || -> Result<Vec<Value>> { Ok(array_items(model_property(target, "permissions")?).into_iter().map(|(_, one)| one).collect()) };
    let through_roles = || -> Result<Vec<Value>> {
        let mut all = Vec::new();
        if !of_role {
            for (_, role) in array_items(model_property(target, "roles")?) {
                all.extend(array_items(model_property(&role, "permissions")?).into_iter().map(|(_, one)| one));
            }
        }
        Ok(all)
    };
    let holds = |value: &Value, guard: &str, roles: bool| -> Result<bool> {
        let id = key(&one_of(permission, true, None, value, guard)?)?;
        let mut has = direct()?;
        if roles {
            has.extend(through_roles()?);
        }
        for one in has {
            if key(&one)? == id {
                return Ok(true);
            }
        }
        Ok(false)
    };
    // One that does not exist is one that it hasn't.
    let checked = |value: &Value, guard: &str| match holds(value, guard, true) {
        Err(error) if error.downcast_ref::<ServiceException>().is_some_and(|thrown| array_items(thrown.classes.clone()).first().is_some_and(|(_, class)| *class == text("Spatie\\Permission\\Exceptions\\PermissionDoesNotExist"))) => Ok(false),
        answer => answer,
    };
    let guard_of = |given: Option<&Value>| match given {
        None | Some(Null) => Ok(guard.clone()),
        Some(given) => string(given),
    };
    Ok(Some(match (name, args) {
        ("givePermissionTo" | "assignRole", values) => {
            attach(collected(values)?)?;
            target.clone()
        }
        ("syncPermissions" | "syncRoles", values) => {
            let keys = collected(values)?;
            if saved {
                detach(None)?;
            }
            attach(keys)?;
            target.clone()
        }
        ("revokePermissionTo", [_]) | ("removeRole", _) => {
            detach(Some(collected(args)?))?;
            target.clone()
        }
        ("hasPermissionTo", [value, given @ ..]) => Bool(holds(value, &guard_of(given.first())?, true)?),
        ("checkPermissionTo", [value, given @ ..]) => Bool(checked(value, &guard_of(given.first())?)?),
        ("hasDirectPermission", [value]) => Bool(holds(value, &guard, false)?),
        ("hasAnyPermission" | "hasAllPermissions", values) => {
            let wanted = flat(values)?;
            let any = name == "hasAnyPermission";
            for value in &wanted {
                if checked(value, &guard)? == any {
                    return Ok(Some(Bool(any)));
                }
            }
            Bool(!any)
        }
        // Each question here reads the rows again.
        ("forgetCachedPermissions", []) => Null,
        ("getPermissionNames", []) => list_of(direct()?.iter().map(|one| attribute(one, "name")).collect::<Result<Vec<_>>>()?),
        ("getDirectPermissions", []) => list_of(direct()?),
        // PHP orders these by all that the models are; no test that says an order gets one that is not its own.
        ("getPermissionsViaRoles", []) => sorted(through_roles()?)?,
        ("getAllPermissions", []) => {
            // merge() keeps one model of each key.
            let mut found: Vec<(Value, Value)> = Vec::new();
            for one in direct()?.into_iter().chain(through_roles()?) {
                let id = key(&one)?;
                match found.iter_mut().find(|(known, _)| *known == id) {
                    Some(entry) => entry.1 = one,
                    None => found.push((id, one)),
                }
            }
            sorted(found.into_iter().map(|(_, one)| one).collect())?
        }
        _ => return Ok(None),
    }))
}

/// Models in the order of their keys, which is what comparing two rows of the same columns begins with.
fn sorted(models: Vec<Value>) -> Result<Value> {
    let mut keyed = models.into_iter().map(|one| Ok((int_of(&key(&one)?)?, one))).collect::<Result<Vec<_>>>()?;
    keyed.sort_by_key(|(key, _)| *key);
    Ok(list_of(keyed.into_iter().map(|(_, one)| one)))
}

/// `PermissionRegistrar::isUid()`: a UUID or a ULID.
fn is_uid(name: &str) -> bool {
    let of_hex = |lengths: &[usize]| name.split('-').map(str::len).eq(lengths.iter().copied()) && name.bytes().all(|byte| byte == b'-' || byte.is_ascii_hexdigit());
    of_hex(&[8, 4, 4, 4, 12]) || name.len() == 26 && name.as_bytes()[0] <= b'7' && name.bytes().all(|byte| byte.is_ascii_alphanumeric() && !matches!(byte.to_ascii_uppercase(), b'I' | b'L' | b'O' | b'U'))
}

/// The role or the permission that a name, a key, an enum or the model itself is. Without a column, the look of the
/// value tells which one it is.
fn one_of(class: &'static str, permission: bool, column: Option<&str>, value: &Value, guard: &str) -> Result<Value> {
    if let Some(found) = model(value) {
        // The package takes any model of its contract, and its own reads the same table.
        let of_the_package = if permission { "Spatie\\Permission\\Models\\Permission" } else { "Spatie\\Permission\\Models\\Role" };
        let same = found.class == class || found.class == of_the_package && info(of_the_package)?.table == info(class)?.table;
        return if same { Ok(value.clone()) } else { Err(format!("needs PHP ({} in the place of {})", short(&found.class), short(class)).into()) };
    }
    let (column, given) = match value {
        Int(_) | Text(_) if column.is_some() => (column.unwrap_or_default(), string(value)?),
        Int(id) => (info(class)?.key, id.to_string()),
        Text(_) => {
            let name = string(value)?;
            (if is_uid(&name) { info(class)?.key } else { "name" }, name)
        }
        other => return Err(format!("needs PHP (a role or a permission that is {})", shown(other)).into()),
    };
    let found = named(class, column, value, guard)?;
    if found != Null {
        return Ok(found);
    }
    let (exception, line, place) = match (permission, column == "name") {
        (true, true) => ("PermissionDoesNotExist", "There is no permission named `:permission` for guard `:guard`.", "permission"),
        (true, false) => ("PermissionDoesNotExist", "There is no [permission] with ID `:id` for guard `:guard`.", "id"),
        (false, true) => ("RoleDoesNotExist", "There is no role named `:role` for guard `:guard`.", "role"),
        (false, false) => ("RoleDoesNotExist", "There is no role with ID `:id` for guard `:guard`.", "id"),
    };
    Err(refused(&format!("Spatie\\Permission\\Exceptions\\{exception}"), line, &[(place, &given), ("guard", guard)])?)
}

fn named(class: &'static str, column: &str, value: &Value, guard: &str) -> Result<Value> {
    let query = static_call(class, "query", Vec::new())?;
    let query = query_method(&query, "where", &[text(column), value.clone()])?;
    query_method(&query_method(&query, "where", &[text("guard_name"), text(guard)])?, "first", &[])
}

/// `Permission::findOrCreate('x')` and the other ways that the package gives to have one.
fn catalogue(class: &'static str, permission: bool, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let default = crate::app_facts::GUARDED.iter().find(|(known, ..)| *known == class).map_or("web", |(_, guard, _)| guard);
    let guard = match args.get(1) {
        None | Some(Null) => default.to_owned(),
        Some(guard) => string(guard)?,
    };
    Ok(Some(match (name, args) {
        ("findByName", [value, ..]) => one_of(class, permission, Some("name"), value, &guard)?,
        ("findById", [value, ..]) => one_of(class, permission, Some(info(class)?.key), value, &guard)?,
        ("findOrCreate", [value, ..]) => match named(class, "name", value, &guard)? {
            Null => static_call(class, "forceCreate", vec![array!["name" => value.clone(), "guard_name" => guard.as_str()]])?,
            found => found,
        },
        ("create", [Array(attributes)]) => {
            let mut attributes = attributes.clone();
            if !attributes.iter().any(|(column, value)| *column == text("guard_name") && *value != Null) {
                attributes.retain(|(column, _)| *column != text("guard_name"));
                attributes.push((text("guard_name"), text(default)));
            }
            let value = |name: &str| attributes.iter().find(|(column, _)| *column == text(name)).map(|(_, value)| value.clone());
            let (wanted, guard) = (value("name").ok_or("a role without its name")?, string(&value("guard_name").unwrap_or(Null))?);
            if let Text(_) = wanted {
                if named(class, "name", &wanted, &guard)? != Null {
                    let (exception, line, place) = if permission { ("PermissionAlreadyExists", "A `:permission` permission already exists for guard `:guard`.", "permission") } else { ("RoleAlreadyExists", "A role `:role` already exists for guard `:guard`.", "role") };
                    return Err(refused(&format!("Spatie\\Permission\\Exceptions\\{exception}"), line, &[(place, &string(&wanted)?), ("guard", &guard)])?);
                }
            }
            return super::data::static_call(class, "create", &[Array(attributes)]);
        }
        _ => return Ok(None),
    }))
}

// --- Features --------------------------------------------------------------------------------

/// The names of the features that a call gives: their classes, or those that these say.
fn names_of(value: &Value) -> Result<Vec<String>> {
    flat(std::slice::from_ref(value))?.iter().map(|name| Ok(name_of(&string(name)?))).collect()
}

fn name_of(feature: &str) -> String {
    crate::app_facts::FEATURES.iter().find(|(class, ..)| *class == feature).map_or(feature, |(_, name, _)| name).to_owned()
}

/// Whether Pennant keeps the values where the evaluator has them too.
fn has_features() -> bool {
    !crate::app_facts::PENNANT.is_empty() || in_memory()
}

/// Whether that is the store `array`, which the application in Rust shares: see features.rs.
pub fn in_memory() -> bool {
    cfg!(all(rust_data, not(php_application))) && !crate::browser_data::PAGE && crate::app_facts::PENNANT_ARRAY
}

/// Whether nothing of the application in PHP defines a feature, which is then off.
pub fn is_undefined(feature: &str) -> bool {
    let is = |known: &str| known == feature || known == "*";
    // Pennant asks any class that it is given.
    !feature.contains('\\') && !crate::app_facts::FEATURES.iter().any(|(class, name, _)| is(class) || is(name)) && !crate::app_facts::DEFINED_FEATURES.iter().any(|(name, _)| is(name))
}

/// How the table names who a feature is for.
pub fn scope_name(scope: &Value) -> Result<String> {
    if let Some(found) = model(scope) {
        let class = if crate::app_facts::PENNANT[0].1 { crate::app_facts::MORPH_CLASSES.iter().find(|(class, _)| *class == found.class).map_or(found.class.as_str(), |(_, name)| name) } else { &found.class };
        return Ok(format!("{class}|{}", string(&key(scope)?)?));
    }
    match scope {
        Null => Ok("__laravel_null".into()),
        Text(_) | Int(_) | Float(_) => string(scope),
        other => Err(format!("needs PHP (a feature for {})", shown(other)).into()),
    }
}

fn json(value: &Value) -> Result<Value> {
    json_text(value).map(|json| text(&json))
}

/// The value that a feature has for a scope.
fn stored(name: &str, scope: &Value) -> Result<Option<Value>> {
    has_own_scope(scope)?;
    #[cfg(all(rust_data, not(php_application)))]
    if in_memory() {
        return super::features::stored(name, scope);
    }
    let row = [(text("name"), text(name)), (text("scope"), text(&scope_name(scope)?))];
    let Some(found) = super::data::one_row(crate::app_facts::PENNANT[0].0, &row)? else { return Ok(None) };
    let stored = found.iter().find(|(column, _)| column == "value").map(|(_, value)| string(value)).transpose()?.ok_or("a feature without its value")?;
    Ok(Some(parse_json(stored.as_bytes()).ok_or("a feature whose value is no JSON")?))
}

fn put(name: &str, scope: &Value, value: &Value) -> Result<()> {
    has_own_scope(scope)?;
    #[cfg(all(rust_data, not(php_application)))]
    if in_memory() {
        return super::features::put(name, scope, value);
    }
    let row = [(text("name"), text(name)), (text("scope"), text(&scope_name(scope)?))];
    let now = text(&now());
    put_row(crate::app_facts::PENNANT[0].0, &row, &[(text("value"), json(value)?), (text("updated_at"), now.clone())], &[(text("created_at"), now)])
}

fn forget(name: &str, scope: &Value) -> Result<()> {
    has_own_scope(scope)?;
    #[cfg(all(rust_data, not(php_application)))]
    if in_memory() {
        return super::features::forget(name, scope);
    }
    delete_rows(crate::app_facts::PENNANT[0].0, &[list!["name", "=", name], list!["scope", "=", scope_name(scope)?.as_str()]]).map(drop)
}

/// A model may say itself how a feature names it, which only its class in PHP knows.
fn has_own_scope(scope: &Value) -> Result<()> {
    match model(scope).filter(|found| crate::app_facts::SCOPES.contains(&found.class.as_str())) {
        Some(found) => Err(format!("needs PHP (a feature for {}, which names itself as a scope)", short(&found.class)).into()),
        None => Ok(()),
    }
}

fn for_everyone(names: &Value, value: Value) -> Result<Value> {
    #[cfg(all(rust_data, not(php_application)))]
    if in_memory() {
        super::features::for_everyone(&names_of(names)?, &value)?;
        return Ok(Null);
    }
    let query = query_method(&static_call("DB", "table", vec![text(crate::app_facts::PENNANT[0].0)])?, "whereIn", &[text("name"), list_of(names_of(names)?.iter().map(|name| text(name)))])?;
    query_method(&query, "update", &[array!["value" => json(&value)?, "updated_at" => now().as_str()]])?;
    Ok(Null)
}

/// Whether a class is a feature whose values the application in Rust reads from the table.
pub fn is_feature(class: &str) -> bool {
    has_features() && crate::app_facts::FEATURES.iter().any(|(known, ..)| *known == class.trim_start_matches('\\'))
}

/// `Feature::define(Beta::class, fn (User $user) => ...)`: what answers for a scope that has no value yet.
#[derive(Clone)]
pub struct Defined {
    name: String,
    resolver: Value,
}

fn definition(feature: &str) -> Option<Defined> {
    let name = name_of(feature);
    STATE.with_borrow(|state| state.features.iter().find(|defined| defined.name == name).cloned())
}

/// The application in Rust can't ask the closure of a test: who is signed in gets its answer before each request, as a
/// value that is kept. A project whose application asks for others too says with `Feature::define` how it has it.
fn define(feature: &str, resolver: &Value) -> Result<Value> {
    // What was answered stays, and only the application knows for whom it asked.
    if !in_memory() && STATE.with_borrow(|state| state.asked_features) {
        return Err(format!("needs PHP (Feature::define() of {} after a request, which may have its value already)", short(feature)).into());
    }
    let name = name_of(feature);
    STATE.with_borrow_mut(|state| {
        state.features.retain(|defined| defined.name != name);
        state.features.push(Defined { name, resolver: resolver.clone() });
    });
    Ok(Null)
}

/// The answer of a definition for a scope, kept as Pennant keeps it unless the scope has a value.
fn defined_answer(defined: &Defined, scope: &Value) -> Result<Option<Value>> {
    keep(&defined.name, scope, &|| defined.answer(scope))
}

impl Defined {
    fn answer(&self, scope: &Value) -> Result<Value> {
        match &self.resolver {
            // Pennant doesn't ask one that can't take that there is nobody: the feature is off.
            resolver @ Callback(_) if *scope == Null && !takes_null(resolver) => Ok(Bool(false)),
            resolver @ Callback(_) => invoke(resolver, vec![scope.clone()]),
            value => Ok(value.clone()),
        }
    }
}

/// The features that the test answers itself: those that it defines, and those whose class it bound to an object.
#[cfg(all(rust_data, not(php_application)))]
pub fn answered_by_test() -> Vec<String> {
    let (mut names, bound) = STATE.with_borrow(|state| (state.features.iter().map(|defined| defined.name.clone()).collect::<Vec<_>>(), state.bound.iter().map(|(class, _)| class.clone()).collect::<Vec<_>>()));
    names.extend(bound.iter().filter(|class| is_feature(class)).map(|class| name_of(class)));
    names
}

/// What the test answers for a feature of those, which whoever asks keeps.
#[cfg(all(rust_data, not(php_application)))]
pub fn answer_of_test(name: &str, scope: &Value) -> Result<Option<Value>> {
    if let Some(defined) = definition(name) {
        return defined.answer(scope).map(Some);
    }
    let class = crate::app_facts::FEATURES.iter().find(|(_, known, _)| *known == name).map_or(name, |(class, ..)| class);
    super::doubles::resolved(class).map(|object| php("$object->resolve($scope)\0object\0scope", vec![object, scope.clone()])).transpose()
}

/// `app()->instance(Beta::class, new BetaForEveryone)`: Pennant asks that object, the first time that the application
/// wants the feature of who is signed in, and keeps the answer in the table.
pub fn ask_bound() -> Result<()> {
    // The application asks the test itself when it has to.
    if crate::app_facts::PENNANT.is_empty() {
        return Ok(());
    }
    STATE.with_borrow_mut(|state| state.asked_features = true);
    let user = steps_user();
    if user == Null {
        return Ok(());
    }
    for defined in STATE.with_borrow(|state| state.features.clone()) {
        defined_answer(&defined, &user)?;
    }
    for class in STATE.with_borrow(|state| state.bound.iter().map(|(class, _)| class.clone()).collect::<Vec<_>>()) {
        if is_feature(&class) {
            answered(&class, &user)?;
        }
    }
    Ok(())
}

/// What the object that the test bound as a feature answers for a scope, kept as Pennant keeps it.
fn answered(feature: &str, scope: &Value) -> Result<Option<Value>> {
    let Some(object) = super::doubles::resolved(feature) else { return Ok(None) };
    keep(&name_of(feature), scope, &|| php("$object->resolve($scope)\0object\0scope", vec![object.clone(), scope.clone()]))
}

/// The answer for a scope that has no value, which is its value from then on.
fn keep(name: &str, scope: &Value, answer: &dyn Fn() -> Result<Value>) -> Result<Option<Value>> {
    if stored(name, scope)?.is_some() {
        return Ok(None);
    }
    let answer = answer()?;
    put(name, scope, &answer)?;
    Ok(Some(answer))
}

/// `Feature::for($user)->activate(...)`: the rows that the application in Rust reads too.
fn features(properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let scopes = flat(&properties.iter().map(|(_, scope)| scope.clone()).collect::<Vec<_>>())?;
    let each = |names: &Value, work: &dyn Fn(&str, &Value) -> Result<()>| -> Result<Value> {
        for name in names_of(names)? {
            for scope in &scopes {
                work(&name, scope)?;
            }
        }
        Ok(Null)
    };
    let set = |names: &Value, value: &Value| each(names, &|name, scope| put(name, scope, value));
    let value_for = |feature: &str, scope: &Value| -> Result<Value> {
        let known = crate::app_facts::FEATURES.iter().find(|(class, name, _)| *class == feature || *name == feature);
        // What a feature answers before the table does is of the application.
        if !known.is_some_and(|(.., before)| *before) {
            if let Some(found) = stored(&name_of(feature), scope)? {
                return Ok(found);
            }
        }
        if let Some(defined) = definition(feature).filter(|_| !known.is_some_and(|(.., before)| *before)) {
            if let Some(answer) = defined_answer(&defined, scope)? {
                return Ok(answer);
            }
        }
        if let Some((class, _, false)) = known {
            if let Some(answer) = answered(class, scope)? {
                return Ok(answer);
            }
        }
        if known.is_none() {
            if is_undefined(feature) && (in_memory() || helper("Feature::value").is_none()) {
                return Ok(Bool(false));
            }
            if let Some((_, constant)) = crate::app_facts::DEFINED_FEATURES.iter().find(|(name, constant)| *name == feature && !constant.is_empty()) {
                let value = parse_json(constant.as_bytes()).ok_or("a feature whose value is no JSON")?;
                put(feature, scope, &value)?;
                return Ok(value);
            }
        }
        match helper("Feature::value") {
            Some(helper) => helper(vec![scope.clone(), text(known.map_or(feature, |(class, ..)| class))]),
            None => Err(format!("needs PHP (what the feature {} answers)", short(feature)).into()),
        }
    };
    let value_of = |feature: &str| match scopes.as_slice() {
        [scope] => value_for(feature, scope),
        _ => Err("needs PHP (the value of a feature for several scopes)".into()),
    };
    // Every value is read, since reading one keeps it.
    let is_active = |features: &[Value], scope: &Value| features.iter().map(|feature| Ok(value_for(&string(feature)?, scope)? != Bool(false))).collect::<Result<Vec<_>>>();
    let are = |features: &[Value], all: bool, wanted: bool| -> Result<Value> {
        let active = scopes.iter().map(|scope| is_active(features, scope)).collect::<Result<Vec<_>>>()?;
        Ok(Bool(active.iter().all(|of_scope| if all { of_scope.iter().all(|active| *active == wanted) } else { of_scope.contains(&wanted) })))
    };
    Ok(match (name, args) {
        ("for", scope) => object(SCOPED, vec![("scope".into(), list_of(scopes.iter().chain(scope).cloned()))]),
        ("activate", [names]) => set(names, &Bool(true))?,
        ("activate", [names, value]) => set(names, value)?,
        ("deactivate", [names]) => set(names, &Bool(false))?,
        ("forget", [names]) => each(names, &forget)?,
        ("value", [feature]) => value_of(&string(feature)?)?,
        ("active", [feature]) => are(std::slice::from_ref(feature), true, true)?,
        ("inactive", [feature]) => are(std::slice::from_ref(feature), true, false)?,
        ("values", [features]) => {
            let named = |feature: Value| Ok((text(&name_of(&string(&feature)?)), value_of(&string(&feature)?)?));
            let values = Array(array_items(features.clone()).into_iter().map(|(_, feature)| named(feature)).collect::<Result<_>>()?);
            super::data::objects::listed_by_helper(&values);
            values
        }
        ("when" | "unless", [feature, first, rest @ ..]) if rest.len() <= 1 => {
            let otherwise = rest.first().cloned().unwrap_or(Null);
            let (active, inactive) = if name == "when" { (first, &otherwise) } else { (&otherwise, first) };
            match value_of(&string(feature)?)? {
                Bool(false) if *inactive == Null => Null,
                Bool(false) => invoke(inactive, vec![object(SCOPED, properties.to_vec())])?,
                _ if *active == Null => Null,
                value => invoke(active, vec![value, object(SCOPED, properties.to_vec())])?,
            }
        }
        ("allAreActive" | "someAreActive" | "allAreInactive" | "someAreInactive", [features]) => {
            let features: Vec<Value> = array_items(features.clone()).into_iter().map(|(_, feature)| feature).collect();
            are(&features, name.starts_with("all"), name.ends_with("Active"))?
        }
        _ => return Err(format!("needs PHP (Feature::{name}())").into()),
    })
}
