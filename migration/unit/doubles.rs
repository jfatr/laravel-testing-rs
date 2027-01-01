// The doubles of Mockery that a test makes, and those that it gives to the container. A double answers and counts its
// calls as Mockery does, whoever calls it: a step of the test, or a helper of the project that puts the double in the
// place that the application in Rust has for it (`Mailer::double` gets each one that the test binds as a Mailer). The
// application doesn't take the others: what enters it with one bound may need PHP.

const DOUBLE: &str = "a double of Mockery";
const EXPECTATION: &str = "an expectation of Mockery";
pub const MATCHER: &str = "a matcher of Mockery";

/// What the doubles of a case expect.
#[derive(Default)]
pub struct Expected {
    expectations: Vec<Expectation>,
    /// Whether something called a double: one that nobody calls has no place in the application in Rust.
    called: bool,
    /// The double of the log, which hears all that the application writes: a call that it lacks is one not made.
    of_the_log: Option<u64>,
    /// The calls that each double got, for the ones that a spy is asked for afterwards.
    calls: Vec<(u64, String, Vec<Value>)>,
}

#[derive(Clone)]
struct Expectation {
    double: u64,
    names: Vec<String>,
    /// The arguments, or the function that takes them; none for any.
    asked: Option<Value>,
    answers: Vec<Value>,
    throws: bool,
    /// The limits of the calls, by the word of Mockery for each: `exactly`, `at least`, `at most`.
    limits: Vec<(&'static str, i64)>,
    /// The word that the next limit is of.
    limit: &'static str,
    by_default: bool,
    got: i64,
}

fn expected<T>(read: impl FnOnce(&mut Expected) -> T) -> T {
    STATE.with_borrow_mut(|state| read(&mut state.expected))
}

fn made(class: &Value, spy: bool, configure: Option<&Value>) -> Result<Value> {
    let double = object(DOUBLE, vec![("of".into(), class.clone()), ("ignores".into(), Bool(spy)), ("partial".into(), Bool(false)), ("taken".into(), Bool(false))]);
    if let Some(configure) = configure {
        invoke(configure, vec![double.clone()])?;
    }
    Ok(double)
}

/// The double that `Log::shouldReceive()` puts in the place of the logger. `logs` gives it each line of the application.
pub fn of_the_log() -> Result<Value> {
    let double = made(&text("Illuminate\\Log\\LogManager"), false, None)?;
    set_property(&double, "taken", Bool(true));
    expected(|expected| expected.of_the_log = Some(id(&double)));
    Ok(double)
}

/// Whether the array of a double says what its methods answer, by their names.
fn are_answers(items: &[(Value, Value)]) -> bool {
    !items.is_empty() && items.iter().all(|(key, _)| matches!(key, Text(name) if !name.starts_with(b"__")))
}

/// A double whose methods answer this until the test says another thing of them.
fn answering(class: &Value, spy: bool, answers: &Value, configure: Option<&Value>) -> Result<Value> {
    let double = made(class, spy, None)?;
    expect(&double, std::slice::from_ref(answers))?;
    expected(|expected| expected.expectations.iter_mut().filter(|one| one.double == id(&double)).for_each(|one| one.by_default = true));
    if let Some(configure) = configure {
        invoke(configure, vec![double.clone()])?;
    }
    Ok(double)
}

/// The helper that puts the double of a class in the application: `Mailer::double`, or `Mailer::instance` for the
/// project that tells the application to answer as the object does.
pub fn place(class: &str) -> Option<Helper> {
    let of_the_project = ["double", "instance"].iter().find_map(|place| helper(&format!("{}::{place}", short(class))));
    #[cfg(rust_data)]
    let of_the_project = of_the_project.or_else(|| queue::CLASSES.contains(&class.trim_start_matches('\\')).then_some(queue::place as Helper));
    #[cfg(rust_data)]
    let of_the_project = of_the_project.or_else(|| packages::is_feature(class).then_some((|_| Ok(Null)) as Helper));
    of_the_project
}

/// Binds what a function or a class made, and not an object of the test.
fn rebind(class: &Value, made: &Value) -> Result<()> {
    let name = string(class)?.trim_start_matches('\\').to_owned();
    STATE.with_borrow_mut(|state| state.rebound.push(name));
    bind(class, made)
}

fn bind(class: &Value, double: &Value) -> Result<()> {
    let name = string(class)?;
    STATE.with_borrow_mut(|state| state.bound.push((name.trim_start_matches('\\').to_owned(), double.clone())));
    if let Some(place) = place(&name) {
        if is_double(double) {
            set_property(double, "taken", Bool(true));
        }
        let placed = place(vec![double.clone()]).map(|_| ());
        // The case starts again.
        if placed.as_ref().is_err_and(|error| error.is::<Restart>()) {
            return placed;
        }
        #[cfg(rust_data)]
        if placed.is_err() && queue::CLASSES.contains(&name.trim_start_matches('\\')) && is_double(double) {
            // With a fake in the application the case stays in it, which has no place for this double.
            set_property(double, "taken", Bool(false));
            STATE.with_borrow_mut(|state| state.doubles.push(name));
            if let Err(why) = placed {
                skip(format!("the double of a queue: {why}"));
            }
            return Ok(());
        }
        return placed;
    }
    if lacks_helper(&name).is_none() {
        STATE.with_borrow_mut(|state| state.doubles.push(name));
    }
    Ok(())
}

fn lacks_helper(class: &str) -> Option<Helper> {
    helper(&format!("{}::lacks", short(class)))
}

/// What the application would need to take what the test bound, as the project says: `Charger::lacks` gets the object,
/// and gives the place that is missing, or null when the application already does what the object does. The case needs
/// no PHP then: it waits for the application.
pub fn lacking() -> Option<String> {
    let bound = STATE.with_borrow(|state| state.bound.clone());
    bound.iter().rev().find_map(|(class, value)| match lacks_helper(class)?(vec![value.clone()]) {
        Ok(Null) => None,
        Ok(said) => string(&said).ok().map(|said| format!("the application in Rust lacks {said}")),
        Err(error) => Some(error.to_string()),
    })
}

/// `resolve(X::class)` of what the test bound as X.
pub fn resolved(class: &str) -> Option<Value> {
    let bound = STATE.with_borrow(|state| state.bound.iter().rev().find(|(bound, _)| bound == class.trim_start_matches('\\')).map(|(_, value)| value.clone()))?;
    // It made one when it was bound, so it makes another.
    Some(another(&bound).unwrap_or(bound))
}

/// What is bound to a class of the test that the container makes again each time: the class, and the functions of
/// `extend()` that change what it makes.
const MAKER: &str = "\0maker";

/// What the container makes now of what is bound.
fn another(bound: &Value) -> Result<Value> {
    let Some((_, properties)) = plain_object(bound).filter(|(class, _)| class == MAKER) else { return Ok(bound.clone()) };
    let class = string(&property(&properties, "class"))?;
    let bound_to = if property(&properties, "other").truthy() { resolved(&class) } else { None };
    let mut made = match bound_to {
        Some(made) => made,
        None => language::injected(&class, &[])?.ok_or_else(|| format!("{class} is not a class of the test"))?,
    };
    for (_, change) in array_items(property(&properties, "changes")) {
        made = invoke(&change, vec![made, object("Illuminate\\Foundation\\Application", Vec::new())])?;
    }
    Ok(made)
}

/// Binds a class of the test, or one that extends what was bound before.
fn bind_maker(class: &str, concrete: &str, changes: Vec<Value>) -> Result<()> {
    let changes = Array(changes.into_iter().enumerate().map(|(at, change)| (Int(at as i64), change)).collect());
    let maker = object(MAKER, vec![("class".into(), text(concrete)), ("other".into(), Bool(class != concrete)), ("changes".into(), changes)]);
    // What it can't make needs PHP here, and not where it is asked for.
    another(&maker)?;
    STATE.with_borrow_mut(|state| state.bound.push((class.to_owned(), maker)));
    if !language::is_written(class) && lacks_helper(class).is_none() {
        STATE.with_borrow_mut(|state| state.doubles.push(class.to_owned()));
    }
    Ok(())
}

pub fn is_double(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == DOUBLE)
}

