// The tenants of stancl/tenancy: which one the test has, whose tables are in a schema of PostgreSQL each, and the
// columns that a model keeps in one of JSON (stancl/virtualcolumn). Compiled inside backend.rs, as models.rs.
use super::data::query_method;

/// The class of what tenancy() gives.
const MANAGER: &str = "Stancl\\Tenancy\\Tenancy";

/// The tenant of the test, and what it changes until it ends.
#[derive(Default)]
pub struct Current {
    tenant: Option<Value>,
    /// The values that it gives to the configuration, under those that the test sets.
    config: Vec<(String, Value)>,
    zone: Option<laravel::time::tz::TimeZone>,
}

fn known() -> Option<&'static crate::app_facts::Tenancy> {
    crate::app_facts::TENANCY.first()
}

pub fn tenant() -> Value {
    STATE.with_borrow(|state| state.tenancy.tenant.clone()).unwrap_or(Null)
}

/// The timezone that the tenant has, for the helper `Tenancy::initialized` of a project whose tenants have one.
pub fn set_zone(name: &str) -> Result<()> {
    let zone = laravel::time::tz::TimeZone::get(name).map_err(|error| format!("the timezone {name}: {error}"))?;
    STATE.with_borrow_mut(|state| state.tenancy.zone = Some(zone));
    Ok(())
}

pub fn zone() -> Option<laravel::time::tz::TimeZone> {
    STATE.with_borrow(|state| state.tenancy.zone.clone())
}

/// A value of the configuration that the tenant has.
pub fn configured(key: &str) -> Option<Value> {
    STATE.with_borrow(|state| state.tenancy.config.iter().rev().find(|(name, _)| name == key).map(|(_, value)| value.clone()))
}

/// For the helpers of a project: a value that its tenant gives to the configuration.
pub fn configure(key: &str, value: Value) {
    STATE.with_borrow_mut(|state| state.tenancy.config.push((key.to_owned(), value)));
}

fn find(id: &Value) -> Result<Value> {
    let known = known().ok_or("the application has no tenants")?;
    query_method(&static_call(known.model, "query", Vec::new())?, "find", std::slice::from_ref(id))
}

/// `tenancy()->initialize($tenant)`.
pub fn initialize(tenant: &Value) -> Result<()> {
    let known = known().ok_or("the application has no tenants")?;
    let tenant = if is_model(tenant) { tenant.clone() } else {
        match find(tenant)? {
            Null => {
                let message = text(&format!("Tenant could not be identified by tenant_id: {}", string(tenant)?));
                return Err(Box::new(ServiceException { binding: None, code: None, classes: language::parents_of("Stancl\\Tenancy\\Exceptions\\TenantCouldNotBeIdentifiedByIdException"), message, exception: Null }));
            }
            found => found,
        }
    };
    let before = self::tenant();
    if before != Null && key(&before)? == key(&tenant)? {
        // The same one, as it is now.
        STATE.with_borrow_mut(|state| state.tenancy.tenant = Some(tenant));
        return Ok(());
    }
    end()?;
    // The rows of each one are told apart by the scope of the package, whose code reads tenancy().
    if !known.shared {
        let schema = match attribute(&tenant, "tenancy_db_name")? {
            Null => format!("{}{}{}", known.prefix, string(&key(&tenant)?)?, known.suffix),
            name => string(&name)?,
        };
        if !known.schemas {
            return Err(format!("needs PHP (tenancy()->initialize(): the database {schema} of a tenant)").into());
        }
        // PostgreSQL takes a path with a schema that isn't there, and the tables of the central application would answer.
        if super::data::json_rows("SELECT to_json(1)::text FROM pg_namespace WHERE nspname = $1", vec![text(&schema)])?.is_empty() {
            let classes = language::parents_of("Stancl\\Tenancy\\Database\\Exceptions\\TenantDatabaseDoesNotExistException");
            return Err(Box::new(ServiceException { binding: None, code: None, classes, message: text(&format!("Database {schema} does not exist.")), exception: Null }));
        }
        let path: Vec<&str> = std::iter::once(schema.as_str()).chain(known.central.iter().copied()).collect();
        schemas(&path)?;
    }
    STATE.with_borrow_mut(|state| state.tenancy = Current { tenant: Some(tenant.clone()), ..Current::default() });
    for (column, names) in known.config {
        let value = attribute(&tenant, column)?;
        if value != Null {
            names.iter().for_each(|name| configure(name, value.clone()));
        }
    }
    // What the bootstrappers of the project do besides.
    if let Some(started) = helper("Tenancy::initialized") {
        started(vec![tenant])?;
    }
    Ok(())
}

