// The jobs of a test, which are an entry of the application as a request or a command is: `new SendInvoiceJob($order)` is
// the job of the application in Rust that does its work, built from the arguments. Compiled inside backend.rs, as steps.rs.

use crate::app_jobs::{AppJob, Ended, Json};
use std::collections::HashMap;
use laravel::queue::QueueFake;

/// A job of the application in PHP: the parameters of its constructor, with their defaults and types.
fn php_job(class: &str) -> Option<&'static (&'static str, &'static [(&'static str, &'static str, &'static str)])> {
    let class = class.trim_start_matches('\\');
    crate::factories::JOBS.iter().find(|(name, _)| *name == class || !class.contains('\\') && short(name) == class)
}

/// The parameters of a job's constructor, for the arguments by name.
pub fn signature(callee: &str) -> Option<Vec<(String, String)>> {
    let (class, name) = callee.split_once("::")?;
    let (known, params) = php_job(class)?;
    let own = format!("{known}::{name}");
    if let Some((_, params)) = crate::factories::JOB_METHODS.iter().find(|(method, _)| *method == own) {
        return Some(params.iter().map(|(name, default, _)| ((*name).to_owned(), (*default).to_owned())).collect());
    }
    if name == "assertReleased" {
        return Some(vec![("delay".into(), "null".into())]);
    }
    if !matches!(name, "__construct" | "dispatch" | "dispatchSync" | "dispatchNow") {
        return None;
    }
    Some(params.iter().map(|(name, default, _)| ((*name).to_owned(), (*default).to_owned())).collect())
}

/// `SendInvoiceJob` and `SendInvoice` are one name.
fn plain(name: &str) -> String {
    let name: String = short_name(name).chars().filter(|letter| *letter != '_').flat_map(char::to_lowercase).collect();
    name.strip_suffix("job").filter(|name| !name.is_empty()).map(str::to_owned).unwrap_or(name)
}

pub fn all() -> impl Iterator<Item = &'static AppJob> {
    crate::app_jobs::JOBS.iter()
}

/// The job in Rust of a class: the one whose documentation names it, or the one that is called as it.
pub fn app_job(class: &str) -> Option<&'static AppJob> {
    let class = short(class.trim_start_matches('\\'));
    let only = |is: &dyn Fn(&AppJob) -> bool| {
        let mut found = crate::app_jobs::JOBS.iter().filter(|job| is(job));
        found.next().filter(|_| found.next().is_none())
    };
    // The first name of the documentation is whose port it is; the others may be of jobs that it only mentions, unless the
    // project has a helper that says how the fields of this class are in the job.
    let is_told = || ["fields", "params"].iter().any(|of| helper(&format!("{class}::{of}")).is_some());
    only(&|job| job.says.first() == Some(&class))
        .or_else(|| only(&|job| plain(job.name) == plain(class)))
        .or_else(|| only(&|job| job.says.contains(&class)).filter(|_| is_told()))
}

/// The class in PHP of a job that the queue names, when it is one.
pub fn php_class(queued: &str) -> Option<&'static str> {
    let job = crate::app_jobs::JOBS.iter().find(|job| (job.queued_as)() == queued)?;
    let classes = classes_in_php(job);
    match classes.as_slice() {
        [class] => Some(class),
        // One job in Rust for two of PHP: the helper `X::params` of each one tells which are its own.
        several => called_as(several, job),
    }
}