/// Whether the application has the double in its place.
fn is_taken(double: &Value) -> bool {
    plain_object(double).is_some_and(|(_, properties)| property(&properties, "taken").truthy())
}

/// Gives the application the doubles among the services that a test hands to a job itself. Each has to be one of a class.
#[cfg(rust_data)]
pub fn hand(services: &[Value]) -> Result<bool> {
    if !services.iter().all(|one| jobs::is_service(one) || is_double(one)) {
        return Ok(false);
    }
    for double in services.iter().filter(|one| is_double(one)) {
        let (_, properties) = plain_object(double).ok_or("a double")?;
        let class = property(&properties, "of");
        if resolved(&string(&class)?).as_ref() != Some(double) {
            bind(&class, double)?;
        }
    }
    unbound()?;
    Ok(true)
}

/// Before anything enters the application: it has no place for what the test bound. A case that asks what a double was
/// not called for can't be told; any other goes on without it, and one that then fails is one that needs PHP.
pub fn unbound() -> Result<()> {
    #[cfg(all(rust_data, not(php_application)))]
    super::features::entered()?;
    let (bound, asks) = STATE.with_borrow_mut(|state| {
        state.entered = true;
        (state.doubles.first().cloned(), state.asks_doubles)
    });
    if let Some(reason) = lacking().filter(|_| asks) {
        return Err(reason.into());
    }
    let Some(class) = bound else { return Ok(()) };
    let reason = format!("the application in Rust doesn't take the double of {}", short(&class));
    if asks {
        return Err(format!("needs PHP ({reason})").into());
    }
    skip(reason);
    Ok(())
}

/// Notes that the case checks that a double gets no call.
fn asks(double: &Value) {
    if !is_taken(double) {
        STATE.with_borrow_mut(|state| state.asks_doubles = true);
    }
}

/// Notes, for a case that failed, that a double of its own waits for a call that the application can't do.
pub fn waits() {
    if expected(|expected| !expected.called && expected.expectations.iter().any(|one| expected.of_the_log != Some(one.double) && one.missed().is_some())) {
        skip("a double that expects a call, which the application in Rust doesn't call".to_owned());
    }
}

/// What a double answers, when that is all that the test says of it: each method with its one value.
pub fn only_answers(value: &Value) -> Option<Vec<(String, Value)>> {
    let double = target(value);
    if !is_double(&double) {
        return None;
    }
    let of_it: Vec<Expectation> = expected(|expected| expected.expectations.iter().filter(|one| one.double == id(&double)).cloned().collect());
    of_it
        .into_iter()
        .map(|one| match (one.names.as_slice(), one.answers.as_slice()) {
            ([name], [answer]) if one.asked.is_none() && one.limits.is_empty() && !one.throws && !plain_object(answer).is_some_and(|(class, _)| class == ANSWERING) => Some((name.clone(), answer.clone())),
            _ => None,
        })
        .collect()
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    // `Storage::shouldReceive('disk')`: a double in the place of the facade, where the project has one for it.
    if matches!(name, "shouldReceive" | "shouldNotReceive" | "expects" | "allows") && place(class).is_some() {
        let of = text(class);
        let double = match resolved(class).filter(is_double) {
            Some(double) => double,
            None => {
                let double = made(&of, false, None)?;
                bind(&of, &double)?;
                double
            }
        };
        // The place of a facade may be of some of its methods: the test would take the others for what happened.
        if let (Some(takes), [Text(asked)]) = (helper(&format!("{}::takes", short(class))), args) {
            if !array_items(takes(Vec::new())?).iter().any(|(_, known)| *known == Text(asked.clone())) {
                return Err(format!("needs PHP ({}::{name}('{}'): the application in Rust has no place for it)", short(class), String::from_utf8_lossy(asked)).into());
            }
        }
        return method(&double, name, args);
    }
    #[cfg(all(rust_data, not(php_application)))]
    if facade(class) == "Artisan" {
        // What the test itself runs goes to the double too.
        if let Some(double) = resolved(class).filter(is_double) {
            return call(&double, name, args).map(Some);
        }
        // laravel-rust runs no command by its name: only the project knows where its application begins one, and a
        // double that it never asks would say of any case that no command ran.
        if matches!(name, "shouldReceive" | "shouldNotReceive" | "expects" | "allows") {
            return Err(super::lacks_place("Artisan", name).into());
        }
    }
    #[cfg(all(rust_data, not(php_application)))]
    if facade(class) == "DB" {
        return of_the_database(name, args);
    }
    if class.trim_start_matches('\\') != "Mockery" {
        return Ok(None);
    }
    let spy = name == "spy";
    Ok(Some(match (name, args) {
        ("mock" | "spy", []) => made(&Null, spy, None)?,
        ("mock" | "spy", [configure @ Callback(_)]) => made(&Null, spy, Some(configure))?,
        ("mock" | "spy", [class @ Text(_)]) => made(class, spy, None)?,
        ("mock" | "spy", [class @ Text(_), configure @ Callback(_)]) => made(class, spy, Some(configure))?,
        ("any" | "type" | "on" | "subset" | "pattern" | "capture" | "anyOf" | "notAnyOf" | "not" | "contains" | "hasKey" | "hasValue" | "ducktype" | "mustBe", _) => {
            object(MATCHER, vec![("kind".into(), text(name)), ("given".into(), super::answers::list_of(args.iter().cloned()))])
        }
        // `mock(['total' => 3])`, `mock(X::class, ['total' => 3], fn)`: what its methods answer.
        ("mock" | "spy", [Array(answers)]) if are_answers(answers) => answering(&Null, spy, &args[0], None)?,
        ("mock" | "spy", [class @ Text(_), Array(answers)]) if are_answers(answers) => answering(class, spy, &args[1], None)?,
        ("mock" | "spy", [class @ Text(_), Array(answers), configure @ Callback(_)]) if are_answers(answers) => answering(class, spy, &args[1], Some(configure))?,
        // A list is for the constructor: only the methods that the test leaves to the class read what it gets.
        ("mock" | "spy", [class @ Text(_), Array(_)]) if args[1].is_list() => made(class, spy, None)?,
        ("mock" | "spy", [class @ Text(_), Array(_), configure @ Callback(_)]) if args[1].is_list() => made(class, spy, Some(configure))?,
        // One of an object that the test has: the application meets it only where a facade gets it.
        ("mock", [of @ (Object(_) | Array(_))]) => {
            let double = made(of, false, None)?;
            set_property(&double, "partial", Bool(true));
            double
        }
        ("close", []) => {
            verify()?;
            Null
        }
        _ => return Ok(None),
    }))
}