/// `tenancy()->end()`: the models are in the tables of the central application again.
pub fn end() -> Result<()> {
    if tenant() == Null {
        return Ok(());
    }
    let known = known().ok_or("the application has no tenants")?;
    if !known.shared {
        schemas(known.central)?;
    }
    STATE.with_borrow_mut(|state| state.tenancy = Current::default());
    if let Some(ended) = helper("Tenancy::ended") {
        ended(Vec::new())?;
    }
    Ok(())
}

/// The column of a shared table that says whose row it is.
fn tenant_column() -> Value {
    super::set_config("tenancy.models.tenant_key_column").unwrap_or_else(|| text(known().map_or("tenant_id", |known| known.column)))
}

/// Before a new row of a table that the tenants share, which the package gives to the tenant that there is.
pub fn fills(class: &str, given: &[(Value, Value)]) -> Result<()> {
    if tenant() == Null || !known().is_some_and(|known| known.shared) {
        return Ok(());
    }
    let own = tenant_column();
    if given.iter().any(|(column, value)| *column == own && *value != Null) {
        return Ok(());
    }
    let scoped = crate::factories::SCOPES.iter().any(|(known, scope, _)| *known == class && *scope == "Stancl\\Tenancy\\Database\\TenantScope");
    if scoped { Err(format!("needs PHP (a new {} while a tenant is initialized, which the package gives to it)", short(class)).into()) } else { Ok(()) }
}

fn back_to(before: &Value) -> Result<()> {
    if *before == Null { end() } else { initialize(before) }
}

/// The tenant that there was comes back however the function ends.
fn within(tenant: &Value, function: &Value) -> Result<Value> {
    let before = self::tenant();
    let done = initialize(tenant).and_then(|()| invoke(function, vec![self::tenant()]));
    back_to(&before)?;
    done
}

pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    if known().is_none() {
        return Ok(None);
    }
    Ok(Some(match (name, args) {
        ("tenancy", []) => object(MANAGER, Vec::new()),
        ("tenant", [] | [Null]) => tenant(),
        ("tenant", [name]) => match tenant() {
            Null => Null,
            tenant => super::data::model_property(&tenant, &string(name)?)?,
        },
        _ => return Ok(None),
    }))
}

/// `tenancy()->tenant` and `tenancy()->initialized`.
pub fn property(class: &str, name: &str) -> Option<Value> {
    match name {
        _ if class != MANAGER => None,
        "tenant" => Some(tenant()),
        "initialized" => Some(Bool(tenant() != Null)),
        _ => None,
    }
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some(known) = known() else { return Ok(None) };
    if plain_object(target).is_some_and(|(class, _)| class == MANAGER) {
        return manager(name, args).map(Some);
    }
    if model(target).is_none_or(|found| found.class != known.model) {
        return Ok(None);
    }
    Ok(Some(match (name, args) {
        ("run", [function]) => within(target, function)?,
        ("getTenantKey", []) => key(target)?,
        ("getTenantKeyName", []) => text("id"),
        ("getInternal", [name]) => attribute(target, &format!("tenancy_{}", string(name)?))?,
        ("setInternal", [name, value]) => {
            fill(target, &[(text(&format!("tenancy_{}", string(name)?)), value.clone())])?;
            target.clone()
        }
        _ => return Ok(None),
    }))
}

/// Whether the method of a model takes the function itself: `$tenant->run(fn () => ...)`.
pub fn takes_function(target: &Value, name: &str) -> bool {
    name == "run" && known().is_some_and(|known| model(target).is_some_and(|found| found.class == known.model))
}

pub fn static_call_of(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some(known) = known() else { return Ok(None) };
    let class = class.trim_start_matches('\\');
    if class == MANAGER || class == "Stancl\\Tenancy\\Facades\\Tenancy" {
        return manager(name, args).map(Some);
    }
    if class == known.model || !class.contains('\\') && class == short(known.model) {
        return Ok(match (name, args) {
            ("current", []) => Some(tenant()),
            _ => None,
        });
    }
    Ok(None)
}

