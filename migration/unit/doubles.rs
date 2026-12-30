// The doubles of Mockery that a test makes, and those that it gives to the container. A double answers and counts its
// calls as Mockery does, whoever calls it: a step of the test, or a helper of the project that puts the double in the
// place that the application in Rust has for it (`Mailer::double` gets each one that the test binds as a Mailer). The
// application doesn't take the others: what enters it with one bound may need PHP.

const DOUBLE: &str = "a double of Mockery";
const EXPECTATION: &str = "an expectation of Mockery";
const MATCHER: &str = "a matcher of Mockery";

/// What the doubles of a case expect.
#[derive(Default)]
pub struct Expected {
    expectations: Vec<Expectation>,
    /// Whether something called a double: one that nobody calls has no place in the application in Rust.
    called: bool,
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
    let double = object(DOUBLE, vec![("of".into(), class.clone()), ("ignores".into(), Bool(spy))]);
    if let Some(configure) = configure {
        invoke(configure, vec![double.clone()])?;
    }
    Ok(double)
}

fn bind(class: &Value, double: &Value) -> Result<()> {
    let name = string(class)?;
    // `Mailer::double`, or `Mailer::instance` for the project that tells the application to answer as the object does.
    if let Some(helper) = ["double", "instance"].iter().find_map(|place| helper(&format!("{}::{place}", short(&name)))) {
        return helper(vec![double.clone()]).map(|_| ());
    }
    STATE.with_borrow_mut(|state| state.doubles.push(name));
    Ok(())
}

/// Before anything enters the application: it has no place for what the test bound. A case that asks what a double was
/// not called for can't be told; any other goes on without it, and one that then fails is one that needs PHP.
pub fn unbound() -> Result<()> {
    let (bound, asks) = STATE.with_borrow(|state| (state.doubles.first().cloned(), state.asks_doubles));
    let Some(class) = bound else { return Ok(()) };
    let reason = format!("the application in Rust doesn't take the double of {}", short(&class));
    if asks {
        return Err(format!("needs PHP ({reason})").into());
    }
    skip(reason);
    Ok(())
}

/// Notes that the case checks that a double gets no call.
fn asks() {
    STATE.with_borrow_mut(|state| state.asks_doubles = true);
}

pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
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
            object(MATCHER, vec![("kind".into(), text(name)), ("given".into(), listed(args))])
        }
        ("close", []) => {
            verify()?;
            Null
        }
        _ => return Ok(None),
    }))
}

/// `$this->mock(X::class, fn)`, `$this->instance()` and the same of the container.
pub fn bound(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let test = *target == Object(u64::MAX);
    if !test && !plain_object(target).is_some_and(|(class, _)| class == "Illuminate\\Foundation\\Application") {
        return Ok(None);
    }
    Ok(Some(match (name, args) {
        ("mock" | "spy" | "partialMock", [class @ Text(_), rest @ ..]) if test && rest.len() <= 1 => {
            let double = made(class, name == "spy", rest.first().filter(|configure| **configure != Null))?;
            bind(class, &double)?;
            double
        }
        ("instance" | "swap", [class @ Text(_), value]) if test || name == "instance" => {
            bind(class, value)?;
            value.clone()
        }
        _ => return Ok(None),
    }))
}

fn listed(values: &[Value]) -> Value {
    Array(values.iter().enumerate().map(|(index, value)| (Int(index as i64), value.clone())).collect())
}