#[cfg(all(rust_data, not(php_application)))]
const DATABASE: &str = "Illuminate\\Database\\DatabaseManager";

/// `DB::getFacadeRoot()`, `DB::swap()` and `DB::shouldReceive('commit')`: of what the application asks its connection,
/// a double has a place where a transaction commits.
#[cfg(all(rust_data, not(php_application)))]
fn of_the_database(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let placed = || resolved(DATABASE);
    let place = |double: &Value| {
        STATE.with_borrow_mut(|state| {
            state.bound.retain(|(bound, _)| bound != DATABASE);
            state.bound.push((DATABASE.to_owned(), double.clone()));
        });
        set_property(double, "taken", Bool(true));
        super::facades::commits_with(double)
    };
    Ok(Some(match (name, args) {
        ("getFacadeRoot", []) => placed().unwrap_or_else(|| object(DATABASE, Vec::new())),
        ("swap", [double]) if is_double(double) => {
            place(double)?;
            Null
        }
        ("swap", [manager]) if plain_object(manager).is_some_and(|(class, _)| class == DATABASE) => {
            STATE.with_borrow_mut(|state| state.bound.retain(|(bound, _)| bound != DATABASE));
            super::facades::commits_with(&Null)?;
            Null
        }
        ("shouldReceive" | "expects" | "allows", [Text(asked)]) if asked == b"commit" => {
            // Without one of its own in place, the facade makes a double that takes no other call of the application.
            let double = placed().ok_or("needs PHP (DB::shouldReceive('commit') without a partial double of the connection)")?;
            return method(&double, name, args);
        }
        ("shouldReceive" | "expects" | "allows" | "shouldNotReceive" | "spy" | "partialMock", _) => {
            return Err(format!("needs PHP (DB::{name}(): of the connection, a double takes only commit())").into());
        }
        _ => return Ok(None),
    }))
}

/// Whether `bind($class, $concrete)` is of a class of the test that the application has no place for.
fn is_of_test(class: &Value, concrete: &[Value]) -> Result<bool> {
    let concrete = match concrete {
        [] | [Null] => class,
        [concrete @ Text(_)] => concrete,
        _ => return Ok(false),
    };
    Ok(language::is_written(string(concrete)?.trim_start_matches('\\')) && place(&string(class)?).is_none())
}

/// Whether the container makes a class of the test each time that something asks for it.
fn is_remade(class: &Value) -> Result<bool> {
    let name = string(class)?;
    let name = name.trim_start_matches('\\');
    let bound = STATE.with_borrow(|state| state.bound.iter().rev().find(|(bound, _)| bound == name).map(|(_, value)| value.clone()));
    Ok(match bound {
        Some(bound) => plain_object(&bound).is_some_and(|(class, _)| class == MAKER),
        None => language::is_written(name) && place(name).is_none(),
    })
}

/// Whether the test put something in the container for a class.
pub fn is_bound(class: &str) -> bool {
    STATE.with_borrow(|state| state.bound.iter().any(|(bound, _)| bound == class.trim_start_matches('\\')))
}