/// The class that has the name of the job.
fn called_as(classes: &[&'static str], job: &AppJob) -> Option<&'static str> {
    classes.iter().copied().find(|class| plain(class.trim_start_matches('\\').rsplit('\\').next().unwrap_or(class)) == plain(job.name))
}

/// The classes in PHP of the jobs that a fake recorded, by the names it has of them. Of a job that stands for several
/// classes, the name doesn't tell which one was dispatched: the helper `X::params` of each class does, by the fields.
pub fn php_classes(fake: &QueueFake, queued: Vec<String>) -> Result<Vec<String>> {
    let mut told: HashMap<&'static str, std::vec::IntoIter<Option<&'static str>>> = HashMap::new();
    let mut classes = Vec::new();
    for name in queued {
        let job = crate::app_jobs::JOBS.iter().find(|job| (job.queued_as)() == name);
        let several = job.map(classes_in_php).filter(|classes| classes.len() > 1);
        let class = match (job, several) {
            (Some(job), Some(several)) => {
                if !told.contains_key(job.name) {
                    let stored = (job.recorded)(fake).map_err(|error| error.to_string())?;
                    let which = stored.iter().map(|(stored, ..)| told_by_fields(job, &several, stored)).collect::<Result<Vec<_>>>()?;
                    told.insert(job.name, which.into_iter());
                }
                told.get_mut(job.name).and_then(Iterator::next).flatten()
            }
            _ => php_class(&name),
        };
        classes.push(class.map_or(name, str::to_owned));
    }
    Ok(classes)
}

/// The name of a type of Rust without its modules.
pub fn short_name(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

/// The fields of a job as a value.
pub fn in_value(fields: &Json) -> Result<Value> {
    Ok(parse_json(fields.to_string().as_bytes()).ok_or("a job")?)
}

/// The queue of a job as PHP has it: null for the default one.
fn queue_of(queue: &str) -> Value {
    if queue == "default" { Null } else { text(queue) }
}

/// Whose fields these are, of the classes that a job stands for: the one whose helper takes them, or else one that no
/// helper refuses, the only one or that with the name of the job.
fn told_by_fields(job: &AppJob, classes: &[&'static str], stored: &serde_json::Value) -> Result<Option<&'static str>> {
    let mut left = Vec::new();
    for class in classes.iter().copied() {
        match helper(&format!("{}::params", short(class))) {
            Some(params) if params(vec![in_value(stored)?])? != Null => return Ok(Some(class)),
            Some(_) => {}
            None => left.push(class),
        }
    }
    Ok(if let [class] = left[..] { Some(class) } else { called_as(&left, job) })
}

fn classes_in_php(job: &AppJob) -> Vec<&'static str> {
    crate::factories::JOBS.iter().map(|(class, _)| *class).filter(|class| app_job(class).is_some_and(|found| found.name == job.name)).collect()
}

fn in_rust(class: &str) -> Result<&'static AppJob> {
    app_job(class).ok_or_else(|| format!("needs PHP (the application in Rust has no job for {})", short(class)).into())
}

fn snake(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (index, letter) in letters.iter().enumerate() {
        let after = index > 0 && (!letters[index - 1].is_uppercase() || letters.get(index + 1).is_some_and(|next| next.is_lowercase()));
        if letter.is_uppercase() && after && letters[index - 1] != '_' {
            out.push('_');
        }
        out.extend(letter.to_lowercase());
    }
    out
}

/// A value as the field of the job keeps it, by the field's type.
fn field(value: &Value, kind: &str) -> Result<Json> {
    let inner = |outer: &str| kind.strip_prefix(outer).and_then(|rest| rest.strip_suffix('>')).map(str::trim);
    if let Some(kind) = inner("Option<") {
        return if *value == Null { Ok(Json::Null) } else { field(value, kind) };
    }
    if let (Some(kind), Array(items)) = (inner("Vec<"), value) {
        return items.iter().map(|(_, item)| field(item, kind)).collect::<Result<Vec<_>>>().map(Json::from);
    }
    if is_model(value) {
        return field(&key(value)?, kind);
    }
    let whole = matches!(kind, "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "usize" | "isize");
    Ok(match value {
        Int(_) if kind == "String" => Json::from(string(value)?),
        Text(_) if whole => Json::from(string(value)?.parse::<i64>().map_err(|_| format!("{} as {kind}", shown(value)))?),
        Object(_) => Json::from(string(value)?),
        value => serde_json::from_str(&json_text(value)?)?,
    })
}

/// `Invoice $record` is `invoice_id`: the only parameter of that model, which no field is called as, and a field that is
/// called as no parameter.
fn named_by_model(params: &[(&str, &str, &str)], (param, _, kind): (&str, &str, &str), is_field: impl Fn(&str) -> bool) -> Option<String> {
    let of = |param: &str| [snake(param), format!("{}_id", snake(param))];
    info(kind).ok()?;
    let field = format!("{}_id", snake(short(kind)));
    let is_alone = params.iter().filter(|(.., other)| *other == kind).count() == 1;
    let is_named = of(param).iter().any(|name| is_field(name)) || params.iter().any(|(other, ..)| of(other).contains(&field));
    (is_alone && !is_named && is_field(&field)).then_some(field)
}

/// The fields of the job in Rust, from what the constructor in PHP was given. What the names don't tell, the project's
/// helper `SendInvoiceJob::fields` does: it gets the parameters and what the test set by name and gives the fields by theirs.
fn fields(class: &str, job: &AppJob, properties: &[(String, Value)]) -> Result<Json> {
    let class = short(class);
    let given = || php_job(class).into_iter().flat_map(|(_, params)| params.iter()).map(|(name, ..)| *name);
    // A parameter without a field of its name, and a field without one: `$recordId` and `issue_id`.
    let params = php_job(class).map_or(&[][..], |(_, params)| *params);
    let is_field = |name: &str| job.fields.iter().any(|(field, _)| field.trim_start_matches("r#") == name);
    let by_model: Vec<(&str, String)> = params.iter().filter_map(|param| Some((param.0, named_by_model(params, *param, is_field)?))).collect();
    let same = |name: &str, param: &str| by_model.iter().any(|(of, field)| *of == param && field == name) || snake(param) == name || format!("{}_id", snake(param)) == name && model(property(properties, param)).is_some();
    let names = || job.fields.iter().map(|(name, _)| name.trim_start_matches("r#"));
    let alone: (Vec<&str>, Vec<&str>) = (
        names().filter(|name| !given().any(|param| same(name, param))).collect(),
        given().filter(|param| !names().any(|name| same(name, param))).collect(),
    );
    let ids = match (alone.0.as_slice(), alone.1.as_slice()) {
        ([name], [param]) if name.ends_with("_id") && param.ends_with("Id") => Some((*name, *param)),
        _ => None,
    };
    let mut told = Vec::new();
    if let Some(helper) = helper(&format!("{class}::fields")) {
        let params = properties.iter().map(|(name, value)| (text(name), value.clone())).collect();
        for (name, value) in array_items(helper(vec![Array(params)])?) {
            told.push((string(&name)?, value));
        }
    }
    let mut out = serde_json::Map::new();
    let mut used = Vec::new();
    for (name, kind) in job.fields {
        let own = name.trim_start_matches("r#");
        if let Some((_, value)) = told.iter().find(|(name, _)| name == own) {
            out.insert(own.to_owned(), field(value, kind)?);
            continue;
        }
        match given().find(|param| same(own, param) || ids == Some((own, *param))) {
            Some(param) => {
                used.push(param);
                out.insert(own.to_owned(), field(property(properties, param), kind)?);
            }
            // `->onQueue('mails')`
            None if own == "queue" && kind.starts_with("Option<") => {
                out.insert(own.to_owned(), field(property(properties, own), kind)?);
            }
            None if kind.starts_with("Option<") => {
                out.insert(own.to_owned(), Json::Null);
            }
            None => return Err(format!("needs PHP (the job {} has {own}, which {class} doesn't: a helper `{class}::fields` can tell it)", job.name).into()),
        }
    }
    let left = given().find(|param| told.is_empty() && !used.contains(param) && *property(properties, param) != Null);
    match left {
        Some(param) => Err(format!("needs PHP (the job {} has no field for ${param} of {class}: a helper `{class}::fields` can tell it)", job.name).into()),
        None => Ok(Json::Object(out)),
    }
}

fn seconds(delay: laravel::time::ExactDuration) -> Value {
    Int(std::time::Duration::from(delay).as_secs() as i64)
}

/// The job as the test holds it: what its constructor got, and the options that a class declares as properties.
fn held(class: &'static str, properties: Vec<(String, Value)>) -> Result<Value> {
    held_as(app_job(class), class, properties)
}

fn held_as(job: Option<&AppJob>, class: &str, mut properties: Vec<(String, Value)>) -> Result<Value> {
    if let Some(job) = job {
        let options = (job.options)();
        let backoff: Vec<Value> = options.backoff.iter().copied().map(seconds).collect();
        for (name, value) in [
            // With a time to retry and no count, tries have no limit: PHP says it with a 0.
            ("tries", options.tries.map_or(if options.retry_for.is_some() { Int(0) } else { Null }, |tries| Int(tries.into()))),
            ("maxExceptions", options.max_errors.map_or(Null, |errors| Int(errors.into()))),
            ("timeout", options.timeout.map_or(Null, seconds)),
            ("uniqueFor", options.unique_for.map_or(Null, seconds)),
            ("backoff", match backoff.as_slice() {
                [] => Null,
                [one] => one.clone(),
                _ => list_of(backoff),
            }),
            // Laravel Rust holds every dispatch of a transaction until its commit, and has no way to ask for less.
            ("afterCommit", Bool(true)),
        ] {
            if !properties.iter().any(|(own, _)| own == name) {
                properties.push((name.to_owned(), value));
            }
        }
    }
    // What laravel-rust has no option for, and the application does in its own way.
    if let Some(helper) = helper(&format!("{}::properties", short(class))) {
        for (name, value) in array_items(helper(Vec::new())?) {
            let name = string(&name)?;
            if !properties.iter().any(|(own, _)| *own == name) {
                properties.push((name, value));
            }
        }
    }
    Ok(object(class, properties))
}

/// `new SendInvoiceJob($order)`.
pub fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    if class.trim_start_matches('\\') == FAKE {
        return Ok(Some(object(FAKE, vec![("attempts".into(), Int(1))])));
    }
    let Some((class, params)) = php_job(class) else { return Ok(None) };
    let mut properties = Vec::new();
    for (index, (name, default, _)) in params.iter().enumerate() {
        let value = match args.get(index) {
            Some(value) => value.clone(),
            None if default.is_empty() => return Err(format!("{}::__construct() needs ${name}", short(class)).into()),
            None => parse_json(default.as_bytes()).ok_or("a default")?,
        };
        properties.push(((*name).to_owned(), value));
    }
    held(class, properties).map(Some)
}

/// Whether the arguments of `$job->handle(...)` are the services that the container gives it: the application in Rust has
/// its own. A double isn't one, and what it stands for has to reach the job.
pub fn injected(target: &Value, name: &str, args: &[Expr]) -> bool {
    let service = |arg: &Expr| match arg {
        Expr::Call(function, class) => matches!(short(function), "resolve" | "app") && class.len() == 1,
        Expr::New(class, none) => none.is_empty() && class.trim_start_matches('\\').starts_with("App\\"),
        _ => false,
    };
    name == "handle" && plain_object(target).is_some_and(|(class, _)| class == SENDS || php_job(&class).is_some()) && args.iter().all(service)
}

/// An object that `resolve(Service::class)` gave, as nothing was told to it.
pub fn is_service(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, properties)| class.starts_with("App\\") && matches!(properties.as_slice(), [(name, Array(given))] if name == "arguments" && given.is_empty()))
}

/// What the test throws at `$job->failed(...)`. The application may tell one of its own from others by its type.
pub(super) fn error_of(value: &Value) -> Result<laravel::Error> {
    match plain_object(value) {
        _ if *value == Null => Err("needs PHP (->failed() of a job without an exception)".into()),
        Some((class, properties)) if class == THROWN && !string(property(&properties, "class"))?.contains('\\') => Ok(laravel::Error::msg(string(property(&properties, "message"))?)),
        Some((class, properties)) => {
            let message = properties.iter().find(|(name, _)| name == "message").map_or(Ok(String::new()), |(_, message)| string(message))?;
            let class = if class == THROWN { string(property(&properties, "class"))? } else { class };
            let own = errors().and_then(|errors| (errors.made)(&class, message.clone()));
            match own {
                Some(error) => Ok(error),
                None if !class.contains('\\') => Ok(laravel::Error::msg(message)),
                None => Err(format!("needs PHP (->failed() of a job with a {})", short(&class)).into()),
            }
        }
        _ => Err(format!("needs PHP (->failed() of a job with {})", shown(value)).into()),
    }
}

// --- A batch of the test --------------------------------------------------------------------
//
// `Bus::batch([...])->dispatch()` without a fake: on `sync` each job has run when dispatch() returns, and the row of the
// batch says that it ended. What the row can't have as PHP writes it, a serialized closure, needs PHP.

const PENDING_BATCH: &str = "Illuminate\\Bus\\PendingBatch";
const BATCH: &str = "Illuminate\\Bus\\Batch";

fn batch(jobs: &Value) -> Result<Value> {
    let jobs = match jobs {
        Array(jobs) => jobs.iter().map(|(_, job)| job.clone()).filter(Value::truthy).collect(),
        job => vec![job.clone()],
    };
    for job in &jobs {
        let class = plain_object(job).map(|(class, _)| class).filter(|_| is_job(job)).ok_or("needs PHP (Bus::batch() of what is not a job of the application)")?;
        match crate::factories::BATCHABLE.iter().find(|(own, _)| *own == class.trim_start_matches('\\')) {
            // The batch gives its jobs to the queue without their locks.
            Some(_) if is_unique(&class) || (in_rust(&class)?.options)().unique_for.is_some() => {
                return Err(format!("needs PHP (Bus::batch() without Bus::fake() of {}, which is unique)", short(&class)).into());
            }
            Some((_, false)) => {}
            Some(_) => return Err(format!("needs PHP (Bus::batch() without Bus::fake() of {}, which asks for its batch)", short(&class)).into()),
            None => return Err(format!("needs PHP (Bus::batch() of {}, which is not Batchable)", short(&class)).into()),
        }
    }
    if jobs.is_empty() {
        return Err("needs PHP (Bus::batch() without jobs)".into());
    }
    Ok(object(PENDING_BATCH, vec![("jobs".into(), list_of(jobs)), ("name".into(), text("")), ("options".into(), list![])]))
}

fn method_of_pending_batch(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let option = |key: &str, value: Value| {
        let mut options = array_items(property(properties, "options").clone());
        match options.iter_mut().find(|(known, _)| *known == text(key)) {
            Some((_, known)) => *known = value,
            None => options.push((text(key), value)),
        }
        set_property(target, "options", Array(options));
    };
    match (name, args) {
        ("name", [name @ Text(_)]) => {
            set_property(target, "name", name.clone());
        }
        ("allowFailures", [] | [Bool(_)]) => option("allowFailures", Bool(args.first() != Some(&Bool(false)))),
        ("onQueue", [queue @ Text(_)]) => option("queue", queue.clone()),
        ("onConnection", [connection]) if *connection == text("sync") => option("connection", connection.clone()),
        ("then" | "catch" | "finally" | "before" | "progress", _) => {
            return Err(format!("needs PHP (->{name}() of a batch without Bus::fake(): its row has the closure serialized)").into());
        }
        ("dispatch", []) => return dispatch_batch(properties),
        _ => return Err(format!("needs PHP (->{name}() of a batch without Bus::fake())").into()),
    }
    Ok(target.clone())
}

fn dispatch_batch(properties: &[(String, Value)]) -> Result<Value> {
    let ask = |code: &str, args: Vec<Value>| php(code, args);
    let connection = here(|| laravel::queue::manager().default_connection().to_owned());
    if connection != "sync" {
        return Err(format!("needs PHP (a batch without Bus::fake() on the queue {connection})").into());
    }
    // PHP reads and writes the row of the batch once for each job, and tells its own event.
    if STATE.with_borrow(|state| !state.query_listeners.is_empty() || state.logs_queries || !state.query_counts.is_empty()) {
        return Err("needs PHP (a batch without Bus::fake() while the test counts or hears the queries)".into());
    }
    if super::doubles::queue::is_heard() {
        return Err("needs PHP (a batch without Bus::fake() while the test listens to the events of the queue)".into());
    }
    if super::facades::fakes_events() {
        return Err("needs PHP (a batch without Bus::fake() after Event::fake(), which has its BatchDispatched)".into());
    }
    // As PHP has them: an application in Rust keeps no batch in the tables of Laravel.
    let configured = |key: &str| match super::set_config(key) {
        Some(value) => Ok(value),
        None => crate::app_facts::CONFIG.iter().find(|(name, _)| *name == key).and_then(|(_, json)| parse_json(json.as_bytes())).ok_or_else(|| format!("needs PHP (config('{key}'), for the row of a batch)")),
    };
    let (table, database) = (configured("queue.batching.table")?, configured("queue.batching.database")?);
    if database != Null && database != configured("database.default")? {
        return Err("needs PHP (a batch whose rows are of another database)".into());
    }
    let (options, name) = (property(properties, "options").clone(), property(properties, "name").clone());
    let jobs = array_items(property(properties, "jobs").clone());
    let (id, total) = (text(&super::ordered_uuid()), Int(jobs.len() as i64));
    let is_postgres = super::data::connection()?.driver() == laravel::db::Driver::Postgres;
    let stored = ask(if is_postgres { "base64_encode(serialize($value0))" } else { "serialize($value0)" }, vec![options.clone()])?;
    let created = ask("time()", Vec::new())?;
    let row = array![
        "id" => id.clone(), "name" => name.clone(), "total_jobs" => total.clone(), "pending_jobs" => total.clone(), "failed_jobs" => 0, "failed_job_ids" => "[]",
        "options" => stored, "created_at" => created.clone(), "cancelled_at" => Null, "finished_at" => Null
    ];
    const ROWS: &str = "\\Illuminate\\Support\\Facades\\DB::table($value0)";
    ask(&format!("{ROWS}->insert($value1)"), vec![table.clone(), row])?;
    for (_, job) in &jobs {
        // What a job did before one that fails goes back with the batch in PHP, and the exception is thrown.
        send(job, true, false).map_err(|error| if is_refusal(&error.to_string()) { error } else { format!("needs PHP (a job of a batch that fails: {error})").into() })?;
    }
    let finished = ask("time()", Vec::new())?;
    ask(&format!("{ROWS}->where('id', $value1)->update(['pending_jobs' => 0, 'finished_at' => $value2])"), vec![table, id.clone(), finished.clone()])?;
    let moment = |at: Value| ask("\\Carbon\\CarbonImmutable::createFromTimestamp($value0, $value1)", vec![at, text(super::data::zone().iana_name().unwrap_or("UTC"))]);
    Ok(object(BATCH, vec![
        ("id".into(), id), ("name".into(), name), ("totalJobs".into(), total), ("pendingJobs".into(), Int(0)), ("failedJobs".into(), Int(0)), ("failedJobIds".into(), list![]),
        ("options".into(), options), ("createdAt".into(), moment(created)?), ("cancelledAt".into(), Null), ("finishedAt".into(), moment(finished)?),
    ]))
}

/// One that ended well, as dispatch() gave it.
fn method_of_batch(properties: &[(String, Value)], name: &str) -> Result<Value> {
    Ok(match name {
        "finished" => Bool(true),
        "cancelled" | "canceled" | "hasFailures" => Bool(false),
        "allowsFailures" => Bool(array_items(property(properties, "options").clone()).contains(&(text("allowFailures"), Bool(true)))),
        "processedJobs" => property(properties, "totalJobs").clone(),
        "progress" => Int(100),
        _ => return Err(format!("needs PHP (->{name}() of a batch without Bus::fake())").into()),
    })
}

/// The job of the queue that its events have: `$event->job`.
pub const SYNC_JOB: &str = "Illuminate\\Queue\\Jobs\\SyncJob";

fn method_of_queued(properties: &[(String, Value)], name: &str) -> Result<Value> {
    let queued = string(property(properties, "name"))?;
    match name {
        "resolveName" | "resolveQueuedJobClass" => {
            let job = all().find(|job| (job.queued_as)() == queued);
            let classes = job.map(classes_in_php).unwrap_or_default();
            if let [class] = classes[..] { Ok(text(class)) } else { Err(format!("needs PHP (which job of PHP the queue has as {queued})").into()) }
        }
        "attempts" => Ok(Int(1)),
        "getQueue" | "getConnectionName" => Ok(text("sync")),
        _ => Err(format!("needs PHP (->{name}() of the job of an event of the queue)").into()),
    }
}

const THROWN: &str = "Throwable";
const FAKE: &str = "Illuminate\\Queue\\Jobs\\FakeJob";

/// `new RuntimeException('...')` as a value: one of PHP itself, or one of the application whose constructor is PHP's.
pub fn thrown(class: &str, args: &[Value]) -> Option<Value> {
    let class = class.trim_start_matches('\\');
    let own = !class.contains('\\') && (class.ends_with("Exception") || class.ends_with("Error")) || crate::factories::THROWABLES.contains(&class);
    let message = args.first().cloned().unwrap_or_else(|| text(""));
    (own && matches!(message, Text(_))).then(|| object(THROWN, vec![("class".into(), text(class)), ("message".into(), message)]))
}

/// The class that PHP throws where the application gives an error of a type of its own, and the other way around.
#[derive(Clone, Copy)]
pub struct Errors {
    pub class_of: fn(&laravel::Error) -> Option<&'static str>,
    pub made: fn(&str, String) -> Option<laravel::Error>,
}

static ERRORS: std::sync::OnceLock<Errors> = std::sync::OnceLock::new();

/// Tells which PHP exception each error of the application is, for `toThrow(...)`, `catch` and `->failed(...)`. The
/// project calls it in its `helpers()`.
pub fn name_errors(errors: Errors) {
    let _ = ERRORS.set(errors);
}

fn errors() -> Option<&'static Errors> {
    // The project says them when its helpers are first read.
    helper("");
    ERRORS.get()
}