fn property(properties: &[(String, Value)], name: &str) -> Value {
    properties.iter().find(|(key, _)| key == name).map_or(Null, |(_, value)| value.clone())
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
    let mut last = Null;
    let mut add = |names: Vec<String>, answers: Vec<Value>| -> Result<()> {
        if let Some(chain) = names.iter().find(|name| name.contains("->")) {
            return Err(format!("needs PHP (shouldReceive('{chain}') of a double)").into());
        }
        let index = expected(|expected| {
            expected.expectations.push(Expectation {
                double: id(double),
                names,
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
        last = object(EXPECTATION, vec![("double".into(), double.clone()), ("index".into(), Int(index as i64))]);
        Ok(())
    };
    let mut plain = Vec::new();
    for name in names {
        match name {
            // ['name' => 'what it answers', 'other'].
            Array(items) => {
                for (key, value) in items.iter() {
                    match key {
                        Text(_) => add(vec![string(key)?], vec![value.clone()])?,
                        _ => add(vec![string(value)?], Vec::new())?,
                    }
                }
            }
            name => plain.push(string(name)?),
        }
    }
    if !plain.is_empty() {
        add(plain, Vec::new())?;
    }
    if last == Null { Err("needs PHP (a double that expects no method)".into()) } else { Ok(last) }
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
            asks();
            let expectation = expect(target, args)?;
            change(&expectation, |expectation| expectation.limited(0))?
        }
        ("expects", [_, ..]) => {
            let expectation = expect(target, args)?;
            change(&expectation, |expectation| expectation.limited(1))?
        }
        ("shouldIgnoreMissing", []) => {
            set_property(target, "ignores", Bool(true));
            target.clone()
        }
        ("makePartial" | "shouldAllowMockingProtectedMethods" | "shouldAllowMockingMethod", _) => target.clone(),
        ("shouldHaveReceived", _) => return Err("needs PHP (a double that expects a call, which the application in Rust doesn't call)".into()),
        // One that the application could have is not known to have had none.
        ("shouldNotHaveReceived" | "shouldNotHaveBeenCalled", _) => {
            asks();
            unbound()?;
            Null
        }
        _ => {
            if !expects(target, name) && property(properties, "ignores") != Bool(true) {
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
        let asked = match &self.asked {
            None => return Ok(true),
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

fn change(target: &Value, edit: impl FnOnce(&mut Expectation)) -> Result<Value> {
    let (_, properties) = plain_object(target).ok_or("an expectation")?;
    let Int(index) = property(&properties, "index") else { return Err("an expectation".into()) };
    expected(|expected| expected.expectations.get_mut(index as usize).map(edit)).ok_or("needs PHP (an expectation of a double after Mockery::close())")?;
    Ok(target.clone())
}

fn of_expectation(target: &Value, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Value> {
    let answers = |values: Vec<Value>, throws: bool| {
        change(target, move |expectation| {
            expectation.answers.extend(values);
            expectation.throws |= throws;
        })
    };
    let limit = |word: &'static str| change(target, move |expectation| expectation.limit = word);
    let count = |count: i64| change(target, move |expectation| expectation.limited(count));
    match (name, args) {
        ("with", args) => {
            let asked = listed(args);
            change(target, move |expectation| expectation.asked = Some(asked))
        }
        ("withArgs", [asked @ (Array(_) | Callback(_))]) => {
            let asked = asked.clone();
            change(target, move |expectation| expectation.asked = Some(asked))
        }
        ("withNoArgs", []) => change(target, |expectation| expectation.asked = Some(listed(&[]))),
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
            let thrown = super::language::exception(&class, rest).ok_or_else(|| format!("needs PHP (a double that throws a {})", short(&class)))?;
            answers(vec![thrown], true)
        }
        ("once", []) => count(1),
        ("twice", []) => count(2),
        ("never", []) | ("times", [Int(0)]) => {
            asks();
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
    let (_, properties) = plain_object(double).filter(|(class, _)| class == DOUBLE).ok_or_else(|| format!("->{name}() of {}, which is no double", shown(double)))?;
    let known: Vec<(usize, Expectation)> = expected(|expected| {
        expected.called = true;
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
            return Ok(Null);
        }
        let of = property(&properties, "of");
        let of = if of == Null { "Mockery_0".to_owned() } else { string(&of)? };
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
        Some((class, properties)) if class == ANSWERING => match property(&properties, "argument") {
            Int(at) => args.get(at as usize).cloned().ok_or_else(|| format!("->andReturnArg({at}) of a call without that argument").into()),
            _ => invoke(&property(&properties, "with"), args.to_vec()),
        },
        Some((_, properties)) if throws && properties.iter().any(|(name, _)| name == "message") => Err(super::language::thrown(&answer)?),
        _ => Ok(answer),
    }
}

/// Whether Mockery takes this argument for the one expected.
fn fits(asked: &Value, arg: &Value) -> Result<bool> {
    let Some((class, properties)) = plain_object(asked).filter(|(class, _)| class == MATCHER || class.starts_with("Mockery\\Matcher\\")) else {
        return Ok(loosely(arg, asked));
    };
    let given = array_items(property(&properties, "given"));
    let one = || given.first().map(|(_, value)| value.clone()).ok_or("the argument of a matcher");
    let among = |strictly: bool| given.iter().any(|(_, value)| value == arg || !strictly && loosely(arg, value));
    let kind = if class == MATCHER { string(&property(&properties, "kind"))? } else { short(&class).to_owned() };
    Ok(match kind.as_str() {
        "any" | "Any" => true,
        "Closure" => invoke(&property(&properties, "holds"), vec![arg.clone()])? == Bool(true),
        "on" => invoke(&one()?, vec![arg.clone()])? == Bool(true),
        "anyOf" => among(true),
        "notAnyOf" => !among(false),
        "not" => one()? != *arg,
        "mustBe" => one()? == *arg,
        "hasKey" => matches!(arg, Array(_)) && arg.plain_entry(&one()?).is_some(),
        "hasValue" => array_items(arg.clone()).iter().any(|(_, value)| Ok(value) == one().as_ref()),
        "contains" => {
            let values = array_items(arg.clone());
            given.iter().all(|(_, wanted)| values.iter().any(|(_, value)| loosely(value, wanted)))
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
                (_, Null | Bool(_) | Int(_) | Float(_) | Text(_)) => false,
                _ => evaluated("$value instanceof $class", vec![arg.clone(), text(&wanted)])?.truthy(),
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
    let Some(missed) = expected.expectations.iter().find_map(Expectation::missed) else { return Ok(()) };
    if !expected.called {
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
        Some(thrown) => jobs::error_of(&super::language::caught(thrown)).unwrap_or_else(|_| laravel::Error::msg(string(&thrown.message).unwrap_or_default())),
        None => {
            let why = error.to_string();
            HANDLER_ERRORS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((std::thread::current().id(), why.clone()));
            laravel::Error::msg(why)
        }
    })
}