/// `$this->mock(X::class, fn)`, `$this->instance()` and the same of the container.
pub fn bound(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let test = *target == Object(u64::MAX);
    if !test && !plain_object(target).is_some_and(|(class, _)| class == "Illuminate\\Foundation\\Application") {
        return Ok(None);
    }
    Ok(Some(match (name, args) {
        ("mock" | "spy" | "partialMock", [class @ Text(_), rest @ ..]) if test && rest.len() <= 1 => {
            // Bound first: what configures it may ask that it gets no call.
            let double = made(class, name == "spy", None)?;
            set_property(&double, "partial", Bool(name == "partialMock"));
            bind(class, &double)?;
            if let Some(configure) = rest.first().filter(|configure| **configure != Null) {
                invoke(configure, vec![double.clone()])?;
            }
            double
        }
        ("instance" | "swap", [class @ Text(_), value]) if test || name == "instance" => {
            bind(class, value)?;
            value.clone()
        }
        // What the function makes, once: the place asks the same object each time.
        // Without a place, what the application is then asked goes on or needs PHP as with any other double.
        ("bind" | "singleton" | "scoped", [class @ Text(_), make @ Callback(_)]) if !test => {
            let value = invoke(make, vec![target.clone()])?;
            rebind(class, &value)?;
            Null
        }
        // A class of the test: one for everybody, or another each time.
        ("bind" | "singleton" | "scoped", [class @ Text(_), rest @ ..]) if !test && is_of_test(class, rest)? => {
            let (class, concrete) = (string(class)?, string(rest.first().filter(|concrete| **concrete != Null).unwrap_or(class))?);
            let (class, concrete) = (class.trim_start_matches('\\'), concrete.trim_start_matches('\\'));
            if name == "bind" {
                bind_maker(class, concrete, Vec::new())?;
            } else {
                let value = if class == concrete { None } else { resolved(concrete) };
                let value = match value {
                    Some(value) => value,
                    None => language::injected(concrete, &[])?.ok_or("a class of the test")?,
                };
                rebind(&text(class), &value)?;
            }
            Null
        }
        // A class that stands for another one: what the container then makes of it, once.
        ("bind" | "singleton" | "scoped", [class @ Text(_), concrete @ Text(_)]) if !test && class != concrete => {
            let value = function("resolve", vec![concrete.clone()])?;
            rebind(class, &value)?;
            Null
        }
        // The container makes the class anyway. What another bound in its place would go.
        ("bind" | "singleton" | "scoped", [class @ Text(_), rest @ ..]) if !test && (rest.is_empty() || rest == [Null] || rest == [class.clone()]) && !is_bound(&string(class)?) => Null,
        ("extend", [class @ Text(_), change @ Callback(_)]) if !test && is_remade(class)? => {
            let name = string(class)?;
            let name = name.trim_start_matches('\\');
            let maker = STATE.with_borrow(|state| state.bound.iter().rev().find(|(bound, _)| bound == name).map(|(_, maker)| maker.clone()));
            let (concrete, mut changes) = match maker.as_ref().and_then(plain_object) {
                Some((_, properties)) => (string(&property(&properties, "class"))?, array_items(property(&properties, "changes")).into_iter().map(|(_, change)| change).collect()),
                None => (name.to_owned(), Vec::new()),
            };
            changes.push(change.clone());
            bind_maker(name, &concrete, changes)?;
            Null
        }
        // What the function makes of the one that there is.
        ("extend", [class @ Text(_), change @ Callback(_)]) if !test => {
            let before = function("resolve", vec![class.clone()])?;
            let after = invoke(change, vec![before, target.clone()])?;
            rebind(class, &after)?;
            Null
        }
        #[cfg(all(rust_data, not(php_application)))]
        ("afterResolving", [class @ Text(_), function @ Callback(_)]) => {
            events::after_resolving(&string(class)?, function)?;
            Null
        }
        // Pennant makes another one, without the drivers that it had.
        #[cfg(rust_data)]
        ("forgetInstance", [class @ Text(_)]) if string(class)?.trim_start_matches('\\') == "Laravel\\Pennant\\FeatureManager" => {
            return packages::static_call_of("Feature", "forgetDrivers", &[]);
        }
        // The place gets nothing, and puts back who the application has.
        ("forgetInstance", [class @ Text(_)]) => {
            let name = string(class)?;
            let was_bound = is_bound(&name);
            if place(&name).is_none() && STATE.with_borrow(|state| state.rebound.iter().any(|bound| bound == name.trim_start_matches('\\'))) {
                return Err(format!("needs PHP (app()->forgetInstance({}) of what a function or a singleton of the test made, which the container makes again)", short(&name)).into());
            }
            // What the container makes each time is no instance.
            let is_maker = |value: &Value| plain_object(value).is_some_and(|(class, _)| class == MAKER);
            let mut kept = STATE.with_borrow(|state| state.bound.clone());
            kept.retain(|(bound, value)| bound != name.trim_start_matches('\\') || is_maker(value));
            STATE.with_borrow_mut(|state| state.bound = kept);
            match place(&name) {
                Some(place) => place(vec![Null])?,
                // The application never had it.
                None if was_bound => {
                    STATE.with_borrow_mut(|state| state.doubles.retain(|bound| bound.trim_start_matches('\\') != name.trim_start_matches('\\')));
                    Null
                }
                // It made no service yet that it could keep.
                None if !STATE.with_borrow(|state| state.entered) => Null,
                None => return Err(format!("needs PHP (app()->forgetInstance({}) once the application ran: laravel-rust makes no service again)", short(&name)).into()),
            }
        }
        _ => return Ok(None),
    }))
}

fn property(properties: &[(String, Value)], name: &str) -> Value {
    super::answers::property(properties, name).clone()
}

fn id(value: &Value) -> u64 {
    if let Object(id) = value { *id } else { 0 }
}

/// The double of `value`, which is one or an expectation of one.
fn double_of(value: &Value) -> Option<Value> {
    let (class, properties) = plain_object(value)?;
    match class.as_str() {
        DOUBLE => Some(value.clone()),
        EXPECTATION => Some(property(&properties, "double")),
        _ => None,
    }
}

/// What the translation puts around the double of a step: an expectation goes on with the double that it is of.
pub fn target(value: &Value) -> Value {
    double_of(value).unwrap_or_else(|| value.clone())
}

/// Whether the double is an instance of `class`; none for what is no double.
pub fn is_a(value: &Value, class: &str) -> Option<bool> {
    let (of, properties) = plain_object(value).filter(|(class, _)| class == DOUBLE)?;
    let _ = of;
    let class = class.trim_start_matches('\\');
    if matches!(class, "Mockery\\MockInterface" | "Mockery\\LegacyMockInterface") {
        return Some(true);
    }
    let Text(of) = property(&properties, "of") else { return Some(false) };
    let of = String::from_utf8_lossy(&of).trim_start_matches('\\').to_owned();
    if of == class {
        return Some(true);
    }
    // Which others it extends is only known of an exception, and of a class that nothing throws.
    match super::language::known_parents(&of) {
        Some(_) => Some(super::language::is_kind(&of, class)),
        None if super::language::known_parents(class).is_some() || class == "Throwable" => Some(false),
        None => None,
    }
}

fn expect(double: &Value, names: &[Value]) -> Result<Value> {
    let mut made = Vec::new();
    let mut add = |name: String, answers: Vec<Value>| -> Result<()> {
        if name.contains("->") {
            return Err(format!("needs PHP (shouldReceive('{name}') of a double)").into());
        }
        let index = expected(|expected| {
            expected.expectations.push(Expectation {
                double: id(double),
                names: vec![name],
                asked: None,
                answers,
                throws: false,
                limits: Vec::new(),
                limit: "exactly",
                by_default: false,
                got: 0,
            });
            expected.expectations.len() - 1
        });
        made.push(Int(index as i64));
        Ok(())
    };
    for name in names {
        match name {
            // ['name' => 'what it answers', 'other'].
            Array(items) => {
                for (key, value) in items.iter() {
                    match key {
                        Text(_) => add(string(key)?, vec![value.clone()])?,
                        _ => add(string(value)?, Vec::new())?,
                    }
                }
            }
            name => add(string(name)?, Vec::new())?,
        }
    }
    if made.is_empty() {
        return Err("needs PHP (a double that expects no method)".into());
    }
    // Each method has its own calls and answers, and what is said of them next is of all.
    Ok(object(EXPECTATION, vec![("double".into(), double.clone()), ("indexes".into(), super::answers::list_of(made))]))
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    match class.as_str() {
        DOUBLE => of_double(target, &properties, name, args).map(Some),
        EXPECTATION => of_expectation(target, &properties, name, args).map(Some),
        _ => Ok(None),
    }
}

