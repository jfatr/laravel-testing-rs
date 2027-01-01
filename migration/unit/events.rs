// The events of the models for the rows that the steps write, as Eloquent fires them: the closures and the
// observers of the application, whose PHP the evaluator runs, and the listeners that a test adds. Compiled inside
// backend.rs, as models.rs. A row that the application in Rust writes has the hooks of its own model.

/// What a PHP model keeps besides its attributes, by the id of the model.
#[derive(Default)]
pub struct Memory {
    /// getChanges() and getPrevious(): what the last update wrote, and what was there.
    changes: HashMap<u64, (Vec<(String, Value)>, Vec<(String, Value)>)>,
    /// `$model->wasRecentlyCreated`.
    created: HashSet<u64>,
    /// What the package of a tree keeps in the object of a row, by its column: the parent and the place before.
    previous: HashMap<(u64, &'static str), Value>,
    /// setRelation(): the relations that the model has without a query.
    relations: HashMap<u64, Vec<(String, Value)>>,
    /// Those of them that were read as a list: setRelation() leaves the array that it gets.
    collections: HashSet<(u64, String)>,
    /// The relations that were read or loaded, for relationLoaded().
    loaded: HashSet<(u64, String)>,
    /// The models that no query gave, such as those of `new` and create(): nothing of `$with` is loaded in them.
    made: HashSet<u64>,
    /// The properties that the class declares, once they change.
    properties: HashMap<(u64, String), Value>,
    /// The models that forceDelete() deletes now, for isForceDeleting().
    forcing: HashSet<u64>,
    /// `Task::creating(fn)` of the test: class, event and function.
    heard: Vec<(String, String, Value)>,
    /// The models whose reads by the application the listeners of the test hear.
    #[cfg(all(rust_data, not(php_application)))]
    reads: Vec<(String, Read)>,
    /// The models whose writes by the application the listeners of the test hear.
    #[cfg(all(rust_data, not(php_application)))]
    writes: Vec<(String, Write)>,
    /// The classes whose listeners flushEventListeners() took away.
    flushed: HashSet<String>,
    /// Event::fake() of every event, which the models dispatch to as well.
    faked: bool,
    /// Event::fake() of the test, of some events or of all.
    kept: bool,
    /// The events that a write doesn't fire: increment() has no saving.
    muted: Vec<&'static str>,
    /// The events that the listeners of the test heard already, of a write that goes on another way, and whether
    /// those of the application did.
    told: Vec<(&'static str, bool)>,
    /// The functions that wait for the end of DB::transaction(), and how many are open.
    waiting: Vec<Value>,
    transactions: usize,
    /// Those that the test began itself: the connection, and how many functions waited then.
    begun: Vec<(String, usize)>,
    /// What the listeners of the application, and the test through the same functions, keep in Laravel's context.
    context: Vec<(Value, Value)>,
    /// How many listeners of the application run now, one inside another.
    running: usize,
    /// The arrays for a column that they wrote, whose texts of a moment are texts and no dates of PHP.
    told_texts: Vec<Value>,
}

const OBSERVABLE: &[&str] =
    &["retrieved", "creating", "created", "updating", "updated", "saving", "saved", "deleting", "deleted", "trashed", "restoring", "restored", "replicating", "forceDeleting", "forceDeleted"];

fn id_of(value: &Value) -> u64 {
    if let Object(id) = value { *id } else { u64::MAX }
}

impl Memory {
    /// The listeners that the test itself gives to an event.
    fn of_test<'a>(&'a self, class: &'a str, event: &'a str) -> impl Iterator<Item = &'a Value> {
        let is_told = self.told.iter().any(|(told, _)| *told == event);
        self.heard.iter().filter(move |(owner, name, _)| !is_told && owner == class && name == event).map(|(.., function)| function)
    }
}

fn memory<T>(work: impl FnOnce(&mut Memory) -> T) -> T {
    STATE.with_borrow_mut(|state| work(&mut state.events))
}

/// Whether nothing hears the models now: withoutEvents(), saveQuietly().
fn quiet() -> bool {
    #[cfg(rust_data)]
    if data::quiet() {
        return true;
    }
    memory(|memory| memory.faked)
}

fn of_test(class: &str, event: &str) -> Vec<Value> {
    memory(|memory| memory.of_test(class, event).cloned().collect())
}

/// Whether the test listens to one of these events of the model.
pub fn of_test_any(info: &ModelInfo, events: &[&str]) -> bool {
    !quiet() && memory(|memory| events.iter().any(|event| memory.of_test(info.class, event).next().is_some()))
}

// --- Running them ------------------------------------------------------------------

/// Fires an event: false when a listener that goes before the write stops it. `own`: the listeners of the
/// application too, and not only those of the test.
///
/// Those before a write are asked in order until one answers something, and it decides (Dispatcher::until()); those
/// after it run until one answers false.
pub fn fire(info: &ModelInfo, event: &'static str, value: &Value, own: bool) -> Result<bool> {
    if quiet() || memory(|memory| memory.muted.contains(&event)) {
        return Ok(true);
    }
    let halts = matches!(event, "saving" | "creating" | "updating" | "deleting" | "restoring" | "forceDeleting");
    let flushed = memory(|memory| memory.flushed.contains(info.class) || memory.told.contains(&(event, true)));
    let of_application = info.events.iter().filter(|(name, _)| own && !flushed && *name == event).map(|(_, place)| Listener::Application(place));
    for listener in of_application.chain(of_test(info.class, event).into_iter().map(Listener::Test)) {
        let answer = match listener {
            Listener::Test(function) => invoke(&function, vec![value.clone()])?,
            Listener::Application(place) => run(info, event, place, value)?,
        };
        if halts && answer != Null {
            return Ok(answer != Bool(false));
        }
        if answer == Bool(false) {
            break;
        }
    }
    Ok(true)
}

enum Listener {
    Application(&'static str),
    Test(Value),
}

/// A listener of the application. One that gets to something with no Rust form stops there, and the case that fails
/// afterwards needs PHP: the reason names what it is.
fn run(info: &ModelInfo, event: &str, place: &'static str, value: &Value) -> Result<Value> {
    let done = if let Some((class, method)) = place.split_once('@').or_else(|| (!place.contains(".php:")).then_some((place, "handle"))) {
        let Some((_, properties, hears)) = crate::factories::OBSERVERS.iter().find(|(name, ..)| *name == class) else { return Ok(skipped(info, event, place, "")) };
        // The container makes the observer for each event, or gives what the test put in its place.
        let double = super::doubles::resolved(class);
        let observer = match &double {
            Some(double) => double.clone(),
            None => injected(class).map_or_else(|| Ok(given(class, properties, 0)), |made| made)?,
        };
        match *hears {
            _ if double.is_some_and(|double| super::doubles::is_double(&double)) => super::doubles::call(&observer, method, std::slice::from_ref(value)).map(Some),
            "queue" => return Ok(skipped(info, event, place, "a listener of the queue")),
            "commit" => {
                let Some(source) = method_source(class, method) else { return Ok(skipped(info, event, place, "")) };
                let listener = php(source, Vec::new())?;
                return after_commit(object(LATER, vec![("function".into(), listener), ("observer".into(), observer), ("model".into(), value.clone()), ("place".into(), text(place)), ("event".into(), text(event))])).map(|()| Null);
            }
            _ => {
                #[cfg(rust_data)]
                let _ = data::objects::handed();
                observer_method(class, method, &observer, std::slice::from_ref(value))
            }
        }
    } else {
        let source = crate::factories::LISTENERS.iter().find(|(class, at, _)| *class == info.class && *at == place);
        source.map(|(_, _, source)| listen(info.class, source, vec![value.clone()])).transpose()
    };
    settled(info, event, place, done)
}

/// The object that the container makes of a class whose PHP is here, whose constructor runs. None: nothing more is known of
/// it than the table says. What stops in the constructor leaves the object to what only PHP knows.
fn injected(class: &str) -> Option<Result<Value>> {
    listened(class).filter(|(_, path, _, made)| !path.is_empty() && made.is_empty())?;
    match asking(|| super::language::injected(class, &[])) {
        Ok(made) => made.map(Ok),
        Err(error) if thrown(&error) => Some(Err(error)),
        Err(error) => Some(Ok(object(&format!("{ONLY_PHP}{class}: {}", cause(&error.to_string())), Vec::new()))),
    }
}

/// A class whose object only PHP can make: nothing of it has a Rust form.
const ONLY_PHP: &str = "what the container makes of ";

/// An object that the container makes, with those that it gives to the constructor: what the test put there, what a
/// provider of the application binds, or one of the class itself.
fn given(class: &str, properties: &[(&str, &str)], depth: usize) -> Value {
    let of = |kind: &str| {
        if let Some(bound) = super::doubles::resolved(kind) {
            return bound;
        }
        let bound = crate::factories::LISTENER_BINDINGS.iter().find(|(asked, _)| *asked == kind).map(|(_, made)| *made);
        if bound == Some("") {
            return object(&format!("{ONLY_PHP}{kind}"), Vec::new());
        }
        let kind = bound.unwrap_or(kind);
        let known = crate::factories::LISTENER_SERVICES.iter().find(|(name, _)| *name == kind);
        // Those of Laravel, by the contract that asks for them.
        #[cfg(rust_data)]
        match kind {
            "Illuminate\\Contracts\\Auth\\Factory" => return object(super::steps::AUTH, Vec::new()),
            "Illuminate\\Contracts\\Cache\\Factory" => return object(super::steps::STORE, Vec::new()),
            _ => {}
        }
        // Two services that ask for each other, which Laravel can't make either.
        match known.filter(|_| depth < 8) {
            Some((_, properties)) => given(kind, properties, depth + 1),
            None => injected(kind).and_then(Result::ok).unwrap_or_else(|| object(kind, Vec::new())),
        }
    };
    object(class, properties.iter().map(|(name, kind)| ((*name).to_owned(), of(kind))).collect())
}

/// What a listener answered: an exception that it throws is the test's, and what the evaluator can't do is noted.
fn settled(info: &ModelInfo, event: &str, place: &str, done: Result<Option<Value>>) -> Result<Value> {
    match done {
        Ok(Some(answer)) => Ok(answer),
        Ok(None) => Ok(skipped(info, event, place, "")),
        Err(error) if thrown(&error) => Err(error),
        Err(error) => Ok(skipped(info, event, place, &cause(&error.to_string()))),
    }
}

#[allow(clippy::borrowed_box)]
fn thrown(error: &Box<dyn std::error::Error>) -> bool {
    error.is::<Failed>() || error.is::<ServiceException>() || error.is::<Restart>() || error.is::<Skipped>()
}

fn skipped(info: &ModelInfo, event: &str, place: &str, why: &str) -> Value {
    skip(format!("{} runs PHP on {event}: {place}{}{why}", short(info.class), if why.is_empty() { "" } else { ", which stops at " }));
    Null
}

/// The part of "needs PHP (X::y(): needs PHP (...)): code" that says what is missing.
fn cause(error: &str) -> String {
    let mut said = error;
    while let Some(inner) = said.split_once("needs PHP (").map(|(_, inner)| inner) {
        said = inner;
    }
    if let Some((_, asked)) = said.split_once(REGISTER) {
        said = asked;
    }
    // Up to the parenthesis that closes the reason: those of a call in it have their own.
    let mut open = 0;
    let end = said.char_indices().find(|(_, letter)| {
        open += i32::from(*letter == '(') - i32::from(*letter == ')');
        open < 0 || *letter == '\n'
    });
    said[..end.map_or(said.len(), |(at, _)| at)].chars().take(200).collect()
}

/// Runs PHP of the application whose dates and cases are none of the step's, but for the case that it is given.
fn listen(class: &str, source: &str, args: Vec<Value>) -> Result<Value> {
    #[cfg(rust_data)]
    let handed = data::objects::handed();
    let work = || {
        #[cfg(rust_data)]
        if let Some((class, value)) = handed {
            data::objects::case(&class, &value);
        }
        let function = php(source, Vec::new())?;
        invoke(&function, args)
    };
    memory(|memory| memory.running += 1);
    #[cfg(rust_data)]
    let done = data::objects::aside(work);
    #[cfg(not(rust_data))]
    let done = work();
    // A step that runs again starts with a memory of its own.
    memory(|memory| memory.running = memory.running.saturating_sub(1));
    done.map_err(|error| if thrown(&error) || is_refusal(&error.to_string()) { error } else { format!("needs PHP ({}: {error})", short(class)).into() })
}

/// Runs what the application reads of its own classes, as a listener does: `UploadDisk::bucket()` in what a request
/// factory of the tests gives is the PHP of that class.
pub fn asking<T>(work: impl FnOnce() -> T) -> T {
    memory(|memory| memory.running += 1);
    let done = work();
    memory(|memory| memory.running = memory.running.saturating_sub(1));
    done
}

fn method_source(class: &str, name: &str) -> Option<&'static str> {
    crate::factories::OBSERVER_METHODS.iter().find(|(owner, method, _)| *owner == class && *method == name).map(|(.., source)| *source)
}