/// What a job threw, as the exception that PHP throws.
pub fn exception(error: &laravel::Error) -> Box<dyn std::error::Error> {
    let message = text(&error.to_string());
    let class = errors().and_then(|errors| (errors.class_of)(error)).map(super::language::whole_name);
    // One of the test itself, that a listener or a double threw into the application, has in PHP the class that it had.
    #[cfg(rust_data)]
    if let Some(thrown) = class.is_none().then(|| super::thrown_by_the_test(&error.to_string())).flatten() {
        if thrown.downcast_ref::<ServiceException>().is_some_and(|thrown| thrown.message == message) {
            return thrown;
        }
    }
    let (classes, exception) = match class {
        Some(class) => (super::language::parents_of(class), object(class, vec![("message".into(), message.clone()), ("code".into(), Int(0)), ("previous".into(), Null)])),
        None => (list!["Exception", "Throwable"], Null),
    };
    Box::new(ServiceException { binding: None, code: None, classes, message, exception })
}

/// Runs handle() or failed() of the job in Rust, as the call in PHP does: what it throws, the caller gets.
fn run(target: &Value, class: &str, properties: &[(String, Value)], error: Option<laravel::Error>) -> Result<()> {
    if cfg!(php_application) {
        return Err(format!("needs PHP (the job {} of the application in PHP)", short(class)).into());
    }
    let job = in_rust(class)?;
    run_with(target, class, properties, job, fields(class, job, properties)?, error)
}