fn of_double(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    Ok(match (name, args) {
        ("shouldReceive" | "allows", [_, ..]) => expect(target, args)?,
        ("shouldNotReceive", [_, ..]) => {
            asks(target);
            // What is said of it next is of the last one alone.
            let mut last = Null;
            for name in args {
                last = change(&expect(target, std::slice::from_ref(name))?, |expectation| expectation.limited(0))?;
            }
            last
        }
        ("expects", [_, ..]) => {
            let expectation = expect(target, args)?;
            change(&expectation, |expectation| expectation.limited(1))?
        }
        ("shouldIgnoreMissing", []) => {
            set_property(target, "ignores", Bool(true));
            target.clone()
        }
        ("makePartial", []) => {
            set_property(target, "partial", Bool(true));
            target.clone()
        }
        ("shouldAllowMockingProtectedMethods" | "shouldAllowMockingMethod", _) => target.clone(),
        ("shouldHaveReceived" | "shouldNotHaveReceived", [method, rest @ ..]) if is_taken(target) && rest.len() <= 1 => {
            let method = string(method)?;
            let calls: Vec<Vec<Value>> = expected(|expected| expected.calls.iter().filter(|(of, name, _)| *of == id(target) && *name == method).map(|(.., args)| args.clone()).collect());
            let mut found = 0;
            for call in &calls {
                found += usize::from(takes(rest.first(), call)?);
            }
            if (found > 0) != (name == "shouldHaveReceived") {
                return Err(Box::new(Failed(format!("Method {method}() was called {found} times."))));
            }
            Null
        }
        ("shouldHaveReceived", _) => return Err("needs PHP (a double that expects a call, which the application in Rust doesn't call)".into()),
        // One that the application could have is not known to have had none.
        ("shouldNotHaveReceived" | "shouldNotHaveBeenCalled", _) => {
            asks(target);
            unbound()?;
            Null
        }
        _ => {
            if !expects(target, name) && property(properties, "ignores") != Bool(true) && !is_taken(target) {
                return Err(format!("needs PHP (->{name}() of a double that expects none)").into());
            }
            call(target, name, args)?
        }
    })
}

impl Expectation {
    fn limited(&mut self, count: i64) {
        if count == 0 {
            self.limits.clear();
        }
        self.limits.retain(|(limit, _)| *limit != self.limit);
        self.limits.push((self.limit, count));
        self.limit = "exactly";
    }

    /// Whether it takes one call more.
    fn is_open(&self) -> bool {
        self.limits.iter().all(|(limit, count)| *limit == "at least" || self.got < *count)
    }

    fn takes(&self, args: &[Value]) -> Result<bool> {
        takes(self.asked.as_ref(), args)
    }

    /// Mockery's complaint when the calls it got are not those of its limits.
    fn missed(&self) -> Option<String> {
        let (limit, count) = self.limits.iter().find(|(limit, count)| match *limit {
            "at least" => self.got < *count,
            "at most" => self.got > *count,
            _ => self.got != *count,
        })?;
        Some(format!("Method {}() should be called {limit} {count} times but called {} times.", self.names.join("/"), self.got))
    }
}

