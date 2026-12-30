// The doubles of Mockery that a test makes, and those that it gives to the container. The application in Rust doesn't
// take them: what enters it with one bound needs PHP, and so does what a double answers or counts. A double that a
// case only makes is an object that nobody calls.

const DOUBLE: &str = "a double of Mockery";
const EXPECTATION: &str = "an expectation of Mockery";
const MATCHER: &str = "a matcher of Mockery";

fn made(class: &Value, configure: Option<&Value>) -> Result<Value> {
    let double = object(DOUBLE, vec![("of".into(), class.clone())]);
    if let Some(configure) = configure {
        invoke(configure, vec![double.clone()])?;
    }
    Ok(double)
}

fn bind(class: &Value) -> Result<()> {
    let name = string(class)?;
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
    Ok(Some(match (name, args) {
        ("mock" | "spy", []) => made(&Null, None)?,
        ("mock" | "spy", [configure @ Callback(_)]) => made(&Null, Some(configure))?,
        ("mock" | "spy", [class @ Text(_)]) => made(class, None)?,
        ("mock" | "spy", [class @ Text(_), configure @ Callback(_)]) => made(class, Some(configure))?,
        ("any" | "type" | "on" | "subset" | "pattern" | "capture" | "anyOf" | "notAnyOf" | "not" | "contains" | "hasKey" | "hasValue" | "ducktype" | "mustBe", _) => object(MATCHER, Vec::new()),
        ("close", []) => Null,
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
            bind(class)?;
            made(class, rest.first().filter(|configure| **configure != Null))?
        }
        ("instance" | "swap", [class @ Text(_), value]) if test || name == "instance" => {
            bind(class)?;
            value.clone()
        }
        _ => return Ok(None),
    }))
}

/// What the translation puts around the double of a step: an expectation goes on with the double that it is of.
pub fn target(value: &Value) -> Value {
    match plain_object(value) {
        Some((class, properties)) if class == EXPECTATION => object(DOUBLE, properties),
        _ => value.clone(),
    }
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    if class != DOUBLE && class != EXPECTATION {
        return Ok(None);
    }
    let expectation = || object(EXPECTATION, properties.clone());
    let unmet = |what: &str| format!("needs PHP (a double {what}, which the application in Rust doesn't call)").into();
    Ok(Some(match (name, args) {
        ("shouldReceive" | "allows", _) if class == DOUBLE => expectation(),
        ("shouldNotReceive", _) if class == DOUBLE => {
            asks();
            expectation()
        }
        ("makePartial" | "shouldIgnoreMissing" | "shouldAllowMockingProtectedMethods" | "shouldAllowMockingMethod", _) if class == DOUBLE => target.clone(),
        ("expects" | "shouldHaveReceived", _) if class == DOUBLE => return Err(unmet("that expects a call")),
        // One that the application could have is not known to have had none.
        ("shouldNotHaveReceived" | "shouldNotHaveBeenCalled", _) if class == DOUBLE => {
            asks();
            unbound()?;
            Null
        }
        (
            "with" | "withArgs" | "withAnyArgs" | "withNoArgs" | "withSomeOfArgs" | "andReturn" | "andReturns" | "andReturnUsing" | "andReturnSelf" | "andReturnNull" | "andReturnTrue" | "andReturnFalse" | "andReturnArg" | "andReturnValues"
            | "andThrow" | "andThrows" | "andThrowExceptions" | "andSet" | "zeroOrMoreTimes" | "atMost" | "byDefault" | "ordered" | "globally",
            _,
        ) if class == EXPECTATION => target.clone(),
        ("never", []) | ("times", [Int(0)]) if class == EXPECTATION => {
            asks();
            target.clone()
        }
        ("once" | "twice" | "times" | "atLeast" | "between", _) if class == EXPECTATION => return Err(unmet("that expects a call")),
        ("getMock", []) if class == EXPECTATION => object(DOUBLE, properties),
        _ => return Err(format!("needs PHP (->{name}() of a double)").into()),
    }))
}