/// The same with the fields of the job in Rust.
fn run_with(target: &Value, class: &str, properties: &[(String, Value)], job: &'static AppJob, fields: Json, error: Option<laravel::Error>) -> Result<()> {
    super::events::unheard()?;
    let _turn = super::steps::Turn::of_application();
    reconfigured()?;
    let running = app()?;
    let built = wait(running.scope({
        let fields = fields.clone();
        async move || (job.builds)(fields).await
    }));
    built.map_err(|error| format!("needs PHP (the job {} can't be made of what {} got: {error:#})", job.name, short(class)))?;
    // The number of the attempt, of the job of the queue that the test gave it.
    let attempt = match plain_object(property(properties, "job")) {
        Some((_, given)) => u32::try_from(int_of(property(&given, "attempts"))?).map_err(|_| "a number of attempts")?,
        None => 1,
    };
    let body = (job.body)(fields, error);
    let alone = without_its_batch(class);
    let ended = wait(crate::app_jobs::by_hand(running, body, attempt)).map_err(|error| error.to_string())?;
    drop(alone);
    super::events::heard()?;
    let (mut released, mut deleted, mut failed, mut thrown) = (Null, false, None, None);
    match ended {
        Ended::Done => {}
        Ended::Released(delay) => released = Int(delay as i64),
        Ended::Deleted => deleted = true,
        Ended::Failed(error) => failed = Some(error),
        Ended::Threw(error) if error.to_string().contains("panicked") => return Err(format!("the job {} {error}", job.name).into()),
        Ended::Threw(error) => thrown = Some(error),
    }
    // The fake of the interactions keeps what each run did to it.
    let interacts = property(properties, "interacts").truthy();
    if thrown.is_some() && interacts && (job.options)().tries == Some(1) {
        super::skip(format!("the job {} gives its error back, where the one of PHP may call fail()", job.name));
    }
    if released != Null || !interacts {
        set_property(target, "released", released);
    }
    if deleted || !interacts {
        set_property(target, "deleted", Bool(deleted));
    }
    if failed.is_some() || !interacts {
        let (message, kind) = failed.as_ref().map_or((Null, Null), |error| (text(&error.to_string()), text(error.type_name())));
        set_property(target, "failure", message);
        set_property(target, "failure as", kind);
        // Its class in PHP and those that it extends, when something tells it.
        let told = match failed.map(|error| exception_of(class, error)).transpose()? {
            Some(thrown) => thrown.downcast_ref::<ServiceException>().map_or(Null, |thrown| thrown.classes.clone()),
            None => Null,
        };
        let is_told = array_items(told.clone()).iter().any(|(_, class)| *class != text("Exception") && *class != text("Throwable"));
        set_property(target, "failure is", if is_told { told } else { Null });
    }
    match thrown {
        Some(error) => Err(exception_of(class, error)?),
        None => Ok(()),
    }
}