/// Whether a call with these arguments is one of those asked: a list, or a function that takes them; none for any.
fn takes(asked: Option<&Value>, args: &[Value]) -> Result<bool> {
    let asked = match asked {
        None | Some(Null) => return Ok(true),
        Some(function @ Callback(_)) => return Ok(invoke(function, args.to_vec())? == Bool(true)),
        Some(asked) => array_items(asked.clone()),
    };
    if asked.len() != args.len() {
        return Ok(false);
    }
    for ((_, asked), arg) in asked.iter().zip(args) {
        if !fits(asked, arg)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn change(target: &Value, edit: impl Fn(&mut Expectation)) -> Result<Value> {
    let (_, properties) = plain_object(target).ok_or("an expectation")?;
    for (_, index) in array_items(property(&properties, "indexes")) {
        let Int(index) = index else { return Err("an expectation".into()) };
        expected(|expected| expected.expectations.get_mut(index as usize).map(&edit)).ok_or("needs PHP (an expectation of a double after Mockery::close())")?;
    }
    Ok(target.clone())
}

fn of_expectation(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let answers = |values: Vec<Value>, throws: bool| {
        change(target, move |expectation| {
            expectation.answers.extend(values.iter().cloned());
            expectation.throws |= throws;
        })
    };
    let limit = |word: &'static str| change(target, move |expectation| expectation.limit = word);
    let count = |count: i64| change(target, move |expectation| expectation.limited(count));
    match (name, args) {
        ("with", args) => {
            let asked = super::answers::list_of(args.iter().cloned());
            change(target, move |expectation| expectation.asked = Some(asked.clone()))
        }
        ("withArgs", [asked @ (Array(_) | Callback(_))]) => {
            let asked = asked.clone();
            change(target, move |expectation| expectation.asked = Some(asked.clone()))
        }
        ("withNoArgs", []) => change(target, |expectation| expectation.asked = Some(list![])),
        ("withAnyArgs", []) => change(target, |expectation| expectation.asked = None),
        ("andReturn" | "andReturns", _) => answers(args.to_vec(), false),
        ("andReturnValues", [Array(_)]) => answers(array_items(args[0].clone()).into_iter().map(|(_, value)| value).collect(), false),
        ("andReturnUsing", _) => answers(args.iter().map(|function| object(ANSWERING, vec![("with".into(), function.clone())])).collect(), false),
        ("andReturnSelf", []) => answers(vec![property(properties, "double")], false),
        ("andReturnNull", []) => answers(vec![Null], false),
        ("andReturnTrue", []) => answers(vec![Bool(true)], false),
        ("andReturnFalse", []) => answers(vec![Bool(false)], false),
        ("andReturnArg", [Int(at)]) => answers(vec![object(ANSWERING, vec![("argument".into(), Int(*at))])], false),
        ("andThrow" | "andThrows", [thrown @ Object(_)]) => answers(vec![thrown.clone()], true),
        ("andThrow" | "andThrows", [Text(class), rest @ ..]) => {
            let class = String::from_utf8_lossy(class).into_owned();
            let thrown = super::language::exception(&class, rest).ok_or_else(|| format!("needs PHP (a double that throws a {})", short(&class)))??;
            answers(vec![thrown], true)
        }
        ("andThrowExceptions", [Array(several)]) => answers(several.iter().map(|(_, thrown)| thrown.clone()).collect(), true),
        ("passthru", []) => answers(vec![object(ANSWERING, vec![("own".into(), Bool(true))])], false),
        ("once", []) => count(1),
        ("twice", []) => count(2),
        ("never", []) | ("times", [Int(0)]) => {
            asks(&property(properties, "double"));
            count(0)
        }
        ("times", [Int(times)]) => count(*times),
        ("atLeast", []) => limit("at least"),
        ("atMost", []) => limit("at most"),
        ("between", [Int(least), Int(most)]) => {
            limit("at least")?;
            count(*least)?;
            limit("at most")?;
            count(*most)
        }
        ("zeroOrMoreTimes", []) => {
            limit("at least")?;
            count(0)
        }
        ("byDefault", []) => change(target, |expectation| expectation.by_default = true),
        ("because", [_]) => Ok(target.clone()),
        ("getMock", []) => Ok(property(properties, "double")),
        // What these ask is of the double itself, which the application may take.
        ("withSomeOfArgs" | "andSet" | "ordered" | "globally", _) if !is_taken(&property(properties, "double")) => Ok(target.clone()),
        // Another method of the same double: `$mock->shouldReceive('a')->andReturn(1)->shouldReceive('b')`.
        ("shouldReceive" | "shouldNotReceive" | "allows" | "expects", [_, ..]) => {
            let double = property(properties, "double");
            let (_, of) = plain_object(&double).ok_or("a double")?;
            of_double(&double, &of, name, args)
        }
        _ => Err(format!("needs PHP (->{name}() of an expectation of a double)").into()),
    }
}

const ANSWERING: &str = "an answer of a double that reads its arguments";

/// Whether the test told the double what a method answers.
pub fn expects(double: &Value, name: &str) -> bool {
    expected(|expected| expected.expectations.iter().any(|one| one.double == id(double) && one.names.iter().any(|known| known == name)))
}

/// Calls a method of a double, as the class that it stands for would be called.
pub fn call(double: &Value, name: &str, args: &[Value]) -> Result<Value> {
    asked(double, name, args)?.ok_or_else(|| format!("needs PHP (->{name}() of a partial double, which is the class's own)").into())
}

/// What a double answers a call; none for a partial one that leaves it to the method of the class.
fn asked(double: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let (_, properties) = plain_object(double).filter(|(class, _)| class == DOUBLE).ok_or_else(|| format!("->{name}() of {}, which is no double", shown(double)))?;
    let known: Vec<(usize, Expectation)> = expected(|expected| {
        expected.called |= expected.of_the_log != Some(id(double));
        expected.calls.push((id(double), name.to_owned(), args.to_vec()));
        expected.expectations.iter().cloned().enumerate().filter(|(_, one)| one.double == id(double) && one.names.iter().any(|known| known == name)).collect()
    });
    let mut found = None;
    // Those of byDefault() only count while there is no other; one that has had all its calls, when no other takes it.
    'look: for by_default in [false, true] {
        for open in [true, false] {
            for (index, expectation) in known.iter().filter(|(_, one)| one.by_default == by_default) {
                if (!open || expectation.is_open()) && expectation.takes(args)? {
                    found = Some(*index);
                    break 'look;
                }
            }
        }
    }
    let Some(index) = found else {
        if known.is_empty() && property(&properties, "ignores") == Bool(true) {
            return Ok(Some(Null));
        }
        if known.is_empty() && property(&properties, "partial") == Bool(true) {
            return Ok(None);
        }
        let of = property(&properties, "of");
        let of = if let Text(_) = of { string(&of)? } else { "Mockery_0".to_owned() };
        let (class, why) = if known.is_empty() {
            ("Mockery\\Exception\\BadMethodCallException", format!("Received {of}::{name}(), but no expectations were specified"))
        } else {
            let given: Vec<String> = args.iter().map(shown).collect();
            ("Mockery\\Exception\\NoMatchingExpectationException", format!("No matching handler found for {of}::{name}({}). Either the method was unexpected or its arguments matched no expected argument list for this method", given.join(", ")))
        };
        return Err(super::language::thrown(&object(class, vec![("message".into(), text(&why)), ("code".into(), Int(0)), ("previous".into(), Null)]))?);
    };
    let (answer, throws) = expected(|expected| {
        let expectation = &mut expected.expectations[index];
        expectation.got += 1;
        let answer = if expectation.answers.len() > 1 { expectation.answers.remove(0) } else { expectation.answers.first().cloned().unwrap_or(Null) };
        (answer, expectation.throws)
    });
    match plain_object(&answer) {
        Some((class, properties)) if class == ANSWERING && property(&properties, "own") == Bool(true) => Ok(None),
        Some((class, properties)) if class == ANSWERING => match property(&properties, "argument") {
            Int(at) => args.get(at as usize).cloned().map(Some).ok_or_else(|| format!("->andReturnArg({at}) of a call without that argument").into()),
            _ => invoke(&property(&properties, "with"), args.to_vec()).map(Some),
        },
        Some((_, properties)) if throws && properties.iter().any(|(name, _)| name == "message") => Err(super::language::thrown(&answer)?),
        _ => Ok(Some(answer)),
    }
}

/// Whether Mockery takes this argument for the one expected.
pub fn fits(asked: &Value, arg: &Value) -> Result<bool> {
    let equals = |one: &Value, other: &Value| super::loosely_equal(one, other).ok_or("needs PHP (comparing the arguments of a double)");
    let is_a = |class: &Value| evaluated("$value instanceof $class", vec![arg.clone(), class.clone()]).map(|is| is.truthy());
    let Some((_, properties)) = plain_object(asked).filter(|(class, _)| class == MATCHER) else {
        return Ok(match (asked, arg) {
            _ if asked == arg => true,
            (Object(_) | Callback(_), _) | (Null | Array(_), Object(_) | Callback(_)) => false,
            (Text(_), Object(_)) if is_a(asked)? => true,
            _ => equals(arg, asked)?,
        });
    };
    let given = array_items(property(&properties, "given"));
    let one = || given.first().map(|(_, value)| value.clone()).ok_or("the argument of a matcher");
    let equal_to_one = |values: &[(Value, Value)], wanted: &Value| -> Result<bool> {
        for (_, value) in values {
            if value == wanted || equals(value, wanted)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let kind = string(&property(&properties, "kind"))?;
    Ok(match kind.as_str() {
        "any" => true,
        "on" => invoke(&one()?, vec![arg.clone()])? == Bool(true),
        "anyOf" => given.iter().any(|(_, value)| value == arg),
        "notAnyOf" => !equal_to_one(&given, arg)?,
        "not" => one()? != *arg,
        "mustBe" => one()? == *arg,
        "hasKey" => matches!(arg, Array(_)) && arg.plain_entry(&one()?).is_some(),
        "hasValue" => array_items(arg.clone()).iter().any(|(_, value)| Ok(value) == one().as_ref()),
        "subset" if !matches!(arg, Array(_)) => false,
        "subset" => {
            let replaced = super::function("array_replace_recursive", vec![arg.clone(), one()?])?;
            replaced == *arg || given.get(1).is_some_and(|(_, strict)| !strict.truthy()) && equals(&replaced, arg)?
        }
        "contains" => {
            let values = array_items(arg.clone());
            given.iter().try_fold(true, |all, (_, wanted)| Ok::<_, Box<dyn std::error::Error>>(all && equal_to_one(&values, wanted)?))?
        }
        "type" => {
            let wanted = string(&one()?)?;
            match (wanted.to_ascii_lowercase().as_str(), arg) {
                ("string", arg) => matches!(arg, Text(_)),
                ("int" | "integer" | "long", arg) => matches!(arg, Int(_)),
                ("float" | "double" | "real", arg) => matches!(arg, Float(_)),
                ("bool", arg) => matches!(arg, Bool(_)),
                ("array", arg) => matches!(arg, Array(_)),
                ("null", arg) => *arg == Null,
                (kind @ ("numeric" | "scalar" | "callable" | "iterable" | "countable" | "object" | "resource"), arg) => super::function(&format!("is_{kind}"), vec![arg.clone()])?.truthy(),
                (_, Null | Bool(_) | Int(_) | Float(_) | Text(_)) => false,
                _ => is_a(&text(&wanted))?,
            }
        }
        _ => return Err(format!("needs PHP (Mockery::{kind}())").into()),
    })
}

/// How many calls the doubles of the case expect.
pub fn count() -> i64 {
    expected(|expected| expected.expectations.len() as i64)
}

/// `Mockery::close()`, and the end of each case: every double got the calls that it expects.
pub fn verify() -> Result<()> {
    let expected = expected(std::mem::take);
    // Those of byDefault() count while there is no other of the method.
    let replaced = |default: &Expectation| {
        let others = || expected.expectations.iter().filter(|one| !one.by_default && one.double == default.double);
        default.by_default && default.names.iter().all(|name| others().any(|one| one.names.contains(name)))
    };
    let Some(missed) = expected.expectations.iter().filter(|one| !replaced(one)).find_map(|one| Some((one.double, one.missed()?))) else { return Ok(()) };
    let (double, missed) = missed;
    if !expected.called && expected.of_the_log != Some(double) {
        return Err(format!("needs PHP (a double that expects a call, which the application in Rust doesn't call); {missed}").into());
    }
    Err(Box::new(Failed(missed)))
}

/// Calls a double for the application in Rust, from the place that a helper of the project put it in. What the double
/// throws is the error that the application gets; what can't be told ends the case.
#[cfg(rust_data)]
pub fn answer(double: &Value, name: &str, args: &[Value]) -> laravel::Result<Value> {
    // A collection that the test made is its items for a helper, not what PHP would know it by.
    for_application(|| Ok(data::objects::opened(&call(double, name, args)?)))
}

/// Runs something of the test inside the application in Rust, on the thread of the case: what it throws is the error
/// that the application gets.
#[cfg(rust_data)]
pub fn for_application<T>(work: impl FnOnce() -> Result<T>) -> laravel::Result<T> {
    data::objects::aside(|| catching(work)).map_err(|error| match error.downcast_ref::<ServiceException>() {
        Some(thrown) => {
            super::remember_thrown(thrown);
            jobs::error_of(&super::language::caught(thrown)).unwrap_or_else(|_| laravel::Error::msg(string(&thrown.message).unwrap_or_default()))
        }
        None => {
            let why = error.to_string();
            failed_answer(std::thread::current().id(), &why);
            laravel::Error::msg(why)
        }
    })
}

/// A double, or an object of the test, that the application can call from whatever thread it runs on: the test's own
/// PHP answers each call on the thread of the case.
#[cfg(rust_data)]
#[derive(Clone)]
pub struct Double {
    value: Value,
    home: asks::Home,
}

#[cfg(rust_data)]
impl Double {
    pub fn new(value: &Value) -> Self {
        Self { value: value.clone(), home: asks::Home::here() }
    }

    pub fn of(value: &Value) -> Self {
        Self::new(value)
    }

    /// Another double that this one gave, asked on the same thread.
    pub fn to(&self, value: Value) -> Self {
        Self { value, home: self.home.clone() }
    }

    /// What it answers; none for a partial double that leaves the call to the application.
    pub fn call(&self, name: &str, args: Vec<Value>) -> laravel::Result<Option<Value>> {
        self.call_with(name, move || Ok(args))
    }

    /// The same, of arguments that are made on the thread of the case: a model of the test, for one.
    pub fn call_with(&self, name: &str, args: impl FnOnce() -> Result<Vec<Value>> + Send + 'static) -> laravel::Result<Option<Value>> {
        let (value, method) = (self.value.clone(), name.to_owned());
        let answer = move || {
            for_application(|| {
                let args = args()?;
                let answer = if is_double(&value) { asked(&value, &method, &args)? } else { Some(call_method(&value, &method, args)?) };
                Ok(answer.map(|answer| data::objects::opened(&answer)))
            })
        };
        self.home.run(&format!("->{name}() of a double"), move || Ok(answer())).unwrap_or_else(|why| {
            self.fail(&why);
            Err(laravel::Error::msg(why))
        })
    }

    /// What the test says of the double, read on the thread of the case.
    fn of_case<T: Send + 'static>(&self, read: impl FnOnce(&Value) -> T + Send + 'static) -> laravel::Result<T> {
        let value = self.value.clone();
        self.home.run("a double", move || Ok(read(&value))).map_err(laravel::Error::msg)
    }

    /// What `answer` says of the double. Nothing when it could not: the case fails with why, whatever the application does.
    pub fn ask<T: Send + 'static>(&self, answer: impl FnOnce(Value) -> Result<T> + Send + 'static) -> Option<T> {
        let value = self.value.clone();
        self.home.run("the double of a test", move || answer(value).map_err(|error| error.to_string())).map_err(|why| self.fail(&why)).ok()
    }

    /// Fails the case for an answer that the place of the application has no way to give.
    pub fn fail(&self, why: &str) {
        self.home.fail(why);
    }
}

/// A double of the bus: the application goes on with a queue connection that asks it for each job that is dispatched.
#[cfg(rust_data)]
pub mod queue {
    use super::*;
    use laravel::config::queue::ConnectionConfig;
    use laravel::queue::{Driver, Reservation, ReservedJob};
    use std::sync::Arc;
    use std::time::Duration;

    pub const CLASSES: [&str; 5] = ["Bus", "Illuminate\\Support\\Facades\\Bus", "Illuminate\\Contracts\\Bus\\Dispatcher", "Illuminate\\Contracts\\Bus\\QueueingDispatcher", "Illuminate\\Bus\\Dispatcher"];
    /// The setting of the application that a case goes on in, and the name of its connection.
    pub const SETTING: &str = "a double of the bus";

    /// Who the jobs of the application are given to.
    struct Given(Double);

    /// The setting of the application that a case goes on in, whose queue tells the test each job before it runs it.
    const HEARD: &str = "a queue that a test listens to";

    /// The case that listens.
    struct Listener(asks::Home);

    thread_local! {
        static LISTENERS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    }

    pub fn none_listens() {
        LISTENERS.take();
    }

    /// `Event::listen(JobProcessing::class, ...)`: laravel-rust tells of a job once it has run, so the jobs go to a
    /// connection made here, which tells the test and then runs each one as `sync` does.
    pub fn listen(listener: &Value) -> Result<()> {
        let default = here(|| laravel::queue::manager().default_connection().to_owned());
        if default == "sync" {
            let mut settings = STATE.with_borrow(State::wanted);
            settings.push((HEARD.to_owned(), Bool(true)));
            settings::change(settings)?;
        } else if default != HEARD {
            return Err(format!("needs PHP (Event::listen(JobProcessing) with the queue {default})").into());
        }
        LISTENERS.with_borrow_mut(|listeners| listeners.push(listener.clone()));
        follow();
        Ok(())
    }

    /// The application that the case is in now tells it of the jobs.
    pub fn follow() {
        if let Some(app) = app().ok().filter(|_| !LISTENERS.with_borrow(Vec::is_empty)) {
            app.swap_as(Arc::new(Listener(asks::Home::here())));
        }
    }

    fn tell_job() -> std::result::Result<(), String> {
        data::objects::aside(|| {
            for listener in LISTENERS.with_borrow(Clone::clone) {
                let event = object("Illuminate\\Queue\\Events\\JobProcessing", vec![("connectionName".into(), text("sync"))]);
                invoke(&listener, vec![event]).map_err(|error| error.to_string())?;
            }
            Ok(())
        })
    }

    struct Told;

    impl Driver for Told {
        type Job = Never;

        async fn push(&self, _: &str, payload: String, _: Duration) -> laravel::Result<()> {
            let listener = laravel::resolve::<Listener>().await?;
            listener.0.run("Event::listen(JobProcessing)", tell_job).map_err(laravel::Error::msg)?;
            // On the heap: the state of a job is that of all that it does.
            Box::pin(crate::app_jobs::run_queued(&payload)).await.inspect_err(|error| listener.0.fail(&error.to_string()))
        }

        async fn reserve(&self, _: &[String]) -> laravel::Result<Option<Never>> {
            Ok(None)
        }

        async fn clear(&self, _: &str) -> laravel::Result<u64> {
            Ok(0)
        }
    }

    pub fn place(args: Vec<Value>) -> Result<Value> {
        let [double] = args.as_slice() else { return Err("a double of the bus".into()) };
        let mut settings = STATE.with_borrow(State::wanted);
        settings.retain(|(key, _)| key != SETTING);
        if *double != Null {
            settings.push((SETTING.to_owned(), Bool(true)));
        }
        let had = STATE.with_borrow(|state| state.config.iter().any(|(key, _)| key == SETTING));
        if let Err(error) = settings::change(settings) {
            // A fake keeps the case in its application: it starts again in one that has the place, where `sync` runs the
            // jobs until the double comes.
            let is_sync = here(|| laravel::queue::manager().default_connection() == "sync");
            return Err(if *double != Null && !had && is_sync { again_with(SETTING, Bool(true)) } else { error });
        }
        if *double != Null {
            app()?.swap_as(Arc::new(Given(Double::new(double))));
        }
        Ok(Null)
    }

    /// `config(['queue.default' => 'other'])` of a connection that nobody configured: laravel-rust doesn't start with one,
    /// and in Laravel it is each job that fails.
    pub fn undefined(config: &mut laravel::config::Config, name: &str) {
        config.queue.add_connection(name, ConnectionConfig::custom(UNDEFINED));
        name.clone_into(&mut config.queue.default);
    }

    const UNDEFINED: &str = "a queue connection that is not configured";

    pub fn configure(config: &mut laravel::config::Config, key: &str) -> bool {
        let Some(own) = [SETTING, HEARD].into_iter().find(|own| *own == key) else { return false };
        config.queue.add_connection(own, ConnectionConfig::custom(own));
        own.clone_into(&mut config.queue.default);
        true
    }

    pub fn register(app: &mut laravel::container::Registrar) {
        #[cfg(not(php_application))]
        features::register(app);
        app.queue().extend(SETTING, |_, _| std::future::ready(Ok(Asked)));
        app.queue().extend(HEARD, |_, _| std::future::ready(Ok(Told)));
        app.queue().extend(UNDEFINED, |_, connection| {
            std::future::ready(Err::<Asked, _>(laravel::Error::msg(format!("The [{}] queue connection has not been configured.", connection.name()))))
        });
    }

    struct Asked;

    impl Driver for Asked {
        type Job = Never;

        async fn push(&self, _: &str, payload: String, _: Duration) -> laravel::Result<()> {
            // Before the test binds its double.
            let Ok(given) = laravel::resolve::<Given>().await else {
                return Box::pin(crate::app_jobs::run_queued(&payload)).await;
            };
            let double = &given.0;
            let sent = payload;
            let payload = parse_json(sent.as_bytes()).unwrap_or(Null);
            // PHP's broadcaster gives its events to the queue itself, without the bus.
            if payload.plain_entry(&text("job")).and_then(|job| string(job).ok()).is_some_and(|job| job.to_ascii_lowercase().contains("broadcast")) {
                return Box::pin(crate::app_jobs::run_queued(&sent)).await;
            }
            // What is left of a chain after its first job, which a chain of one doesn't have.
            let is_chain = payload.plain_entry(&text("chain")).is_some();
            let told = double.of_case(|double| (expects(double, "dispatch"), expects(double, "chain")))?;
            let (method, is_guessed) = match (is_chain, told) {
                (true, _) => ("chain", false),
                (false, (false, true)) => ("chain", true),
                _ => ("dispatch", false),
            };
            if double.call(method, vec![Null])?.is_none() || is_guessed {
                double.fail("needs PHP (a double of the bus that doesn't tell what becomes of a job)");
            }
            Ok(())
        }

        async fn reserve(&self, _: &[String]) -> laravel::Result<Option<Never>> {
            Ok(None)
        }

        async fn clear(&self, _: &str) -> laravel::Result<u64> {
            Ok(0)
        }
    }

    /// The job that nobody takes out of a double.
    enum Never {}

    impl ReservedJob for Never {
        fn queue(&self) -> &str {
            match *self {}
        }

        fn payload(&self) -> &str {
            match *self {}
        }

        fn attempts(&self) -> u32 {
            match *self {}
        }

        async fn renew(&self) -> laravel::Result<Reservation> {
            match *self {}
        }

        async fn delete(&self) -> laravel::Result<Reservation> {
            match *self {}
        }

        async fn release(&self, _: Duration) -> laravel::Result<Reservation> {
            match *self {}
        }
    }
}