fn manager(name: &str, args: &[Value]) -> Result<Value> {
    Ok(match (name, args) {
        ("initialize", [tenant]) => {
            initialize(tenant)?;
            Null
        }
        ("end", []) => {
            end()?;
            Null
        }
        ("reinitialize", []) => {
            let before = tenant();
            end()?;
            back_to(&before)?;
            Null
        }
        ("run", [tenant, function]) => within(tenant, function)?,
        ("central", [function]) => {
            let before = tenant();
            end()?;
            // Unlike run(), one that throws leaves the central application.
            let answer = invoke(function, vec![before.clone()])?;
            back_to(&before)?;
            answer
        }
        ("runForMultiple", [tenants, function]) => {
            let tenants = match tenants {
                Null => query_method(&manager("query", &[])?, "get", &[])?,
                Array(_) => tenants.clone(),
                one => list![one.clone()],
            };
            let before = tenant();
            let mut done = Ok(());
            for (_, tenant) in array_items(tenants) {
                done = initialize(&tenant).and_then(|()| invoke(function, vec![self::tenant()])).map(drop);
                if done.is_err() {
                    break;
                }
            }
            back_to(&before)?;
            done?;
            Null
        }
        ("find", [id]) => find(id)?,
        ("query", []) => static_call(known().ok_or("the application has no tenants")?.model, "query", Vec::new())?,
        ("tenantKeyColumn", []) => tenant_column(),
        _ => return Err(format!("needs PHP (tenancy()->{name}())").into()),
    })
}

// --- The columns that a model keeps in one of JSON ---------------------------------------

/// The column of the JSON and the names of the other ones.
fn virtual_of(class: &str) -> Option<(&'static str, &'static [&'static str])> {
    crate::app_facts::VIRTUAL.iter().find(|(known, ..)| *known == class).map(|(_, data, own)| (*data, *own))
}

/// Whether a column has no place of its own in the table: what it stores is a value of JSON.
pub fn is_virtual(class: &str, column: &str) -> bool {
    virtual_of(class).is_some_and(|(data, own)| column != data && !own.contains(&column))
}

/// The attributes of a row as the model has them once it is read.
pub fn opened(class: &str, attributes: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
    let Some((data, _)) = virtual_of(class) else { return Ok(attributes) };
    let mut out = Vec::new();
    let mut inside = Vec::new();
    for (column, value) in attributes {
        if column == data {
            let value = if let Text(json) = &value { parse_json(json).ok_or_else(|| format!("{column} holds no JSON"))? } else { value };
            inside = array_items(if value == Null { list![] } else { value });
            out.push((column, Null));
        } else {
            out.push((column, value));
        }
    }
    for (column, value) in inside {
        out.push((string(&column)?, value));
    }
    Ok(out)
}

/// The attributes as the table has them.
pub fn closed(class: &str, attributes: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
    let Some((data, own)) = virtual_of(class) else { return Ok(attributes) };
    let (kept, inside): (Vec<_>, Vec<_>) = attributes.into_iter().filter(|(column, _)| column != data).partition(|(column, _)| own.contains(&column.as_str()));
    let json = json_text(&Array(inside.into_iter().map(|(column, value)| (text(&column), value)).collect()))?;
    Ok(kept.into_iter().chain([(data.to_owned(), text(&json))]).collect())
}

/// The model with the columns of its table while it is saved, and with its own afterwards.
pub fn while_closed<T>(value: &Value, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let Some(found) = model(value).filter(|found| virtual_of(&found.class).is_some()) else { return work() };
    let class = found.class.clone();
    let before = found.clone();
    let original = if found.exists { closed(&class, found.original)? } else { Vec::new() };
    replace(value, Model { attributes: closed(&class, found.attributes)?, original, ..found });
    let done = work();
    match (&done, model(value)) {
        (Ok(_), Some(found)) => {
            let (attributes, original) = (opened(&class, found.attributes)?, opened(&class, found.original)?);
            replace(value, Model { attributes, original, ..Model { class, exists: found.exists, attributes: Vec::new(), original: Vec::new() } });
        }
        _ => replace(value, before),
    }
    done
}

pub fn has_virtual(class: &str) -> bool {
    virtual_of(class).is_some()
}

/// A tenant that was just created gets the schema of its tables, when the application makes it then.
pub fn created(tenant: &Value) -> Result<()> {
    let Some(known) = known() else { return Ok(()) };
    if !known.creates || model(tenant).is_none_or(|found| found.class != known.model) || attribute(tenant, "tenancy_create_database")? == Bool(false) {
        return Ok(());
    }
    if !known.schemas {
        return Err("needs PHP (the database of a new tenant)".into());
    }
    let name = match attribute(tenant, "tenancy_db_name")? {
        Null => format!("{}{}{}", known.prefix, string(&key(tenant)?)?, known.suffix),
        name => string(&name)?,
    };
    update(tenant, &[(text("tenancy_db_name"), text(&name))])?;
    super::data::statement(&format!("CREATE SCHEMA {}", quote(&name)?))
}