/// Runs a job of the application with the fields that it was queued with.
#[cfg(not(php_application))]
pub fn run_fields(job: &'static AppJob, fields: Json) -> Result<()> {
    super::events::unheard()?;
    let _turn = super::steps::Turn::of_application();
    reconfigured()?;
    let ended = wait(crate::app_jobs::by_hand(app()?, (job.body)(fields, None), 1)).map_err(|error| error.to_string())?;
    super::events::heard()?;
    match ended {
        Ended::Threw(error) | Ended::Failed(error) => Err(exception(&error)),
        _ => Ok(()),
    }
}

/// `$job->failed($error)` for a helper `SendInvoiceJob->failed`, with the error that the application itself would give it.
pub fn fail(target: &Value, error: laravel::Error) -> Result<()> {
    let (class, properties) = plain_object(target).ok_or("a job")?;
    run(target, &class, &properties, Some(error))
}

thread_local! {
    static ERROR: std::cell::RefCell<Option<laravel::Error>> = const { std::cell::RefCell::new(None) };
}

/// For a helper `SendInvoiceJob::exception`: the error that the job ended with, whose type says what it is.
pub fn with_error<T>(read: impl FnOnce(&laravel::Error) -> T) -> Option<T> {
    ERROR.with_borrow(|error| error.as_ref().map(read))
}

/// Runs what a helper does as an observer of PHP without some jobs of the application, those that `of` selects of a fake:
/// for a setting that the test turns on in a later step, and that the application has from its start. See `sets_later`.
#[cfg(rust_data)]
pub fn without_jobs<T>(of: impl FnOnce(QueueFake) -> QueueFake, work: impl FnOnce() -> T) -> T {
    // laravel-rust asks only the last fake: one of the test keeps its place.
    let is_faked = FAKES.with_borrow(|fakes| fakes.queue.is_some());
    let _dropped = (!is_faked).then(|| of(here(laravel::queue::fake)));
    work()
}

/// For a job of a batch that the test runs by itself: in PHP it does its part and no more, since the batch has the others
/// and what comes after them. The application in Rust may go from one to the next, which waits in this fake.
fn without_its_batch(class: &str) -> Option<QueueFake> {
    let class = class.trim_start_matches('\\');
    if !crate::factories::BATCHED.contains(&(class, true)) || FAKES.with_borrow(|fakes| fakes.queue.is_some()) {
        return None;
    }
    let of_batches = all().filter(|job| php_class((job.queued_as)()).is_some_and(|class| crate::factories::BATCHED.iter().any(|(batched, _)| *batched == class)));
    Some(of_batches.fold(here(laravel::queue::fake), |fake, job| (job.only)(fake)))
}

/// What the test catches of the error of a job in Rust. Its class in PHP is told by the project's helper
/// `SendInvoiceJob::exception`, which gives null for an error that is no class of its own, or by `[rust]` errors.
fn exception_of(class: &str, error: laravel::Error) -> Result<Box<dyn std::error::Error>> {
    #[cfg(not(php_application))]
    if let Some(thrown) = super::doubled_disks::thrown_by(&error) {
        return super::language::thrown(&thrown);
    }
    let Some(helper) = helper(&format!("{}::exception", short(class))) else { return Ok(exception(&error)) };
    let message = text(&error.to_string());
    ERROR.set(Some(error));
    let own = helper(vec![message.clone()]);
    ERROR.set(None);
    let mut classes = vec![text("Exception"), text("Throwable")];
    if let Text(own) = own? {
        let own = String::from_utf8(own)?;
        let own = own.trim_start_matches('\\');
        let parents = crate::factories::EXCEPTIONS.iter().find(|(known, ..)| *known == own).map_or(&[][..], |(_, parents, _)| parents);
        classes = std::iter::once(own).chain(parents.iter().copied()).chain(["Exception", "Throwable"]).map(text).collect();
    }
    let classes = list_of(classes);
    Ok(Box::new(ServiceException { binding: None, code: None, classes, message, exception: Null }))
}

/// A dispatch of the test that took the lock of its unique job in PHP, where the application in Rust locks in its own way.
pub struct Locked {
    class: String,
    /// Its `uniqueId()` by the helper of the project, or all that the job has: two that are equal have one id.
    id: std::result::Result<String, Vec<(String, Value)>>,
    now: laravel::time::Timestamp,
    at: std::time::Instant,
}

impl Locked {
    pub fn class(&self) -> &str {
        &self.class
    }

    /// Whether what the job has tells its lock from every other one of the class.
    pub fn is_by_id(&self) -> bool {
        self.id.is_ok()
    }
}

const SHOULD_BE_UNIQUE: &str = "Illuminate\\Contracts\\Queue\\ShouldBeUnique";

fn is_unique(class: &str) -> bool {
    implements(class, SHOULD_BE_UNIQUE)
}

fn is_queued(class: &str) -> bool {
    implements(class, "Illuminate\\Contracts\\Queue\\ShouldQueue")
}

fn implements(class: &str, contract: &str) -> bool {
    let class = class.trim_start_matches('\\');
    crate::factories::ANCESTORS.iter().any(|(own, ancestors)| *own == class && ancestors.contains(&contract))
}

/// Whether the lock of `laravel_unique_job:...` is kept where `Cache::lock()` doesn't see it: in laravel-rust's fake, or here.
pub fn locks_apart(key: &str) -> bool {
    let Some(class) = key.strip_prefix("laravel_unique_job:").and_then(|key| key.split(':').next()) else { return false };
    FAKES.with_borrow(|fakes| fakes.queue.is_some() && (fakes.locked.iter().any(|locked| locked.class == class) || app_job(class).is_some_and(|job| (job.options)().unique_for.is_some())))
}

/// `PendingDispatch` takes the lock of a unique job before any fake sees it, and nothing runs the job to free it: true when another
/// dispatch of the test has it. A new `Queue::fake()` frees those of the one before.
fn is_locked(class: &str, target: &Value, properties: Vec<(String, Value)>) -> Result<bool> {
    let id = match helper(&format!("{}->uniqueId", short(class))) {
        Some(helper) => Ok(string(&helper(vec![target.clone()])?)?),
        None => Err(properties),
    };
    let (now, at) = (laravel::now().timestamp(), std::time::Instant::now());
    let held = FAKES.with_borrow(|fakes| fakes.locked.iter().find(|locked| locked.class == class && locked.id == id).map(|locked| (locked.now, locked.at)));
    let Some((since, began)) = held else {
        FAKES.with_borrow_mut(|fakes| fakes.locked.push(Locked { class: class.to_owned(), id, now, at }));
        return Ok(false);
    };
    // How long it lasts is a property of the class in PHP. Only a test that moves the clock waits for it.
    let waited = std::time::Duration::try_from(now.duration_since(since)).unwrap_or_default();
    if waited > at - began + std::time::Duration::from_secs(1) {
        return Err(format!("needs PHP ({} is unique, and the test moves the clock between two: the job in Rust doesn't say for how long)", short(class)).into());
    }
    Ok(true)
}