/// A method of another class of the application that a listener asks. A test that names the same one asks for what
/// the application in Rust does, and gets none of this.
fn asked_source(class: &str, name: &str) -> Option<&'static str> {
    if memory(|memory| memory.running) == 0 {
        return None;
    }
    crate::factories::LISTENER_METHODS.iter().find(|(owner, method, _)| *owner == class && *method == name).map(|(.., source)| *source)
}

/// A class of the application that the listeners make, and that the project has no helper for: its PHP runs here too.
fn listened(class: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    type Own = HashMap<&'static str, &'static (&'static str, &'static str, &'static str, &'static str)>;
    static OWN: std::sync::LazyLock<Own> = std::sync::LazyLock::new(|| {
        let told: HashSet<&str> = super::rust_backend::helpers().iter().filter_map(|(name, _)| name.split_once("->").or_else(|| name.split_once("::")).map(|(class, _)| class)).collect();
        let is_of_tests = |class: &str| crate::factories::TEST_CLASSES.iter().chain(crate::factories::SEEDERS).any(|(known, _)| *known == class);
        crate::factories::LISTENER_CLASSES.iter().filter(|(class, ..)| !told.contains(short(class)) && !is_of_tests(class)).map(|known| (known.0, known)).collect()
    });
    OWN.get(class.trim_start_matches('\\')).copied()
}

pub fn is_listened(class: &str) -> bool {
    listened(class).is_some()
}

/// The PHP of one of these classes, while a listener runs. A test that makes one itself asks for what the application in
/// Rust does.
pub fn class_source(class: &str) -> Result<Option<String>> {
    let Some((class, path, ..)) = listened(class).filter(|(_, path, ..)| !path.is_empty() && memory(|memory| memory.running) > 0) else { return Ok(None) };
    std::fs::read_to_string(path).map(Some).map_err(|error| format!("the class {class}: {path}: {error}").into())
}

/// Why a listener can't have an object of this class of the application.
pub fn gap(class: &str) -> Option<String> {
    let (class, _, gap, _) = listened(class).filter(|(_, path, ..)| path.is_empty() && memory(|memory| memory.running) > 0)?;
    Some(format!("needs PHP (the class {class}, which has {gap})"))
}

pub fn listening() -> bool {
    memory(|memory| memory.running > 0)
}

/// Whether an array has the text of a moment, which may be a date of PHP: the JSON of one is another text.
pub fn may_have_dates(value: &Value) -> bool {
    match value {
        Array(items) => items.iter().any(|(_, item)| may_have_dates(item) || matches!(item, Text(written) if is_moment(written))),
        _ => false,
    }
}

pub fn is_moment(written: &[u8]) -> bool {
    written.len() >= 19 && written[..19].iter().zip(b"0000-00-00 00:00:00").all(|(own, form)| if *form == b'0' { own.is_ascii_digit() } else { own == form })
}

/// Notes an array whose texts are none of those, as the code that made it says.
pub fn tells_texts(value: &Value) {
    memory(|memory| memory.told_texts.push(value.clone()));
}

/// An array that a listener gives to a column of JSON, when what made it doesn't say whether it has dates.
pub fn is_doubtful(value: &Value) -> bool {
    listening() && may_have_dates(value) && !memory(|memory| memory.told_texts.contains(value))
}

/// Whether a listener dispatches an event that nothing of the application hears: PHP does nothing with it. One that
/// somebody hears, or that a fake of the test keeps, needs PHP.
fn is_unheard(class: &str) -> Result<bool> {
    let class = class.trim_start_matches('\\');
    let Some((_, hears)) = crate::factories::LISTENER_EVENTS.iter().find(|(event, _)| listening() && *event == class && is_listened(class)) else { return Ok(false) };
    let why = if memory(|memory| memory.faked || memory.kept) { "the test has a fake of the events" } else { *hears };
    if why.is_empty() { Ok(true) } else { Err(format!("needs PHP (the event {} of a listener: {why})", short(class)).into()) }
}

pub fn hears_nobody(event: &Value) -> Result<bool> {
    plain_object(event).map_or(Ok(false), |(class, _)| is_unheard(&class))
}

/// Whether an object of this class has the method in the tables of the listeners, which go first.
pub fn has_own(class: &str, name: &str) -> bool {
    method_source(class, name).or_else(|| asked_source(class, name)).is_some()
}

/// The class of the object that the container gives to a listener that asks for this one.
pub fn of_container(class: &str) -> Result<String> {
    let class = class.trim_start_matches('\\');
    if memory(|memory| memory.running) == 0 || listened(class).is_none() {
        return Ok(class.to_owned());
    }
    let bound = crate::factories::LISTENER_BINDINGS.iter().find(|(asked, _)| *asked == class).map_or(class, |(_, made)| *made);
    let why = if bound.is_empty() { Some("what a provider of the application says of it") } else { listened(bound).map(|(.., made)| *made).filter(|made| !made.is_empty()) };
    match why {
        Some(why) => Err(format!("needs PHP (what the container gives for {}: {why})", short(class)).into()),
        None => Ok(bound.to_owned()),
    }
}

/// `$this->notify($issue)` of an observer. None: it has no such method, or one that the evaluator can't read.
pub fn observer_method(class: &str, name: &str, observer: &Value, args: &[Value]) -> Result<Option<Value>> {
    let Some(source) = method_source(class, name).or_else(|| asked_source(class, name)) else { return Ok(None) };
    listen(class, source, std::iter::once(observer.clone()).chain(args.iter().cloned()).collect()).map(Some)
}

/// `Context::get('seeding', false)` of a function that a listener asks. None: another method.
pub fn context(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let held = |key: &Value| memory(|memory| memory.context.iter().find(|(own, _)| own == key).map(|(_, value)| value.clone()));
    Ok(Some(match (name, args) {
        ("has", [key]) => Bool(held(key).is_some()),
        ("missing", [key]) => Bool(held(key).is_none()),
        ("get", [key, rest @ ..]) if rest.len() <= 1 => match (held(key).filter(|value| *value != Null), rest) {
            (Some(value), _) => value,
            (None, [default @ Callback(_)]) => invoke(default, Vec::new())?,
            (None, [default]) => default.clone(),
            (None, _) => Null,
        },
        ("add", [key, rest @ ..]) if rest.len() <= 1 => {
            let given = if let Array(given) = key { given.clone() } else { vec![(key.clone(), rest.first().cloned().unwrap_or(Null))] };
            memory(|memory| {
                memory.context.retain(|(own, _)| !given.iter().any(|(key, _)| key == own));
                memory.context.extend(given);
            });
            Null
        }
        ("forget", [key]) => {
            let keys: Vec<Value> = if let Array(keys) = key { keys.iter().map(|(_, key)| key.clone()).collect() } else { vec![key.clone()] };
            memory(|memory| memory.context.retain(|(own, _)| !keys.contains(own)));
            Null
        }
        _ => return Ok(None),
    }))
}

// --- After the transaction ------------------------------------------------------------

const LATER: &str = "a listener after the commit";

/// DB::afterCommit(): at once, unless DB::transaction() of a step is open. The transaction of the case itself
/// doesn't count, as in RefreshDatabase.
pub fn after_commit(function: Value) -> Result<()> {
    if memory(|memory| memory.transactions > 0) {
        memory(|memory| memory.waiting.push(function));
        return Ok(());
    }
    committed(&function)
}

fn committed(function: &Value) -> Result<()> {
    let Some((class, parts)) = plain_object(function).filter(|(class, _)| class == LATER) else { return invoke(function, Vec::new()).map(drop) };
    let part = |name: &str| parts.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone()).ok_or_else(|| format!("{class} without {name}"));
    let value = part("model")?;
    let found = model(&value).ok_or("expected a model")?;
    let (function, observer) = (part("function")?, part("observer")?);
    let done = asking(|| invoke(&function, vec![observer, value])).map(Some);
    settled(info(&found.class)?, &string(&part("event")?)?, &string(&part("place")?)?, done).map(drop)
}

/// DB::transaction(): what waits for its end runs when it is the outer one, and never when it fails.
pub fn transaction<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    let before = memory(|memory| {
        memory.transactions += 1;
        memory.waiting.len()
    });
    let done = work();
    let ready = memory(|memory| {
        memory.transactions -= 1;
        if done.is_err() {
            memory.waiting.truncate(before);
        }
        if memory.transactions == 0 { std::mem::take(&mut memory.waiting) } else { Vec::new() }
    });
    for function in ready {
        committed(&function)?;
    }
    done
}

/// `DB::beginTransaction()` of a connection: which one it is of those open.
pub fn begin(connection: String) -> usize {
    memory(|memory| {
        memory.transactions += 1;
        memory.begun.push((connection, memory.waiting.len()));
        memory.begun.len()
    })
}

/// The last transaction that the test began, when it is of this connection.
pub fn level(connection: &str) -> Option<usize> {
    memory(|memory| memory.begun.last().filter(|(name, _)| name == connection).map(|_| memory.begun.len()))
}

/// `DB::commit()` or `DB::rollBack()` of the last one. What waited for it runs or goes with it.
pub fn end(commits: bool) -> Result<()> {
    let ready = memory(|memory| {
        let Some((_, before)) = memory.begun.pop() else { return Vec::new() };
        memory.transactions -= 1;
        if !commits {
            memory.waiting.truncate(before);
        }
        if memory.transactions == 0 { std::mem::take(&mut memory.waiting) } else { Vec::new() }
    });
    ready.iter().try_for_each(committed)
}

// --- The writes made here -----------------------------------------------------------------

/// An event before a write, for a row whose columns that are not in `stored` with that value have no cast yet. The
/// model holds the row while the listeners run, and gives it back with what they changed. False: they stopped it.
pub fn before(info: &ModelInfo, event: &'static str, row: &mut Vec<(String, Value)>, stored: &mut Vec<(String, Value)>, value: &mut Option<Value>) -> Result<bool> {
    let helped = helper(&format!("{}::{event}", short(info.class))).is_some();
    if helped {
        let given = value.as_ref().filter(|value| model(value).is_some_and(|found| found.exists)).cloned().unwrap_or(Null);
        before_event(info, event, row, &given)?;
    }
    if quiet() || (helped || !info.events.iter().any(|(name, _)| *name == event)) && of_test(info.class, event).is_empty() {
        return Ok(true);
    }
    cast(info, row, stored)?;
    let value = value.get_or_insert_with(|| remember(Model { class: info.class.to_owned(), attributes: Vec::new(), exists: false, original: Vec::new() })).clone();
    let mut found = model(&value).ok_or("expected a model")?;
    for (column, new) in row.iter() {
        put(&mut found.attributes, column, new.clone());
    }
    replace(&value, found);
    let goes_on = fire(info, event, &value, !helped)?;
    let found = model(&value).ok_or("expected a model")?;
    *row = if found.exists { dirty(&found)? } else { found.attributes };
    stored.clone_from(row);
    Ok(goes_on)
}

/// Sets the value of this name, at the end when there is none yet.
pub fn put(columns: &mut Vec<(String, Value)>, column: &str, value: Value) {
    match columns.iter_mut().find(|(name, _)| name == column) {
        Some(entry) => entry.1 = value,
        None => columns.push((column.to_owned(), value)),
    }
}

/// The cast of each column that is not stored already with that value, which is stored from then on. The mutator of a
/// column may write others.
pub fn cast(info: &ModelInfo, row: &mut Vec<(String, Value)>, stored: &mut Vec<(String, Value)>) -> Result<()> {
    for (column, value) in std::mem::take(row) {
        if stored.iter().any(|(name, before)| *name == column && *before == value) {
            put(row, &column, value);
            continue;
        }
        #[cfg(rust_data)]
        if let Some(columns) = data::mutated(info, None, &column, &value, row)? {
            // Nobody gave the value that the class begins with, which PHP leaves as it is. A given one may be the same.
            let begins = info.defaults.iter().any(|(name, json)| *name == column && parse_json(json.as_bytes()).as_ref() == Some(&value));
            if begins && (columns.iter().any(|(name, _)| *name != column) || columns.iter().any(|(_, changed)| *changed != value)) {
                return Err(format!("needs PHP (the mutator of ->{column} of {}, for the value that it has before any is given)", short(info.class)).into());
            }
            columns.into_iter().for_each(|(column, value)| put(row, &column, value));
            continue;
        }
        let value = cast_set(info, &column, value, row)?;
        put(row, &column, value);
    }
    *stored = row.to_vec();
    Ok(())
}

/// An event after a write, or around a delete.
pub fn after(info: &ModelInfo, event: &'static str, value: &Value) -> Result<bool> {
    let helped = helper(&format!("{}::{event}", short(info.class))).is_some();
    if helped && !memory(|memory| memory.muted.contains(&event)) {
        after_event(info, event, value)?;
    }
    fire(info, event, value, !helped)
}

/// The model of a row that was written: `written` are the columns of the write, which are dirty until the end of
/// `saved`, as Eloquent has them for its listeners. `fresh`: the row as the database has it.
pub fn written(value: &Value, written: &[(String, Value)], mut fresh: Vec<(String, Value)>) -> Result<()> {
    let found = model(value).ok_or("expected a model")?;
    let is_written = |column: &str| written.iter().any(|(name, _)| name == column);
    if found.exists {
        keep_place(&found, &mut fresh, is_written);
    }
    let before = |column: &str| found.original.iter().find(|(name, _)| name == column).cloned();
    let original = fresh.iter().filter_map(|(column, value)| if is_written(column) { before(column) } else { Some((column.clone(), value.clone())) }).collect();
    let id = id_of(value);
    if found.exists {
        let changes = fresh.iter().filter(|(column, _)| is_written(column)).cloned().collect();
        let previous = written.iter().filter_map(|(column, _)| before(column)).collect();
        memory(|memory| memory.changes.insert(id, (changes, previous)));
    } else {
        memory(|memory| memory.created.insert(id));
    }
    let class = found.class.clone();
    replace(value, Model { class: found.class, attributes: fresh, exists: true, original });
    if !found.exists {
        forget_place(id, &class);
    }
    Ok(())
}

// --- The rows of a tree ------------------------------------------------------------

/// The columns of the parent and of the place of a row, for a class of franzose/closure-table.
fn tree(class: &str) -> Option<(&'static str, &'static str)> {
    crate::factories::TREES.iter().find(|(known, ..)| *known == class).map(|(_, parent, position)| (*parent, *position))
}

fn held(columns: &[(String, Value)], column: &str) -> Value {
    columns.iter().find(|(name, _)| name == column).map_or(Null, |(_, value)| value.clone())
}

/// The place that the setter of the package keeps: none for the null of a new row, and no negative one.
pub fn place(model: &mut Model) {
    let Some((_, position)) = tree(&model.class).filter(|_| !model.exists) else { return };
    model.attributes.retain(|(name, value)| name != position || *value != Null);
    if let Some((_, value)) = model.attributes.iter_mut().find(|(name, value)| name == position && matches!(value, Int(..0))) {
        *value = Int(0);
    }
}

/// The package keeps the parent and the place that a row had when it was read. It changes each one when its setter
/// gets another value, and to what the row was saved with then: neither save() nor refresh() change them.
pub fn placed(value: &Value, model: &mut Model) {
    let Some((parent, position)) = tree(&model.class) else { return };
    let Some(before) = self::model(value) else { return };
    let id = id_of(value);
    for column in [parent, position] {
        let (old, new) = (held(&before.original, column), held(&model.original, column));
        if old != new {
            memory(|memory| {
                let kept = if memory.created.contains(&id) { Null } else { old };
                memory.previous.entry((id, column)).or_insert(kept);
            });
        } else if held(&before.attributes, column) != held(&model.attributes, column) {
            memory(|memory| memory.previous.insert((id, column), old));
            if let Some((_, set)) = model.attributes.iter_mut().find(|(name, set)| before.exists && name == position && column == position && matches!(set, Null | Int(..0))) {
                *set = Int(0);
            }
        }
    }
    place(model);
}

/// The package forgets both in the object that creates a row.
fn forget_place(id: u64, class: &str) {
    if let Some((parent, position)) = tree(class) {
        memory(|memory| memory.previous.extend([((id, parent), Null), ((id, position), Null)]));
    }
}

/// `previousInTree('position')`: what the package has there for the object.
fn previous(target: &Value, found: &Model, column: &str) -> Value {
    let id = id_of(target);
    let kept = memory(|memory| memory.previous.iter().find(|((of, name), _)| *of == id && *name == column).map(|(_, value)| value.clone()));
    kept.unwrap_or_else(|| if memory(|memory| memory.created.contains(&id)) { Null } else { held(&found.original, column) })
}

/// The row as it was written, with the parent and the place that the object has: another row that moved may have
/// changed those of the table, which Eloquent doesn't read again.
pub fn keep_place(before: &Model, fresh: &mut [(String, Value)], is_written: impl Fn(&str) -> bool) {
    let Some((parent, position)) = tree(&before.class) else { return };
    for (name, value) in fresh.iter_mut().filter(|(name, _)| (name == parent || name == position) && !is_written(name)) {
        if let Some((_, own)) = before.attributes.iter().find(|(own, _)| own == name) {
            value.clone_from(own);
        }
    }
}

/// The end of save(): nothing is dirty.
pub fn synced(value: &Value) {
    if let Some(mut found) = model(value) {
        found.original.clone_from(&found.attributes);
        replace(value, found);
    }
}

/// The same for a row that the model of the application in Rust wrote: what differs is what changed.
pub fn changed(value: &Value, before: &Model) {
    let Some(found) = model(value) else { return };
    let id = id_of(value);
    if !before.exists {
        memory(|memory| memory.created.insert(id));
        forget_place(id, &found.class);
        return;
    }
    let old = |column: &str| before.original.iter().find(|(name, _)| name == column).cloned();
    let changes: Vec<(String, Value)> = found.attributes.iter().filter(|(column, value)| old(column).is_none_or(|(_, before)| before != *value)).cloned().collect();
    let previous = changes.iter().filter_map(|(column, _)| old(column)).collect();
    memory(|memory| memory.changes.insert(id, (changes, previous)));
}