/// `takes_lock`: what `dispatch()` does and `Bus::dispatch($job)` and `Queue::push($job)` don't.
fn send(target: &Value, now: bool, takes_lock: bool) -> Result<Value> {
    let (class, properties) = plain_object(target).ok_or("a job")?;
    if cfg!(php_application) {
        return Err(format!("needs PHP (the job {} of the application in PHP)", short(&class)).into());
    }
    // Where the application says for each push what PHP says once for the class, as `Queue::route()` does.
    if let Some(queued) = helper(&format!("{}->dispatch", short(&class))).filter(|_| !now) {
        // False: this one goes as any other job.
        if queued(vec![target.clone()])? != Bool(false) {
            return Ok(object("Illuminate\\Foundation\\Bus\\PendingDispatch", Vec::new()));
        }
    }
    // dispatch_sync() of laravel-rust passes by no connection, which is what tells the test.
    #[cfg(rust_data)]
    if now && super::doubles::queue::is_heard() && is_queued(&class) {
        return Err(format!("needs PHP (a dispatchSync() of {} while the test listens to the events of the queue)", short(&class)).into());
    }
    let job = in_rust(&class)?;
    let fields = fields(&class, job, &properties)?;
    if !now && is_unique(&class) && FAKES.with_borrow(|fakes| fakes.queue.is_some()) {
        let locks_itself = (job.options)().unique_for.is_some();
        if locks_itself && !takes_lock {
            return Err(format!("needs PHP ({} is unique: Bus::dispatch() and Queue::push() don't ask for its lock in PHP, and laravel-rust does)", short(&class)).into());
        }
        if !locks_itself && takes_lock && is_locked(class.trim_start_matches('\\'), target, properties)? {
            return Ok(object("Illuminate\\Foundation\\Bus\\PendingDispatch", Vec::new()));
        }
    }
    super::events::unheard()?;
    reconfigured()?;
    let app = app()?;
    let sent = wait(async move {
        // What the job does is in the transaction that the test has open, as in PHP.
        let open = laravel_core::db::callbacks::current();
        app.scope(async move || match open {
            Some(open) => laravel_core::db::callbacks::scope(open, (job.send)(fields, now)).await,
            None => (job.send)(fields, now).await,
        })
        .await
    });
    super::events::heard()?;
    sent.map_err(|error| exception(&error))?;
    Ok(if now { Null } else { object("Illuminate\\Foundation\\Bus\\PendingDispatch", Vec::new()) })
}

pub fn is_job(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| php_job(&class).is_some())
}

/// `dispatch(new SendInvoiceJob($order))` and `dispatch_sync(...)`.
pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    match (name, args) {
        // The adapter's check of what is a job.
        ("queueJob", [job]) if is_job(job) => Ok(Some(job.clone())),
        ("dispatch" | "dispatch_sync", [job]) if is_job(job) => send(job, name == "dispatch_sync", true).map(Some),
        _ => Ok(None),
    }
}

/// `SendInvoiceJob::dispatch($order)`, `Bus::dispatchSync(new SendInvoiceJob($order))` and `Queue::push(...)`.
pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let ("Queue", "push", [job]) = (facade(class), name, args) {
        let class = plain_object(job).map(|(class, _)| class).unwrap_or_default();
        // A push passes by no dispatcher: PHP's Bus::fake() doesn't have it.
        if is_job(job) && super::rust_backend::dispatches_to_a_fake(class.trim_start_matches('\\')) {
            return Err("needs PHP (Queue::push() with Bus::fake(): laravel-rust's fake records the jobs of both)".into());
        }
    }
    if let ("Bus", "batch", [jobs]) = (facade(class), name, args) {
        let is_faked = FAKES.with_borrow(|fakes| fakes.queue.is_some() || fakes.bus.is_some());
        return if is_faked || cfg!(php_application) { Ok(None) } else { batch(jobs).map(Some) };
    }
    if let ("Bus" | "Queue", "dispatch" | "dispatchSync" | "dispatchNow" | "push", [job]) = (facade(class), name, args) {
        return if is_job(job) { send(job, matches!(name, "dispatchSync" | "dispatchNow"), false).map(Some) } else { Ok(None) };
    }
    if php_job(class).is_none() || helper(&format!("{}::{name}", short(class))).is_some() {
        return Ok(None);
    }
    let made = |args: &[Value]| -> Result<Value> { construct(class, args)?.ok_or_else(|| "a job".into()) };
    Ok(Some(match (name, args) {
        ("dispatch" | "dispatchSync" | "dispatchNow", args) => send(&made(args)?, name != "dispatch", true)?,
        ("dispatchIf" | "dispatchUnless", [holds @ Callback(_), args @ ..]) => {
            let job = made(args)?;
            if super::asked(holds, &job)?.truthy() == (name == "dispatchIf") { send(&job, false, true)? } else { Null }
        }
        ("dispatchIf" | "dispatchUnless", [holds, args @ ..]) if holds.truthy() == (name == "dispatchIf") => send(&made(args)?, false, true)?,
        ("dispatchIf" | "dispatchUnless", _) => Null,
        _ => return Ok(None),
    }))
}

/// `app()->call([$job, 'handle'])` and `app()->call($job->handle(...))`.
pub fn called(callable: &Value) -> Result<Option<Value>> {
    let method_of = super::rust_backend::method_of(callable);
    let Array(parts) = method_of.as_ref().unwrap_or(callable) else { return Ok(None) };
    match parts.as_slice() {
        [(_, job), (_, name)] if is_job(job) && *name == text("handle") => {
            let (class, properties) = plain_object(job).ok_or("a job")?;
            method(job, &class, &properties, "handle", &[])
        }
        _ => Ok(None),
    }
}

// --- The notifications that wait in the queue ----------------------------------------------
//
// PHP queues each channel of a notification as `SendQueuedNotifications`; the application in Rust has jobs of its own for
// them, those that the project's helper `Notification::jobs` names. What the class of PHP has of one, the project's helper
// `SendQueuedNotifications::of` says: it gets the name of the job and its fields, and gives the properties. Those that are
// emails, and no job of the application, are of its helper `SendQueuedNotifications::mails`, and its helper
// `SendQueuedNotifications->handle` sends one. handle() of the others runs the job itself.

pub const SENDS: &str = "Illuminate\\Notifications\\SendQueuedNotifications";
pub const CHANNELS: &str = "Illuminate\\Notifications\\ChannelManager";
const SENT_BY: &str = "job in Rust";
const FIELDS: &str = "fields in Rust";