thread_local! {
    /// The models that `Model::withoutTimestamps()` runs a function for now.
    static UNDATED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub fn undated<T>(class: &str, work: impl FnOnce() -> Result<T>) -> Result<T> {
    UNDATED.with_borrow_mut(|classes| classes.push(class.to_owned()));
    let done = work();
    UNDATED.with_borrow_mut(Vec::pop);
    done
}

/// Whether a write of the model touches its dates: not with `$model->timestamps = false`.
pub fn stamps(value: Option<&Value>) -> bool {
    let undated = |value: &Value| model(value).is_some_and(|found| UNDATED.with_borrow(|classes| classes.contains(&found.class)));
    value.is_none_or(|value| !undated(value) && memory(|memory| memory.properties.get(&(id_of(value), "timestamps".to_owned())) != Some(&Bool(false))))
}

/// A write without these events: increment() fires no saving.
pub fn without<T>(events: &[&'static str], work: impl FnOnce() -> Result<T>) -> Result<T> {
    let before = memory(|memory| {
        let before = memory.muted.len();
        memory.muted.extend(events);
        before
    });
    let done = work();
    memory(|memory| memory.muted.truncate(before));
    done
}

/// A write whose listeners before it ran already: those of the test, and with `true` those of the application.
pub fn told<T>(events: &[(&'static str, bool)], work: impl FnOnce() -> Result<T>) -> Result<T> {
    let before = memory(|memory| {
        let before = memory.told.len();
        memory.told.extend(events);
        before
    });
    let done = work();
    memory(|memory| memory.told.truncate(before));
    done
}

/// Whether a helper of the project is not to hear this event either.
pub fn is_muted(event: &str) -> bool {
    memory(|memory| memory.muted.iter().any(|muted| *muted == event))
}

/// The models that a query of a step read.
pub fn retrieved(values: Vec<Value>) -> Result<Vec<Value>> {
    let Some(first) = values.first().and_then(model) else { return Ok(values) };
    let info = info(&first.class)?;
    if info.events.iter().any(|(event, _)| *event == "retrieved") || of_test_any(info, &["retrieved"]) {
        for value in &values {
            fire(info, "retrieved", value, true)?;
        }
    }
    Ok(values)
}

// --- What the test asks of the events --------------------------------------------------------

/// A listener that the test adds is not one of the application in Rust, whose own reads and writes it means to
/// hear. So a step that enters the application needs PHP while there is one, but for those that the queries of the
/// application tell: see `reads()` and `writes()`.
pub fn unheard() -> Result<()> {
    super::doubles::unbound()?;
    STATE.with_borrow_mut(|state| {
        state.ran = true;
        // Each request and each job of laravel-rust begins with an empty context.
        if state.context.iter().all(Vec::is_empty) { Ok(()) } else { Err("needs PHP (what the test keeps in Context, which the application in Rust doesn't see)") }
    })?;
    if memory(|memory| memory.kept) {
        skip("Event::fake(): the listeners of the application in Rust hear its events".into());
    }
    heard_events().iter().try_for_each(|(class, event)| hook(class, event))
}

/// The class and the event of each listener that the test added.
fn heard_events() -> Vec<(String, String)> {
    memory(|memory| memory.heard.iter().map(|(class, event, _)| (class.clone(), event.clone())).collect())
}

/// Lets the listeners of an event hear the queries of the application.
fn hook(class: &str, event: &str) -> Result<()> {
    #[cfg(all(rust_data, not(php_application)))]
    match event {
        "retrieved" => return reads(class),
        event if WRITES.contains(&event) => return writes(class),
        _ => {}
    }
    Err(untold(class, event).into())
}

fn untold(class: &str, event: &str) -> String {
    format!("needs PHP (the application in Rust doesn't call the listener that the test gives to {}::{event}())", short(class))
}

/// A step calls a service of the application itself: the listeners of the test hear what it writes too. One that can't
/// is only told when the case fails, as many services write none of what the test listens to.
#[cfg(all(rust_data, not(php_application)))]
pub fn heard_by_service() {
    for (class, event) in heard_events() {
        if let Err(why) = hook(&class, &event) {
            skip(why.to_string().trim_start_matches("needs PHP (").trim_end_matches(')').to_owned());
        }
    }
}

/// The rows that a query of the application read.
#[cfg(all(rust_data, not(php_application)))]
enum Rows {
    Of(Vec<String>),
    /// The only one that the table had.
    Only,
    /// Without their keys: what the query read of each one, which is all that a listener can look at.
    Some(Vec<Vec<(String, Value)>>),
}

/// The classes that the application read since their listeners ran, and the reason why one can't.
#[cfg(all(rust_data, not(php_application)))]
#[derive(Default)]
struct Reads {
    classes: Vec<(String, Rows)>,
    untold: Option<String>,
}

#[cfg(all(rust_data, not(php_application)))]
type Read = std::sync::Arc<std::sync::Mutex<Reads>>;

#[cfg(all(rust_data, not(php_application)))]
fn known(read: &Read) -> std::sync::MutexGuard<'_, Reads> {
    locked(read)
}

/// The listeners that the test gives to the reads of a model hear those of the application in Rust: they run once
/// the query that reads the row is done, as those of Eloquent do. laravel-rust tells the SQL of a query and
/// not its rows, which the relay sees when the query reads the key of the model; the table has to have a single row for
/// another query.
#[cfg(all(rust_data, not(php_application)))]
fn reads(class: &str) -> Result<()> {
    let info = info(class)?;
    if memory(|memory| memory.reads.iter().any(|(listened, _)| listened == class)) {
        return Ok(());
    }
    let connection = laravel::db::default_connection().map_err(|error| error.to_string())?;
    let is_alone = wait(laravel::db::table(info.table).count()).map_err(|error| error.to_string())? == 1;
    let process = steps::server_process();
    if let Some(process) = process {
        super::relay::wire::watch(process);
    }
    let key = key_name(info)?;
    let read = Read::default();
    memory(|memory| memory.reads.push((class.to_owned(), read.clone())));
    let (listened, home) = (class.to_owned(), super::asks::Home::here());
    connection.listen(move |query| {
        if steps::own_query(query.location) || !reads_rows(&query.sql, info.table) {
            return;
        }
        use super::relay::wire;
        let keys = process.and_then(|process| {
            wire::column_read(process, &query.sql, key).or_else(|| {
                let key = wire::given_to(process, &query.sql, wire::keyed_by(&query.sql, info.table, key)?)??;
                Some(vec![key; wire::rows_read(process, &query.sql)?])
            })
        });
        let rows = match (keys, process.and_then(|process| wire::rows_shown(process, &query.sql))) {
            (Some(keys), _) => Rows::Of(keys),
            (None, _) if is_alone => Rows::Only,
            (None, Some(rows)) => Rows::Some(rows.into_iter().map(columns_read).collect()),
            (None, None) => {
                known(&read).untold.get_or_insert(format!("{}: laravel-rust doesn't tell which rows of {} it read", untold(&listened, "retrieved"), info.table));
                return;
            }
        };
        // Now, as Eloquent does: what they write is no part of a transaction that the application begins later.
        known(&read).classes.push((listened.clone(), rows));
        let asking = read.clone();
        let work = move || super::data::objects::aside(|| Ok::<(), String>(tell(&asking)));
        if let Err(why) = home.run("retrieved()", work) {
            known(&read).untold.get_or_insert(why);
        }
    });
    Ok(())
}

#[cfg(all(rust_data, not(php_application)))]
const WRITES: &[&str] = &["creating", "created", "updating", "updated", "saving", "saved", "deleting", "deleted"];

/// The keys that the table had before an insert of the application, its rows before an update or a delete, and what a
/// listener after it threw.
#[cfg(all(rust_data, not(php_application)))]
#[derive(Default)]
struct Written {
    keys: Option<Vec<Value>>,
    rows: Option<Vec<Value>>,
    threw: Option<laravel::Error>,
    /// How many inserts of the application there were.
    inserts: usize,
    /// How many updates that a listener looks at.
    updates: usize,
    /// The place of the update that runs now, when its row is to be learnt.
    learns: Option<usize>,
}

/// An update that a listener looks at: its class, its place among those of the class, and
/// the row that it left, by its place among the keys. None: it failed or changed no row.
#[cfg(all(rust_data, not(php_application)))]
#[derive(Clone)]
struct Learnt {
    class: &'static str,
    place: usize,
    row: Option<(usize, Vec<(String, Value)>)>,
}

/// An insert whose listener threw after it, which laravel-rust can't fail: its class, its place among those of the
/// class, the row that it left and whether the listener is one of before the write.
#[cfg(all(rust_data, not(php_application)))]
#[derive(Clone)]
struct Late {
    class: &'static str,
    place: usize,
    row: Model,
    is_before: bool,
    /// What it threw.
    why: String,
}

#[cfg(all(rust_data, not(php_application)))]
thread_local! {
    /// The insert that threw late in this run of the case.
    static LATE: RefCell<Option<Late>> = const { RefCell::new(None) };
    /// That of the run before, whose listener now runs before the insert.
    static AHEAD: RefCell<Option<Late>> = const { RefCell::new(None) };
    /// The updates of this run whose listeners did not run, for lack of the row.
    static LEARNT: RefCell<Vec<Learnt>> = const { RefCell::new(Vec::new()) };
    /// Those of the run before, whose listeners now run before each update.
    static KNOWN: RefCell<Option<Vec<Learnt>>> = const { RefCell::new(None) };
}

/// A case begins.
pub fn none_late() {
    #[cfg(all(rust_data, not(php_application)))]
    {
        LATE.take();
        AHEAD.take();
        LEARNT.take();
        KNOWN.take();
    }
}

/// The case begins again, maybe in another application.
pub fn learns_again() {
    #[cfg(all(rust_data, not(php_application)))]
    LEARNT.take();
}

/// Whether a listener of the test didn't run before its update, since nothing told the row that it writes. The case runs
/// again, whatever came of it, with the rows that the updates left.
pub fn has_learnt() -> bool {
    #[cfg(all(rust_data, not(php_application)))]
    {
        let learnt = LEARNT.take();
        if learnt.is_empty() || KNOWN.with_borrow(Option::is_some) {
            return false;
        }
        KNOWN.set(Some(learnt));
        true
    }
    #[cfg(not(all(rust_data, not(php_application))))]
    false
}

/// Whether a case that failed has to run again: an insert was the last query of its transaction, so what its listener
/// threw failed another query, or none. The listener then runs before that insert, with the row that it left.
pub fn runs_ahead() -> bool {
    #[cfg(all(rust_data, not(php_application)))]
    {
        let late = LATE.take();
        if late.is_none() || AHEAD.with_borrow(Option::is_some) {
            return false;
        }
        AHEAD.set(late);
        true
    }
    #[cfg(not(all(rust_data, not(php_application))))]
    false
}

#[cfg(all(rust_data, not(php_application)))]
type Write = std::sync::Arc<std::sync::Mutex<Written>>;

#[cfg(all(rust_data, not(php_application)))]
fn noted(write: &Write) -> std::sync::MutexGuard<'_, Written> {
    locked(&write)
}

/// The listeners that the test gives to the writes of a model hear those of the application in Rust: `creating` and
/// `updating` right before the query, which what they throw stops, and `created` and `updated` right after it.
/// laravel-rust tells the SQL of a query and not its values: a listener that looks at the model of an insert runs right
/// after it, with the row that it left, and one of before an update that looks at a value of it needs PHP.
#[cfg(all(rust_data, not(php_application)))]
fn writes(class: &str) -> Result<()> {
    let info = info(class)?;
    if memory(|memory| memory.writes.iter().any(|(listened, _)| listened == class)) {
        return Ok(());
    }
    let write = Write::default();
    memory(|memory| memory.writes.push((class.to_owned(), write.clone())));
    let connection = laravel::db::default_connection().map_err(|error| error.to_string())?;
    let home = super::asks::Home::here();
    let (note, asked) = (write.clone(), home.clone());
    connection.before_executing(move |query| {
        if steps::own_query(query.location) {
            return Ok(());
        }
        if let Some(error) = noted(&note).threw.take() {
            return Err(error);
        }
        let Some(wrote) = writes_model(&query.sql, info) else { return Ok(()) };
        let note = note.clone();
        on_case(&asked, move || about_to_write(info, &wrote, &note))
    });
    connection.listen(move |query| {
        if steps::own_query(query.location) {
            return;
        }
        let Some(wrote) = writes_model(&query.sql, info) else { return };
        let (keys, rows, learns) = {
            let mut noted = noted(&write);
            (noted.keys.take(), noted.rows.take(), noted.learns.take())
        };
        let done: Box<dyn FnOnce() -> Result<()> + Send> = match (wrote, keys, rows) {
            (Wrote::Insert, Some(before), _) => {
                let place = noted(&write).inserts;
                Box::new(move || inserted(info, &before, place))
            }
            (Wrote::Update(_), _, Some(before)) if learns.is_some() => {
                Box::new(move || learnt(info, &before, learns.unwrap_or_default()))
            }
            (Wrote::Update(_), _, Some(before)) => Box::new(move || updated(info, &before)),
            (Wrote::Delete, _, Some(before)) => Box::new(move || deleted(info, &before)),
            _ => return,
        };
        if let Err(error) = on_case(&home, done) {
            noted(&write).threw.get_or_insert(error);
        }
    });
    Ok(())
}

/// Runs a listener on the thread of the case, whichever one the application asks from.
#[cfg(all(rust_data, not(php_application)))]
fn on_case(home: &super::asks::Home, work: impl FnOnce() -> Result<()> + Send + 'static) -> laravel::Result<()> {
    home.run("a listener of a model", move || Ok(super::doubles::for_application(work))).unwrap_or_else(|why| {
        home.fail(&why);
        Err(laravel::Error::msg(why))
    })
}

/// `app()->afterResolving(StoreRequest::class, fn)`: Laravel resolves a form request once it is valid, and the
/// application in Rust makes none. What it does then is what no validation does: it locks or writes in a transaction. The function runs
/// right before that, in each request whose route has the class, so what it leaves is there after the validation as in PHP.
#[cfg(all(rust_data, not(php_application)))]
pub fn after_resolving(class: &str, function: &Value) -> Result<()> {
    if !class.ends_with("Request") {
        return Err(format!("needs PHP (app()->afterResolving() of {}, which is no form request)", short(class)).into());
    }
    if looks_at_its_model(function) {
        return Err(format!("needs PHP (app()->afterResolving() that reads the {})", short(class)).into());
    }
    let class = class.trim_start_matches('\\').to_owned();
    if !crate::app_facts::PATHS.iter().any(|(_, _, forms)| forms.contains(&class.as_str())) {
        return Err(format!("needs PHP (app()->afterResolving() of {}, which no route has)", short(&class)).into());
    }
    let (function, home) = (function.clone(), super::asks::Home::here());
    let (serving, place) = STATE.with_borrow_mut(|state| {
        state.after_resolving.push(class.clone());
        (state.serving.clone(), state.after_resolving.len() - 1)
    });
    let connection = laravel::db::default_connection().map_err(|error| error.to_string())?;
    // What comes before may write too, as whoever signs in does, but outside of the transaction of the action.
    let open = super::facades::transaction_counter();
    connection.before_executing(move |query| {
        if steps::own_query(query.location) || open() == 0 || !locks_or_writes(&query.sql) || !Served::takes(&serving, &class, place) {
            return Ok(());
        }
        let function = function.clone();
        on_case(&home, move || invoke(&function, Vec::new()).map(|_| ()))
    });
    Ok(())
}

#[cfg(all(rust_data, not(php_application)))]
fn locks_or_writes(sql: &str) -> bool {
    let sql = sql.trim_start().to_ascii_lowercase();
    ["insert ", "update ", "delete "].iter().any(|word| sql.starts_with(word)) || sql.contains("pg_advisory") || sql.contains(" for update") || sql.contains(" for no key update")
}

/// The request that the application answers now, for the functions of `afterResolving()`.
#[cfg(all(rust_data, not(php_application)))]
pub type Serving = std::sync::Arc<std::sync::Mutex<Option<Served>>>;

/// The form requests of its route, and which functions ran, by their place among those of the case.
#[cfg(all(rust_data, not(php_application)))]
pub struct Served {
    forms: &'static [&'static str],
    ran: Vec<usize>,
}

/// Until it is dropped, the application answers a request: then it goes on with the one before, if that one's function
/// made this one.
#[cfg(all(rust_data, not(php_application)))]
pub struct InServing(Serving, Option<Served>);

#[cfg(all(rust_data, not(php_application)))]
impl Served {
    pub fn begin(method: &str, uri: &str) -> Result<InServing> {
        let (serving, is_asked) = STATE.with_borrow(|state| (state.serving.clone(), !state.after_resolving.is_empty()));
        let forms = if is_asked {
            super::routes::forms(method, uri).ok_or_else(|| format!("needs PHP (app()->afterResolving(), for {method} {}, whose route can't be told)", super::routes::path_of(uri)))?
        } else {
            &[]
        };
        let before = locked(&serving).replace(Self { forms, ran: Vec::new() });
        Ok(InServing(serving, before))
    }

    /// Whether a function has to run now: once for each request of its class.
    fn takes(serving: &Serving, class: &str, place: usize) -> bool {
        let mut served = locked(serving);
        let Some(served) = served.as_mut().filter(|served| served.forms.contains(&class) && !served.ran.contains(&place)) else { return false };
        served.ran.push(place);
        true
    }
}

#[cfg(all(rust_data, not(php_application)))]
impl InServing {
    /// The answer came: each function of a class of the route had to run. That one didn't may be for a form that wasn't
    /// valid, which the status doesn't tell.
    pub fn end(self) -> Result<()> {
        let served = locked(&self.0);
        let Some(served) = served.as_ref() else { return Ok(()) };
        let waits = STATE.with_borrow(|state| {
            let mut asked = state.after_resolving.iter().enumerate();
            asked.find(|(place, class)| served.forms.contains(&class.as_str()) && !served.ran.contains(place)).map(|(_, class)| class.clone())
        });
        waits.map_or(Ok(()), |class| Err(format!("needs PHP (app()->afterResolving() of {}: the application in Rust locked and wrote nothing)", short(&class)).into()))
    }
}

#[cfg(all(rust_data, not(php_application)))]
impl Drop for InServing {
    fn drop(&mut self) {
        *locked(&self.0) = self.1.take();
    }
}

/// A query that writes one model, as laravel-rust makes it.
#[cfg(all(rust_data, not(php_application)))]
#[derive(Clone, Debug, PartialEq)]
enum Wrote {
    Insert,
    /// The columns that it sets.
    Update(Vec<String>),
    Delete,
}

/// Eloquent fires nothing for a write through a query, whose SQL has another form: an insert that doesn't give its
/// row back, or an update with other conditions than the key.
#[cfg(all(rust_data, not(php_application)))]
fn writes_model(sql: &str, info: &ModelInfo) -> Option<Wrote> {
    let sql = super::relay::wire::plain_sql(sql);
    if let Some(rest) = sql.strip_prefix("insert into ") {
        // The helper `Attachment::written_by_hand` says that the application writes in SQL the insert that PHP makes with
        // the model, so without asking for the row.
        let gives = rest.contains(" returning ") || helper(&format!("{}::written_by_hand", short(info.class))).is_some();
        return (rest.split([' ', '(']).next() == Some(info.table) && gives && !rest.contains(" on conflict ")).then_some(Wrote::Insert);
    }
    let (columns, condition) = match sql.strip_prefix(&format!("delete from {} where ", info.table)) {
        Some(condition) => (None, condition),
        None => sql.strip_prefix(&format!("update {} set ", info.table))?.rsplit_once(" where ").map(|(columns, condition)| (Some(columns), condition))?,
    };
    let key = key_name(info).ok()?;
    let condition = condition.strip_prefix(&format!("{}.", info.table)).unwrap_or(condition);
    let value = condition.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim_start();
    let value = match (value.split_once(" and "), columns) {
        // Eloquent only writes a model that changed, which SQL written by hand asks of the row: `and (name != $5 or …)`.
        (Some((value, changed)), Some(columns)) if super::relay::wire::only_if_changed(changed, columns) => value,
        _ => value,
    };
    // `cast($1 as uuid)`, which SQL written by hand gives a key that is text in Rust.
    let value = value.strip_prefix("cast(").and_then(|cast| cast.strip_suffix(')')?.split_once(" as ")).map_or(value, |(value, _)| value);
    let number = value.strip_prefix('$')?;
    if number.is_empty() || !number.chars().all(|letter| letter.is_ascii_digit()) {
        return None;
    }
    let Some(columns) = columns else { return Some(Wrote::Delete) };
    // Each `column = value`: a comma inside of a value is not followed by a name and its `=`.
    Some(Wrote::Update(columns.split(", ").filter_map(|set| set.split_once(" = ").map(|(column, _)| column.to_owned())).collect()))
}

#[cfg(all(rust_data, not(php_application)))]
fn rows(info: &ModelInfo) -> Result<Vec<Value>> {
    let found = without(&["retrieved"], || php(&format!("\\{}::query()->withoutGlobalScopes()->get()", info.class), Vec::new()))?;
    Ok(array_items(found).into_iter().map(|(_, row)| row).collect())
}

/// The events of a write before it and after it, in the order of Eloquent.
#[cfg(all(rust_data, not(php_application)))]
fn events_of(wrote: &Wrote) -> (&'static [&'static str], &'static [&'static str]) {
    match wrote {
        Wrote::Insert => (&["saving", "creating"], &["created", "saved"]),
        Wrote::Update(_) => (&["saving", "updating"], &["updated", "saved"]),
        Wrote::Delete => (&["deleting"], &["deleted"]),
    }
}

#[cfg(all(rust_data, not(php_application)))]
fn listeners(info: &ModelInfo, events: &[&str]) -> Vec<Value> {
    if quiet() { Vec::new() } else { events.iter().flat_map(|event| of_test(info.class, event)).collect() }
}

#[cfg(all(rust_data, not(php_application)))]
fn about_to_write(info: &ModelInfo, wrote: &Wrote, note: &Write) -> Result<()> {
    let (before, after) = events_of(wrote);
    // One of after the write that only throws undoes the write, which it can do here: the query fails with its error.
    let (throws, later): (Vec<Value>, Vec<Value>) = listeners(info, after).into_iter().partition(only_throws);
    let (looks, plain): (Vec<Value>, Vec<Value>) = listeners(info, before).into_iter().partition(looks_at_its_model);
    let mut value = Null;
    // The last event of before the write, which names them all.
    let first = before[before.len() - 1];
    if *wrote != Wrote::Insert {
        let columns: &[String] = if let Wrote::Update(columns) = wrote { columns } else { &[] };
        if !later.is_empty() {
            noted(note).rows = Some(rows(info)?);
        }
        if !looks.is_empty() {
            let rows = sorted(rows(info)?)?;
            if let Wrote::Update(_) = wrote {
                let place = {
                    let mut noted = noted(note);
                    noted.updates += 1;
                    noted.updates
                };
                let Some(known) = KNOWN.with_borrow(Clone::clone) else {
                    // Noted now, since the update may fail.
                    LEARNT.with_borrow_mut(|learnt| learnt.push(Learnt { class: info.class, place, row: None }));
                    let mut noted = noted(note);
                    (noted.rows, noted.learns) = (Some(rows), Some(place));
                    return Ok(());
                };
                let left = known.into_iter().find(|known| known.class == info.class && known.place == place).and_then(|known| known.row);
                if let Some((row, left)) = left.and_then(|(at, left)| Some((rows.get(at)?, left))) {
                    let mut found = model(row).ok_or("expected a model")?;
                    for (column, value) in left.into_iter().filter(|(column, _)| columns.contains(column)) {
                        put(&mut found.attributes, &column, value);
                    }
                    replace(row, found);
                    for function in listeners(info, before).into_iter().chain(throws) {
                        let was = model(row);
                        if invoke(&function, vec![row.clone()])? == Bool(false) {
                            return Err(format!("{}: it stops the write without an error", untold(info.class, first)).into());
                        }
                        unkept(info, first, was, row)?;
                    }
                    return Ok(());
                }
            }
            let [row] = rows.as_slice() else { return Err(format!("{}: laravel-rust doesn't tell which row of {} it writes", untold(info.class, first), info.table).into()) };
            let mut found = model(row).ok_or("expected a model")?;
            for column in columns.iter().filter(|column| *column != "updated_at") {
                put(&mut found.attributes, column, object("a value that laravel-rust doesn't tell", Vec::new()));
            }
            replace(row, found);
            value = row.clone();
        }
    } else if !looks.is_empty() || !later.is_empty() {
        let keys = rows(info)?.iter().map(key).collect::<Result<_>>()?;
        noted(note).keys = Some(keys);
    }
    let now = if *wrote == Wrote::Insert { plain } else { listeners(info, before) };
    for function in now.into_iter().chain(throws) {
        let was = model(&value).filter(|_| *wrote != Wrote::Delete);
        if invoke(&function, vec![value.clone()])? == Bool(false) {
            return Err(format!("{}: it stops the write without an error", untold(info.class, first)).into());
        }
        unkept(info, first, was, &value)?;
    }
    if *wrote != Wrote::Insert {
        return Ok(());
    }
    let place = {
        let mut noted = noted(note);
        noted.inserts += 1;
        noted.inserts
    };
    let Some(late) = AHEAD.with_borrow(Clone::clone).filter(|late| late.class == info.class && late.place == place) else { return Ok(()) };
    let row = super::remember(late.row);
    let after = if late.is_before { Vec::new() } else { listeners(info, after) };
    for function in listeners(info, before).into_iter().filter(looks_at_its_model).chain(after.into_iter().filter(|function| !only_throws(function))) {
        invoke(&function, vec![row.clone()])?;
    }
    Err(format!("{}, which threw only the first time: {}", untold(info.class, first), late.why).into())
}