/// The notifications that the fake of the queue has, as the callback of an assertion reads them, and the queue of each
/// one, which nobody tells of an email.
pub fn recorded_sends(by_queue: bool) -> Result<Vec<(Value, Value)>> {
    let of = helper("SendQueuedNotifications::of").ok_or("needs PHP (the project has Notification::jobs, and no helper SendQueuedNotifications::of)")?;
    let mut found = Vec::new();
    for job in super::rust_backend::forms::notice_jobs() {
        let records = FAKES.with_borrow(|fakes| fakes.queue.as_ref().map(|fake| (job.recorded)(fake))).transpose();
        for (fields, queue, _) in records.map_err(|error| error.to_string())?.unwrap_or_default() {
            let queue = queue_of(&queue);
            let mut properties = by_name(array_items(of(vec![text(short_name(job.name)), in_value(&fields)?])?))?;
            properties.push((SENT_BY.into(), text(job.name)));
            properties.push((FIELDS.into(), text(&fields.to_string())));
            properties.push(("queue".into(), queue.clone()));
            found.push((held_as(Some(job), SENDS, properties)?, queue));
        }
    }
    if let Some(mails) = helper("SendQueuedNotifications::mails") {
        for (_, mail) in array_items(mails(Vec::new())?) {
            if by_queue {
                return Err("needs PHP (the queue of a notification that the application in Rust sends as an email)".into());
            }
            found.push((object(SENDS, by_name(array_items(mail))?), Null));
        }
    }
    Ok(found)
}

fn method_of_sends(target: &Value, properties: &[(String, Value)], name: &str) -> Result<Value> {
    match name {
        "handle" => {
            let Text(sent_by) = property(properties, SENT_BY) else {
                let send = helper("SendQueuedNotifications->handle").ok_or("needs PHP (->handle() of a notification that the application in Rust sends as an email)")?;
                return send(vec![target.clone()]);
            };
            let job = all().find(|job| job.name.as_bytes() == sent_by.as_slice()).ok_or("a job of the application in Rust")?;
            let fields = serde_json::from_str(&string(property(properties, FIELDS))?)?;
            run_with(target, SENDS, properties, job, fields, None)?;
            Ok(Null)
        }
        "backoff" => Ok(property(properties, "backoff").clone()),
        _ => Err(format!("needs PHP (->{name}() of SendQueuedNotifications)").into()),
    }
}

pub fn method(target: &Value, class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    // Only a job that ended well tells of it here.
    if class == "Illuminate\\Queue\\Events\\JobAttempted" && name == "successful" {
        return Ok(Some(Bool(true)));
    }
    if class == PENDING_BATCH {
        return method_of_pending_batch(target, properties, name, args).map(Some);
    }
    if class == BATCH {
        return method_of_batch(properties, name).map(Some);
    }
    if class == SYNC_JOB {
        return method_of_queued(properties, name).map(Some);
    }
    if class == SENDS {
        return method_of_sends(target, properties, name).map(Some);
    }
    if class == SENDS_MAIL && name == "backoff" {
        return Ok(Some(property(properties, "backoff").clone()));
    }
    // `(new ChannelManager(app()))->sendNow($user, $notification, $channels)`, which no fake takes.
    if class == CHANNELS && name == "sendNow" {
        if let Some(send) = helper("Notification::sendNow") {
            return send(args.to_vec()).map(Some);
        }
    }
    if php_job(class).is_none() {
        return Ok(None);
    }
    if let Some(helper) = helper(&format!("{}->{name}", short(class))) {
        #[cfg(not(php_application))]
        super::events::heard_by_service();
        return helper(std::iter::once(target.clone()).chain(args.iter().cloned()).collect()).map(Some);
    }
    // What a run left. With withFakeQueueInteractions() there may have been none.
    let left = |name: &str| -> Result<&Value> {
        let known = properties.iter().any(|(own, _)| own == name) || property(properties, "interacts").truthy();
        if known { Ok(property(properties, name)) } else { Err("a job that hasn't run".into()) }
    };
    let fakes = |job: Value| {
        set_property(target, "interacts", Bool(true));
        set_property(target, "job", job);
        for (left, _) in properties.iter().filter(|(name, _)| matches!(name.as_str(), "released" | "deleted" | "failure" | "failure as" | "failure is")) {
            set_property(target, left, Null);
        }
        Ok(Some(target.clone()))
    };
    let check = |holds: bool, why: &str| if holds { Ok(Some(target.clone())) } else { failed(format!("the job {} {why}", short(class))) };
    match (name, args) {
        // `$job->handle($this->slack)`: a service of the application, which the job in Rust has already.
        ("handle", services) if super::doubles::hand(services)? => run(target, class, properties, None).map(|()| Some(Null)),
        ("failed", [error]) => run(target, class, properties, Some(error_of(error)?)).map(|()| Some(Null)),
        ("assertFailedWith", [error]) => {
            let said = left("failure")?;
            if *said == Null {
                return check(false, "did not fail");
            }
            const MANUALLY: &str = "Illuminate\\Queue\\ManuallyFailedException";
            let is_class = |name: &str| !name.contains(' ') && (name.contains('\\') || super::language::known_parents(name).is_some());
            let (wanted, message, code) = match (error, plain_object(error)) {
                (Text(_), _) if is_class(&string(error)?) => (string(error)?, None, Null),
                (Text(_), _) => (MANUALLY.to_owned(), Some(error.clone()), Null),
                (_, Some((class, properties))) if properties.iter().any(|(name, _)| name == "message") => {
                    let class = if class == THROWN { string(property(&properties, "class"))? } else { class };
                    (class, Some(property(&properties, "message").clone()), property(&properties, "code").clone())
                }
                _ => return Err(format!("needs PHP (->assertFailedWith() with {})", shown(error)).into()),
            };
            let wanted = wanted.trim_start_matches('\\');
            let told = array_items(left("failure is")?.clone());
            // An error that nothing tells the class of may have its name in Rust, or be only a message, as what PHP
            // makes of fail('...').
            let kind = string(left("failure as")?)?;
            let kind = short(kind.trim_end_matches('>').rsplit("::").next().unwrap_or_default());
            let is = match wanted {
                _ if !told.is_empty() => Some(told.iter().any(|(_, class)| *class == text(wanted))),
                "Exception" | "Throwable" => Some(true),
                MANUALLY if matches!(kind, "Message" | "Error") => Some(true),
                _ if kind == short(wanted) => Some(true),
                _ => None,
            };
            let differs = message.as_ref().is_some_and(|message| message != said);
            if is == Some(false) || differs && (is.is_some() || wanted == MANUALLY) {
                return check(false, &format!("failed with {}, expected {}", shown(said), message.as_ref().map_or_else(|| short(wanted).to_owned(), shown)));
            }
            if is.is_none() || !matches!(code, Null | Int(0)) {
                return Err(format!("needs PHP (->assertFailedWith({}): the job in Rust failed with {})", short(wanted), shown(said)).into());
            }
            Ok(Some(target.clone()))
        }
        ("withFakeQueueInteractions", []) => fakes(Null),
        ("setJob", [given]) if plain_object(given).is_some_and(|(class, _)| class == FAKE) => fakes(given.clone()),
        // One that only says that a queue runs the job, as it always does in Rust. What it expects is told at the end.
        ("setJob", [given]) if super::doubles::is_double(given) => Ok(Some(target.clone())),
        ("assertReleased", []) => check(*left("released")? != Null, "was not released"),
        ("assertReleased", [delay]) => {
            let delay = match delay {
                Int(_) | Null => delay.clone(),
                _ => return Err(format!("->assertReleased() with {}", shown(delay)).into()),
            };
            let released = left("released")?;
            check(*released != Null && (delay == Null || *released == delay), &format!("was released for {}, expected {}", shown(released), shown(&delay)))
        }
        ("assertNotReleased", []) => check(*left("released")? == Null, "was released"),
        ("assertFailed", []) => check(*left("failure")? != Null, "did not fail"),
        ("assertNotFailed", []) => check(*left("failure")? == Null, "failed"),
        ("assertDeleted", []) => check(left("deleted")?.truthy(), "was not deleted"),
        ("assertNotDeleted", []) => check(!left("deleted")?.truthy(), "was deleted"),
        ("uniqueId", []) => {
            let job = in_rust(class)?;
            let fields = fields(class, job, properties)?;
            let id = wait(app()?.scope(async move || (job.unique_id)(fields).await)).map_err(|error| error.to_string())?;
            Ok(Some(text(&id)))
        }
        // A job in Rust that has to know its queue keeps it in a field.
        ("onQueue", [queue]) if in_rust(class)?.fields.iter().any(|(name, _)| *name == "queue") => {
            set_property(target, "queue", queue.clone());
            Ok(Some(target.clone()))
        }
        // The options of the job in Rust say it: without one there is nothing to ask.
        ("backoff", []) => match properties.iter().find(|(own, _)| own == "backoff") {
            Some((_, value)) => Ok(Some(value.clone())),
            None => in_rust(class).map(|_| Some(Null)),
        },
        // laravel-rust says for how long a job is tried again, from when it is queued: now.
        ("retryUntil", []) if (in_rust(class)?.options)().retry_for.is_some() => {
            let lasts = (in_rust(class)?.options)().retry_for.map_or(Null, seconds);
            php("now()->addSeconds($seconds)", vec![lasts]).map(Some)
        }
        _ => Err(format!("needs PHP (->{name}() of the job {}, which calls PHP)", short(class)).into()),
    }
}

/// The jobs of a class that the fake recorded, as the callback of an assertion reads them, and the queue of each one. The
/// project's helper `SendInvoiceJob::params` gives the parameters that the names of the fields don't, or null for a job
/// that is of another class. With `delay => true` it says that the application always gives the job a delay: the fake
/// counts one of no seconds as none, and Laravel keeps its date. With `delay => 'seconds'`, that PHP gives it as a number.
pub fn recorded(fake: &QueueFake, class: &str) -> Result<Vec<(Value, Value)>> {
    let (class, params) = php_job(class).ok_or_else(|| format!("needs PHP ({class} is no job of the application)"))?;
    let job = in_rust(class)?;
    let chains = (job.chains)(fake);
    let mut found = Vec::new();
    for (index, (stored, queue, delay)) in (job.recorded)(fake).map_err(|error| error.to_string())?.into_iter().enumerate() {
        let Some(mut properties) = in_php(class, params, &stored, delay)? else { continue };
        let queue = queue_of(&queue);
        properties.push(("queue".into(), queue.clone()));
        properties.push(("chained".into(), list_of(chains.get(index).map(chained).transpose()?.unwrap_or_default())));
        found.push((held(class, properties)?, queue));
    }
    Ok(found)
}

/// The jobs that wait for another in its chain, which PHP keeps serialized: unserialize() gives each one as it is here.
fn chained(chain: &laravel::queue::JobList) -> Result<Vec<Value>> {
    let mut found = Vec::new();
    for index in 0..chain.len() {
        let mut one = object("a job that waits in a chain", Vec::new());
        for job in all() {
            let Some(stored) = (job.chained)(chain, index).map_err(|error| error.to_string())? else { continue };
            let classes = classes_in_php(job);
            let several = classes.len() > 1;
            let class = if several { told_by_fields(job, &classes, &stored)? } else { classes.first().copied() };
            let made = match class.and_then(php_job) {
                Some((class, params)) => in_php(class, params, &stored, 0)?.map(|properties| held(class, properties)).transpose()?,
                None => None,
            };
            match made {
                Some(made) => one = made,
                None if several => return Err(format!("needs PHP (which job of PHP waits in the chain as {})", job.name).into()),
                None => {}
            }
            break;
        }
        found.push(one);
    }
    Ok(found)
}

pub const SENDS_MAIL: &str = "Illuminate\\Mail\\SendQueuedMailable";

/// The mails that wait in the queue, each in the job of the application that sends it: PHP has one class for them all,
/// whose options are those of the mailable.
pub fn recorded_mails(carriers: impl Iterator<Item = &'static AppJob>) -> Result<Vec<(Value, Value)>> {
    let mut found = Vec::new();
    for job in carriers {
        let mail = helper(&format!("{}::mail", short_name(job.name))).ok_or("a helper")?;
        let recorded = FAKES.with_borrow(|fakes| fakes.queue.as_ref().map(|fake| (job.recorded)(fake))).transpose();
        for (fields, queue, _) in recorded.map_err(|error| error.to_string())?.unwrap_or_default() {
            let mailable = mail(vec![in_value(&fields)?])?;
            if mailable != Null {
                let queue = queue_of(&queue);
                found.push((held_as(Some(job), SENDS_MAIL, vec![("mailable".into(), mailable), ("queue".into(), queue.clone())])?, queue));
            }
        }
    }
    Ok(found)
}

/// The properties of the job of PHP that these fields are of, or None when they are of another class.
fn in_php(class: &str, params: &[(&'static str, &'static str, &'static str)], stored: &Json, delay: u64) -> Result<Option<Vec<(String, Value)>>> {
    let read = |field: &str| stored.get(field).map(|value| parse_json(value.to_string().as_bytes()).unwrap_or(Null));
    let told = match helper(&format!("{}::params", short(class))) {
        Some(helper) => match helper(vec![in_value(stored)?])? {
            Null => return Ok(None),
            told => array_items(told),
        },
        None => Vec::new(),
    };
    let mut properties = Vec::new();
    for (name, _, kind) in params {
        let own = snake(name);
        let value = match told.iter().find(|(param, _)| *param == text(name)) {
            Some((_, value)) => Some(value.clone()),
            None => match (read(&own), read(&format!("{own}_id")).or_else(|| read(&named_by_model(params, (name, "", kind), |field| stored.get(field).is_some())?))) {
                (Some(id), _) | (None, Some(id)) if info(kind).is_ok() && id != Null => Some(super::rust_backend::static_call(kind, "find", vec![id])?),
                (value, _) => value,
            },
        };
        if let Some(value) = value {
            properties.push(((*name).to_owned(), value));
        }
    }
    // What the class declares besides them.
    for (name, value) in &told {
        let name = string(name)?;
        if name != "delay" && !params.iter().any(|(param, ..)| *param == name) {
            properties.push((name, value.clone()));
        }
    }
    let later = || format_time(laravel::now().timestamp() + std::time::Duration::from_secs(delay));
    let is_delayed = delay > 0 || told.iter().any(|(name, value)| *name == text("delay") && value.truthy());
    let in_seconds = told.iter().any(|(name, value)| *name == text("delay") && *value == text("seconds"));
    properties.push(("delay".into(), if !is_delayed { Null } else if in_seconds { Int(i64::try_from(delay)?) } else { text(&later()) }));
    Ok(Some(properties))
}