/// The listener of an event ran after the application had written or read the row: what it changed of the model, Laravel
/// would have gone on with.
#[cfg(all(rust_data, not(php_application)))]
fn unkept(info: &ModelInfo, event: &str, before: Option<Model>, row: &Value) -> Result<()> {
    let (Some(before), Some(now)) = (before, model(row)) else { return Ok(()) };
    let lost = before.attributes.iter().any(|(name, _)| !now.attributes.iter().any(|(known, _)| known == name));
    if lost || !dirty(&Model { original: before.attributes, ..now })?.is_empty() {
        return Err(format!("needs PHP (the listener that the test gives to {}::{event}() changes the model, which the application in Rust doesn't see)", short(info.class)).into());
    }
    Ok(())
}

/// The rows in the order of their keys, which is the same each time that the case runs.
#[cfg(all(rust_data, not(php_application)))]
fn sorted(rows: Vec<Value>) -> Result<Vec<Value>> {
    let mut keyed = rows.into_iter().map(|row| Ok((key(&row)?, row))).collect::<Result<Vec<_>>>()?;
    keyed.sort_by(|(one, _), (other, _)| match (one, other) {
        (Int(one), Int(other)) => one.cmp(other),
        (Text(one), Text(other)) => one.cmp(other),
        _ => std::cmp::Ordering::Equal,
    });
    Ok(keyed.into_iter().map(|(_, row)| row).collect())
}

/// The row that an update left, for the listeners that look at it when the case runs again.
#[cfg(all(rust_data, not(php_application)))]
fn learnt(info: &ModelInfo, had: &[Value], place: usize) -> Result<()> {
    let mut changed = Vec::new();
    for (at, (old, now)) in had.iter().zip(sorted(rows(info)?)?).enumerate() {
        let (old, now) = (model(old).ok_or("expected a model")?, model(&now).ok_or("expected a model")?);
        if old.attributes != now.attributes {
            changed.push((at, now.attributes));
        }
    }
    let row = if changed.len() == 1 { changed.pop() } else { None };
    LEARNT.with_borrow_mut(|learnt| {
        if let Some(noted) = learnt.iter_mut().find(|noted| noted.class == info.class && noted.place == place) {
            noted.row = row;
        }
    });
    Ok(())
}

/// The listeners of after an update that look at its row, the one that is not as it was. An update that changed nothing
/// fires no event, as Eloquent makes none.
#[cfg(all(rust_data, not(php_application)))]
fn updated(info: &ModelInfo, had: &[Value]) -> Result<()> {
    let (_, after) = events_of(&Wrote::Update(Vec::new()));
    for row in rows(info)? {
        let now = model(&row).ok_or("expected a model")?;
        let key = key(&row)?;
        let mut before = None;
        for old in had {
            if self::key(old)? == key {
                before = model(old);
            }
        }
        let Some(before) = before.filter(|before| before.attributes != now.attributes) else { continue };
        changed(&row, &before);
        for function in listeners(info, after).into_iter().filter(|function| !only_throws(function)) {
            invoke(&function, vec![row.clone()])?;
        }
    }
    Ok(())
}

/// The listeners of after a delete, with the model that the row was.
#[cfg(all(rust_data, not(php_application)))]
fn deleted(info: &ModelInfo, had: &[Value]) -> Result<()> {
    let left = rows(info)?.iter().map(key).collect::<Result<Vec<_>>>()?;
    let (_, after) = events_of(&Wrote::Delete);
    for row in had {
        if left.contains(&key(row)?) {
            continue;
        }
        let mut gone = model(row).ok_or("expected a model")?;
        gone.exists = false;
        replace(row, gone);
        for function in listeners(info, after).into_iter().filter(|function| !only_throws(function)) {
            invoke(&function, vec![row.clone()])?;
        }
    }
    Ok(())
}

/// The row that the application inserted, the one that was not there before, for the listeners that look at it. One of
/// before the write that throws leaves no row, as PHP would have written none.
#[cfg(all(rust_data, not(php_application)))]
fn inserted(info: &ModelInfo, had: &[Value], place: usize) -> Result<()> {
    let (before, after) = events_of(&Wrote::Insert);
    for row in rows(info)? {
        if had.contains(&key(&row)?) {
            continue;
        }
        memory(|memory| memory.created.insert(id_of(&row)));
        for function in listeners(info, before).into_iter().filter(looks_at_its_model) {
            let made = model(&row).ok_or("expected a model")?;
            let left = catching(|| invoke(&function, vec![row.clone()]));
            let kept = unkept(info, before[before.len() - 1], Some(made.clone()), &row);
            if let Err(error) = &left {
                LATE.set(Some(Late { class: info.class, place, row: Model { exists: false, original: Vec::new(), ..made }, is_before: true, why: error.to_string() }));
            }
            if kept.is_err() || !matches!(left, Ok(ref answer) if *answer != Bool(false)) {
                without(&["deleting", "deleted"], || php(&format!("\\{}::query()->withoutGlobalScopes()->whereKey($key)->toBase()->delete()", info.class), vec![key(&row)?]))?;
                left?;
                kept?;
                return Err(untold(info.class, before[before.len() - 1]).into());
            }
        }
        for function in listeners(info, after).into_iter().filter(|function| !only_throws(function)) {
            let made = model(&row).ok_or("expected a model")?;
            if let Err(error) = catching(|| invoke(&function, vec![row.clone()])) {
                // Outside of a transaction the row stays.
                if super::facades::open_transactions() > 0 {
                    LATE.set(Some(Late { class: info.class, place, row: made, is_before: false, why: error.to_string() }));
                }
                return Err(error);
            }
        }
    }
    Ok(())
}

/// Runs the listeners of what the application read. What stops one is told when the step ends: the application would
/// answer for it.
#[cfg(all(rust_data, not(php_application)))]
fn tell(read: &Read) {
    let classes = std::mem::take(&mut known(read).classes);
    for (class, rows) in classes {
        let told = info(&class).and_then(|info| {
            let keys = match rows {
                Rows::Of(keys) => Some(keys),
                Rows::Only => None,
                Rows::Some(rows) => {
                    let functions = listeners(info, &["retrieved"]);
                    for (function, row) in rows.into_iter().flat_map(|row| functions.iter().map(move |function| (function, row.clone()))) {
                        if !looks_at_its_model(function) {
                            invoke(function, vec![Null])?;
                            continue;
                        }
                        let model = super::remember(Model { class: class.clone(), original: row.clone(), attributes: row, exists: true });
                        OF_A_ROW.set(Some(model.clone()));
                        let was = super::model(&model);
                        let told = invoke(function, vec![model.clone()]);
                        OF_A_ROW.set(None);
                        told?;
                        unkept(info, "retrieved", was, &model)?;
                    }
                    return Ok(());
                }
            };
            let wanted = keys.as_ref().map_or(String::new(), |_| "->whereKey($keys)".to_owned());
            let given = keys.iter().map(|keys| super::answers::list_of(keys.iter().map(|key| text(key)))).collect();
            let rows = without(&["retrieved"], || php(&format!("\\{class}::query()->withoutGlobalScopes(){wanted}->get()"), given))?;
            let rows: Vec<Value> = array_items(rows).into_iter().map(|(_, row)| row).collect();
            // Each time that the query gave the row, in its order.
            let Some(keys) = keys else {
                for row in rows {
                    let was = model(&row);
                    fire(info, "retrieved", &row, false)?;
                    unkept(info, "retrieved", was, &row)?;
                }
                return Ok(());
            };
            for wanted in keys {
                for row in &rows {
                    if string(&key(row)?)? == wanted {
                        let was = model(row);
                        fire(info, "retrieved", row, false)?;
                        unkept(info, "retrieved", was, row)?;
                    }
                }
            }
            Ok(())
        });
        if let Err(error) = told {
            known(read).untold.get_or_insert(error.to_string());
        }
    }
}

/// The application answered: the listeners of its last reads.
pub fn heard() -> Result<()> {
    #[cfg(all(rust_data, not(php_application)))]
    for (_, read) in memory(|memory| memory.reads.clone()) {
        tell(&read);
        if let Some(reason) = known(&read).untold.take() {
            return Err(reason.into());
        }
    }
    // laravel-rust can't fail a query that ran: the next one fails for what a listener threw, and there was none.
    #[cfg(all(rust_data, not(php_application)))]
    for (class, write) in memory(|memory| memory.writes.clone()) {
        if let Some(error) = noted(&write).threw.take() {
            return Err(format!("{}, which threw {error} after the last query", untold(&class, "created")).into());
        }
    }
    Ok(())
}

/// The columns of a row that the relay saw, with the values of a model.
#[cfg(all(rust_data, not(php_application)))]
fn columns_read(row: Vec<(String, &'static str, Option<String>)>) -> Vec<(String, Value)> {
    row.into_iter()
        .map(|(column, kind, value)| {
            let value = match (kind, value) {
                (_, None) => Null,
                ("b", Some(value)) => Bool(value == "true" || value == "t"),
                ("i", Some(value)) => value.parse().map_or_else(|_| text(&value), Int),
                (_, Some(value)) => text(&value),
            };
            (column, value)
        })
        .collect()
}

#[cfg(rust_data)]
thread_local! {
    /// The model that a listener has with only what its query read, while the listener runs.
    static OF_A_ROW: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

/// Whether the query that a model comes from read this column: Eloquent reads them all, and the application in Rust only
/// those that it needs.
pub fn has_read(model: &Value, column: &str) -> Result<()> {
    #[cfg(rust_data)]
    if OF_A_ROW.with_borrow(|of| of.as_ref() == Some(model)) {
        return Err(format!("needs PHP (->{column} of a row that the application in Rust read without it)").into());
    }
    let _ = (model, column);
    Ok(())
}

/// Whether the body of a listener has the model that it gets.
#[cfg(all(rust_data, not(php_application)))]
fn looks_at_its_model(function: &Value) -> bool {
    let Some(closure) = super::data::closure_of(function) else { return true };
    let Some(param) = closure.params.first() else { return false };
    let mut names = Vec::new();
    collect_variables(&closure.body, &mut names);
    names.contains(&param.name)
}

#[cfg(all(rust_data, not(php_application)))]
fn only_throws(function: &Value) -> bool {
    fn throws(body: &Expr) -> bool {
        match body {
            Expr::Call(name, _) => name == "__throw",
            Expr::Block(statements) => matches!(statements.first(), Some(Stmt::Expr(first) | Stmt::Return(Some(first))) if throws(first)),
            Expr::Keeping(_, body) => throws(body),
            _ => false,
        }
    }
    !looks_at_its_model(function) && super::data::closure_of(function).is_some_and(|closure| throws(&closure.body))
}

/// Whether the query reads rows of the table, and doesn't count them or only ask for one.
#[cfg(all(rust_data, not(php_application)))]
fn reads_rows(sql: &str, table: &str) -> bool {
    let sql = super::relay::wire::plain_sql(sql);
    let Some(columns) = sql.strip_prefix("select ") else { return false };
    let mut depth = 0;
    let from = columns.char_indices().find(|(at, letter)| {
        depth += i32::from(*letter == '(') - i32::from(*letter == ')');
        depth == 0 && columns[*at..].starts_with(" from ")
    });
    let Some((at, _)) = from else { return false };
    let (columns, rest) = (&columns[..at], &columns[at + " from ".len()..]);
    // `SELECT … FROM (SELECT … FROM table …) AS ranked WHERE …`: the rows of the inner query, those that are left.
    if let Some(inner) = rest.strip_prefix('(') {
        let mut depth = 1;
        let end = inner.char_indices().find(|(_, letter)| {
            depth += i32::from(*letter == '(') - i32::from(*letter == ')');
            depth == 0
        });
        let Some((end, _)) = end else { return false };
        let after = &inner[end + 1..];
        let gives_rows = !["count(", "sum(", "min(", "max(", "avg(", "exists("].iter().any(|function| columns.contains(function)) && ![" group by ", " join ", " union ", "select "].iter().any(|word| after.contains(word));
        return gives_rows && reads_rows(&inner[..end], table);
    }
    let one = columns.parse::<i64>().is_ok() || ["count(", "exists(", "exists (", "sum(", "min(", "max("].iter().any(|start| columns.starts_with(start));
    // What a group or an aggregate gives is no model.
    let mut depth = 0;
    let groups = rest.char_indices().any(|(at, letter)| {
        depth += i32::from(letter == '(') - i32::from(letter == ')');
        depth == 0 && rest[at..].starts_with(" group by ")
    });
    let adds = ["count(", "sum(", "min(", "max(", "avg("].iter().any(|function| columns.contains(function)) && !columns.contains("select ") && !columns.contains(" over ");
    !one && !groups && !adds && rest.split([' ', ',']).next() == Some(table)
}

/// `Event::fake()`: the steps dispatch no event but those of the models, which a fake of all of them keeps. What the
/// test asks of the fake afterwards needs PHP.
pub fn fake(name: &str, args: &[Value]) -> Result<Value> {
    let named: Vec<Value> = match args {
        [] | [Null] => Vec::new(),
        [Array(events)] => events.iter().map(|(_, event)| event.clone()).collect(),
        [event] => vec![event.clone()],
        _ => return Err(format!("Event::{name}() with these arguments").into()),
    };
    for event in &named {
        match event {
            Text(event) if !event.starts_with(b"eloquent.") && !event.contains(&b'*') => {}
            _ => return Err(format!("needs PHP (Event::{name}() of the events of the models)").into()),
        }
    }
    memory(|memory| {
        memory.kept = true;
        // Everything but these: also what the models say.
        memory.faked = memory.faked || name == "fakeExcept" || named.is_empty();
    });
    Ok(Null)
}

/// A listener that the test gives as `[$object, 'method']`, or as a class whose double it puts in the container, which the
/// dispatcher asks for at each event: `[Listener::class, 'method']`, `'Listener@method'` and `Listener::class`.
fn as_function(listener: &Value) -> Result<Option<Value>> {
    let is_name = |name: &str| !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
    let of_class = |class: &str, method: &str| -> Result<Option<Value>> {
        let class = class.trim_start_matches('\\');
        if !is_name(method) || !class.contains('\\') || !class.split('\\').all(is_name) {
            return Ok(None);
        }
        if super::doubles::resolved(class).is_none_or(|made| !super::doubles::is_double(&made)) {
            return Err(format!("needs PHP (the listener {}@{method} that the test gives, which is no double)", short(class)).into());
        }
        php(&format!("fn ($model) => app(\\{class}::class)->{method}($model)"), Vec::new()).map(Some)
    };
    match listener {
        Text(named) => {
            let named = String::from_utf8_lossy(named);
            let (class, method) = named.split_once('@').unwrap_or((&named, "handle"));
            of_class(class, method)
        }
        Array(parts) => match parts.as_slice() {
            [(_, Text(class)), (_, method @ Text(_))] => of_class(&String::from_utf8_lossy(class), &string(method)?),
            [(_, object @ Object(_)), (_, method @ Text(_))] if is_name(&string(method)?) => {
                super::doubles::listens(object)?;
                php(&format!("fn ($model) => $value0->{}($model)", string(method)?), vec![object.clone()]).map(Some)
            }
            _ => Ok(None),
        },
        _ => Ok(None),
    }
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    match (facade(class), name, args) {
        ("Event", "fake", [] | [Null]) => {
            memory(|memory| memory.faked = true);
            return Ok(None);
        }
        // The listener that has a model as its only argument, as Eloquent dispatches it.
        ("Event", "listen", [Text(event), function @ Callback(_)]) => {
            let event = String::from_utf8_lossy(event).into_owned();
            let Some((event, class)) = event.strip_prefix("eloquent.").and_then(|event| event.split_once(": ")) else { return Ok(None) };
            if class.contains('*') || info(class).is_err() {
                return Err(format!("needs PHP (Event::listen() of the event {event} of {class})").into());
            }
            return static_call(class, event, std::slice::from_ref(function));
        }
        ("Event", "listen", [event @ Text(named), listener]) if named.starts_with(b"eloquent.") && !matches!(listener, Callback(_)) => {
            return match as_function(listener)? {
                Some(function) => static_call(class, name, &[event.clone(), function]),
                None => Ok(None),
            };
        }
        ("DB", "afterCommit", [function @ Callback(_)]) => return after_commit(function.clone()).map(|()| Some(Null)),
        ("Event", "dispatch", [event]) if hears_nobody(event)? => return Ok(Some(Array(Vec::new()))),
        (_, "dispatch", args) if is_unheard(class)? => {
            super::language::new_of_test(class, args)?;
            return Ok(Some(Array(Vec::new())));
        }
        _ => {}
    }
    let owner = class.trim_start_matches('\\');
    // The project's own form of the method goes first.
    if let Some(source) = asked_source(owner, &format!("::{name}")).filter(|_| helper(&format!("{}::{name}", short(owner))).is_none()) {
        return listen(owner, source, args.to_vec()).map(Some);
    }
    if !OBSERVABLE.contains(&name) && !matches!(name, "flushEventListeners" | "boot") {
        return Ok(None);
    }
    let Ok(info) = info(class) else { return Ok(None) };
    if let [listener] = args {
        if let Some(function) = as_function(listener)?.filter(|_| OBSERVABLE.contains(&name)) {
            return static_call(class, name, &[function]);
        }
    }
    match args {
        [function @ Callback(_)] if OBSERVABLE.contains(&name) => {
            // The page has the models of another process.
            #[cfg(rust_data)]
            if cfg!(php_application) || crate::browser_data::PAGE {
                return Err(format!("needs PHP ({}::{name}(): the page is served by another process)", short(info.class)).into());
            }
            memory(|memory| memory.heard.push((info.class.to_owned(), name.to_owned(), function.clone())));
            // A helper of the project writes with the application too, and no request comes before it.
            #[cfg(all(rust_data, not(php_application)))]
            if WRITES.contains(&name) {
                writes(info.class)?;
            }
        }
        [] if name == "flushEventListeners" => memory(|memory| {
            memory.heard.retain(|(owner, ..)| owner != info.class);
            memory.flushed.insert(info.class.to_owned());
        }),
        [] if name == "boot" => memory(|memory| {
            memory.flushed.remove(info.class);
        }),
        _ => return Ok(None),
    }
    Ok(Some(Null))
}

// --- What a model says of its changes --------------------------------------------------------

/// The array of PHP that these names and values are.
pub fn columns(given: &[(String, Value)]) -> Value {
    Array(given.iter().map(|(column, value)| (text(column), value.clone())).collect())
}

/// Whether one of the columns is among the changes, or there is any: hasChanges().
fn has(changes: &[(String, Value)], args: &[Value]) -> Result<bool> {
    let wanted: Vec<Value> = match args {
        [Array(names)] => names.iter().map(|(_, name)| name.clone()).collect(),
        [Null] => Vec::new(),
        names => names.to_vec(),
    };
    if wanted.is_empty() {
        return Ok(!changes.is_empty());
    }
    let wanted = wanted.iter().map(string).collect::<Result<Vec<_>>>()?;
    Ok(changes.iter().any(|(column, _)| wanted.contains(column)))
}

/// While forceDelete() deletes the model: after its event `forceDeleting` and before `forceDeleted`, as in PHP.
pub struct Forcing(u64);

impl Forcing {
    pub fn of(value: &Value) -> Self {
        let id = id_of(value);
        memory(|memory| memory.forcing.insert(id));
        Self(id)
    }
}

impl Drop for Forcing {
    fn drop(&mut self) {
        memory(|memory| memory.forcing.remove(&self.0));
    }
}

fn original(info: &ModelInfo, found: &Model, column: &str) -> Result<Option<Value>> {
    #[cfg(rust_data)]
    if data::has_accessor(info, column) {
        return Err(format!("needs PHP (->getOriginal() of {column}, which has an accessor)").into());
    }
    found.original.iter().find(|(name, _)| name == column).map(|(_, value)| cast_get(info, column, value.clone(), &found.original)).transpose()
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some(found) = model(target) else { return Ok(None) };
    let info = info(&found.class)?;
    let id = id_of(target);
    let changes = || memory(|memory| memory.changes.get(&id).cloned()).unwrap_or_default();
    Ok(Some(match (name, args) {
        ("isForceDeleting", []) if info.scopes.iter().any(|scope| scope.ends_with("\\SoftDeletingScope")) => Bool(memory(|memory| memory.forcing.contains(&id))),
        ("isDirty", args) => Bool(has(&dirty(&found)?, args)?),
        ("isClean", args) => Bool(!has(&dirty(&found)?, args)?),
        ("getDirty", []) => columns(&dirty(&found)?),
        ("wasChanged", args) => Bool(has(&changes().0, args)?),
        ("getChanges", []) => columns(&changes().0),
        ("getPrevious", []) => columns(&changes().1),
        ("getOriginal", [] | [Null]) => {
            Array(found.original.iter().map(|(column, _)| Ok((text(column), original(info, &found, column)?.unwrap_or(Null)))).collect::<Result<_>>()?)
        }
        ("getOriginal", [column, rest @ ..]) if rest.len() <= 1 => {
            let column = string(column)?;
            let value = original(info, &found, &column)?.unwrap_or_else(|| rest.first().cloned().unwrap_or(Null));
            #[cfg(rust_data)]
            data::read_as(info, &column, &value);
            value
        }
        ("previousInTree", [column]) => previous(target, &found, &string(column)?),
        ("getAttributes", []) => columns(&found.attributes),
        ("getRawOriginal", [] | [Null]) => columns(&found.original),
        ("getRawOriginal", [column, rest @ ..]) if rest.len() <= 1 => {
            let column = string(column)?;
            let stored = found.original.iter().find(|(name, _)| *name == column).map(|(_, value)| value.clone());
            stored.unwrap_or_else(|| rest.first().cloned().unwrap_or(Null))
        }
        ("syncOriginalAttribute", [column]) => {
            let (column, mut found) = (string(column)?, found.clone());
            if let Some((_, value)) = found.attributes.iter().find(|(name, _)| *name == column).cloned() {
                put(&mut found.original, &column, value);
                replace(target, found);
            }
            target.clone()
        }
        // As the row has them, with no cast.
        ("setRawAttributes", [Array(columns), rest @ ..]) if rest.len() <= 1 => {
            let mut found = found;
            found.attributes = columns.iter().map(|(column, value)| Ok((string(column)?, value.clone()))).collect::<Result<_>>()?;
            if rest.first().is_some_and(Value::truthy) {
                found.original = found.attributes.clone();
            }
            replace(target, found);
            target.clone()
        }
        ("syncOriginal", []) => {
            synced(target);
            target.clone()
        }
        ("discardChanges", []) => {
            replace(target, Model { attributes: found.original.clone(), ..found.clone() });
            memory(|memory| memory.changes.remove(&id));
            target.clone()
        }
        ("setRelation", [relation, value]) => {
            relate(target, &string(relation)?, value.clone(), false);
            target.clone()
        }
        ("unsetRelation", [relation]) => {
            forget(target, &string(relation)?);
            target.clone()
        }
        ("unsetRelations", []) => {
            memory(|memory| {
                memory.relations.remove(&id);
                memory.loaded.retain(|(of, _)| *of != id);
            });
            target.clone()
        }
        ("relationLoaded", [relation]) => {
            let relation = string(relation)?;
            // The row that relates it comes with it, as a relation that is loaded.
            let has_pivot = STATE.with_borrow(|state| state.pivots.iter().any(|(model, accessor, _)| model == target && *accessor == relation));
            let loaded = has_pivot || memory(|memory| memory.loaded.contains(&(id, relation.clone())));
            if !loaded && is_eager(info, target, &relation) {
                return Err(unknown_eager(info, &relation));
            }
            Bool(loaded)
        }
        ("replicate", rest) if rest.len() <= 1 => {
            let mut left: Vec<String> = match rest.first() {
                Some(Array(names)) => names.iter().map(|(_, name)| string(name)).collect::<Result<_>>()?,
                _ => Vec::new(),
            };
            if let Some((made, _)) = info.replicated_without.iter().find(|(column, made)| *made && found.attributes.iter().any(|(known, _)| known == column)) {
                return Err(format!("needs PHP (->replicate() of {}, which makes its {made} by itself)", short(info.class)).into());
            }
            left.extend(info.replicated_without.iter().map(|(column, _)| (*column).to_owned()));
            let attributes = found.attributes.iter().filter(|(column, _)| !left.contains(column)).cloned().collect();
            let copy = remember(Model { class: found.class, attributes, exists: false, original: Vec::new() });
            let relations = memory(|memory| memory.relations.get(&id).cloned());
            memory(|memory| {
                if !memory.made.contains(&id) {
                    memory.made.remove(&id_of(&copy));
                }
            });
            for (relation, value) in relations.unwrap_or_default() {
                relate(&copy, &relation, value, is_collection(target, &relation));
            }
            fire(info, "replicating", &copy, true)?;
            copy
        }
        _ => return Ok(None),
    }))
}

/// `$model->load('issue')`, unsetRelation(): the next read asks the database again.
pub fn forget(target: &Value, relation: &str) {
    let id = id_of(target);
    memory(|memory| {
        if let Some(known) = memory.relations.get_mut(&id) {
            known.retain(|(name, _)| name != relation);
        }
        memory.loaded.remove(&(id, relation.to_owned()));
    });
}

/// refresh() reads the loaded relations again.
pub fn refreshed(target: &Value) {
    memory(|memory| memory.relations.remove(&id_of(target)));
}

pub fn load(target: &Value, relation: &str) {
    memory(|memory| memory.loaded.insert((id_of(target), relation.to_owned())));
}

/// Notes a model that no query gave.
pub fn made(target: &Value) {
    memory(|memory| memory.made.insert(id_of(target)));
}

/// Whether the query that gave the model may have loaded this relation, as its `$with` names it.
pub fn is_eager(info: &ModelInfo, target: &Value, relation: &str) -> bool {
    crate::factories::EAGER.contains(&(info.class, relation)) && !memory(|memory| memory.made.contains(&id_of(target)))
}

/// What only PHP knows: a query may load it or not, and the evaluator doesn't note which one gave the model.
pub fn unknown_eager(info: &ModelInfo, relation: &str) -> Box<dyn std::error::Error> {
    format!("needs PHP (whether {} has its relation {relation} loaded, which its $with names)", short(info.class)).into()
}

/// The relations that were read or loaded.
pub fn relations(target: &Value) -> Vec<String> {
    let id = id_of(target);
    let mut names: Vec<String> = memory(|memory| memory.loaded.iter().filter(|(model, _)| *model == id).map(|(_, name)| name.clone()).collect());
    names.sort();
    names
}

/// A relation with this value, without a query.
pub fn relate(target: &Value, relation: &str, value: Value, is_collection: bool) {
    let id = id_of(target);
    memory(|memory| {
        if is_collection {
            memory.collections.insert((id, relation.to_owned()));
        } else {
            memory.collections.remove(&(id, relation.to_owned()));
        }
        put(memory.relations.entry(id).or_default(), relation, value);
        memory.loaded.insert((id, relation.to_owned()));
    });
}

pub fn is_collection(target: &Value, relation: &str) -> bool {
    memory(|memory| memory.collections.contains(&(id_of(target), relation.to_owned())))
}

/// A relation that setRelation() gave.
pub fn relation(target: &Value, name: &str) -> Option<Value> {
    memory(|memory| memory.relations.get(&id_of(target))?.iter().find(|(relation, _)| relation == name).map(|(_, value)| value.clone()))
}

fn declared(class: &str, name: &str) -> Option<&'static str> {
    let own = crate::factories::MODEL_PROPERTIES.iter().find(|(owner, property, _)| *owner == class && *property == name).map(|(.., json)| *json);
    own.or_else(|| (name == "timestamps").then_some("true"))
}

/// `$model->wasRecentlyCreated`, and the properties that the class declares.
pub fn property(target: &Value, name: &str) -> Result<Option<Value>> {
    let id = id_of(target);
    if name == "wasRecentlyCreated" {
        return Ok(Some(Bool(memory(|memory| memory.created.contains(&id)))));
    }
    let Some(found) = model(target) else { return Ok(None) };
    counts_its_key(&found, name)?;
    let Some(json) = declared(&found.class, name) else { return Ok(None) };
    if json.is_empty() {
        return Err(format!("needs PHP (->{name} of {}, which its own setAttribute() changes)", short(&found.class)).into());
    }
    Ok(Some(memory(|memory| memory.properties.get(&(id, name.to_owned())).cloned()).unwrap_or_else(|| parse_json(json.as_bytes()).unwrap_or(Null))))
}

/// Laravel's own `$incrementing`, which says how a new row gets its key.
fn counts_its_key(found: &Model, name: &str) -> Result<()> {
    if name == "incrementing" { Err(format!("needs PHP (->incrementing of {}, which says how it gets its key)", short(&found.class)).into()) } else { Ok(()) }
}

/// Sets one of those, which is no column. False: the class declares none with that name.
pub fn set_property(target: &Value, name: &str, value: Value) -> Result<bool> {
    let Some(found) = model(target) else { return Ok(false) };
    counts_its_key(&found, name)?;
    let Some(first) = declared(&found.class, name) else { return Ok(false) };
    // A class that has its dates off doesn't say which columns they would be.
    if name == "timestamps" && value != Bool(false) && (first == "false" || value != Bool(true)) {
        return Err(format!("needs PHP (->timestamps = {} of {}, whose dates are {})", shown(&value), short(&found.class), if first == "false" { "off" } else { "on" }).into());
    }
    memory(|memory| memory.properties.insert((id_of(target), name.to_owned()), value));
    Ok(true)
}
