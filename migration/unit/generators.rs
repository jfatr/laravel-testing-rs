// The generators that functions of the tests are, with `yield`. PHP runs one as somebody walks it, and here it runs whole
// once somebody begins: that is the same where all of it is taken at once, and in a foreach where its code only makes what
// it gives. Anything else needs PHP. Compiled inside backend.rs.

use super::answers::{list_of, property_of as of};

pub const GENERATOR: &str = "Generator";
/// One that gives more than these may be without an end, which only its reader stops.
const MOST: usize = 100_000;

/// What the generator that runs has given.
struct Given {
    /// Each key with its value, and the value as the test has it, where the expression says it.
    items: Vec<(Value, Value, std::result::Result<Value, String>)>,
    next: i64,
    /// Whether what it took from another function may have done more than make values.
    does_more: bool,
}

thread_local! {
    static RUNNING: std::cell::RefCell<Vec<Given>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn is(value: &Value) -> bool {
    plain_object(value).is_some_and(|(class, _)| class == GENERATOR)
}

/// `yield`, `yield from`, and the generator that the call of its function makes.
pub(super) fn step(name: &str, args: &[Expr], mut eval: impl FnMut(&Expr) -> Result<Value>) -> Result<Value> {
    match (name, args) {
        ("__generator", [body @ Expr::Lambda(_, statements)]) => {
            let statements = if let Expr::Keeping(_, statements) = &**statements { statements } else { statements };
            let only_makes = matches!(&**statements, Expr::Block(statements) if makes_values(statements));
            return Ok(object(GENERATOR, vec![("run".into(), eval(body)?), ("only_makes".into(), Bool(only_makes))]));
        }
        ("__yield", [item]) => {
            let value = eval(item)?;
            let key = RUNNING.with_borrow(|running| running.last().map(|given| given.next)).ok_or("a yield outside of a generator")?;
            give(Int(key), item, value)?;
        }
        ("__yield", [key, item]) => {
            let key = eval(key)?;
            if !matches!(key, Int(_) | Text(_)) {
                return Err(format!("needs PHP (yield with the key {})", shown(&key)).into());
            }
            let value = eval(item)?;
            give(key, item, value)?;
        }
        ("__yield_from", [source]) => {
            let value = eval(source)?;
            let (items, does_more) = match &value {
                Array(items) => {
                    let seen = as_the_test(source, &value);
                    let of = |at: usize| match &seen {
                        Ok(Array(seen)) => seen.get(at).map(|(_, item)| item.clone()).ok_or_else(|| "an item of an array".to_owned()),
                        Ok(_) => Err("an item of an array".to_owned()),
                        Err(error) => Err(error.clone()),
                    };
                    (items.iter().enumerate().map(|(at, (key, item))| (key.clone(), item.clone(), of(at))).collect::<Vec<_>>(), !is_made(source))
                }
                value if is(value) => (run(value)?, of(value, "only_makes") != Bool(true)),
                other => return Err(format!("needs PHP (yield from {})", shown(other)).into()),
            };
            RUNNING.with_borrow_mut(|running| {
                if let Some(given) = running.last_mut() {
                    given.items.extend(items);
                    given.does_more |= does_more;
                }
            });
        }
        _ => return Err("needs PHP (a generator that reads what is sent to it, or takes a parameter by reference)".into()),
    }
    Ok(Null)
}

fn give(key: Value, item: &Expr, value: Value) -> Result<()> {
    let seen = as_the_test(item, &value);
    RUNNING.with_borrow_mut(|running| {
        let given = running.last_mut().ok_or("a yield outside of a generator")?;
        if given.items.len() == MOST {
            return Err(format!("needs PHP (a generator that gives more than {MOST} values)").into());
        }
        if let Int(key) = key {
            given.next = given.next.max(key.saturating_add(1));
        }
        given.items.push((key, value, seen));
        Ok(())
    })
}

/// The value as the test has it: a case of an enum and a date are objects there.
fn as_the_test(source: &Expr, value: &Value) -> std::result::Result<Value, String> {
    #[cfg(rust_data)]
    return data::objects::as_test_has(source, value).map_err(|error| error.to_string());
    #[cfg(not(rust_data))]
    {
        let _ = source;
        Ok(value.clone())
    }
}

/// Runs a generator, which PHP does once.
fn run(generator: &Value) -> Result<Vec<(Value, Value, std::result::Result<Value, String>)>> {
    if of(generator, "done") != Null {
        return Err("needs PHP (a generator that is walked twice)".into());
    }
    set_property(generator, "done", Bool(true));
    RUNNING.with_borrow_mut(|running| running.push(Given { items: Vec::new(), next: 0, does_more: false }));
    let done = invoke(&of(generator, "run"), Vec::new());
    let given = RUNNING.with_borrow_mut(Vec::pop).ok_or("a generator")?;
    done?;
    if given.does_more {
        set_property(generator, "only_makes", Bool(false));
    }
    Ok(given.items)
}

fn walked_whole(generator: &Value) -> Result<Vec<(Value, Value, std::result::Result<Value, String>)>> {
    let more = "needs PHP (a foreach over a generator that does more than make its values: PHP runs it between the rounds)";
    if of(generator, "only_makes") != Bool(true) {
        return Err(more.into());
    }
    let items = run(generator)?;
    if of(generator, "only_makes") != Bool(true) { Err(more.into()) } else { Ok(items) }
}

/// What a foreach over it has.
pub fn walked(value: &Value) -> Result<Option<Vec<(Value, Value)>>> {
    if !is(value) {
        return Ok(None);
    }
    Ok(Some(walked_whole(value)?.into_iter().map(|(key, value, _)| (key, value)).collect()))
}

/// What a loop of the test, in Rust, has of it.
pub fn for_the_test(value: &Value) -> Result<Option<Vec<(Value, Value)>>> {
    if !is(value) {
        return Ok(None);
    }
    walked_whole(value)?.into_iter().map(|(key, _, seen)| Ok((key, seen?))).collect::<Result<_>>().map(Some)
}

/// What is taken of it at once: `[...$rows]`.
pub fn items(value: &Value) -> Result<Option<Vec<(Value, Value)>>> {
    if !is(value) {
        return Ok(None);
    }
    Ok(Some(run(value)?.into_iter().map(|(key, value, _)| (key, value)).collect()))
}

/// The arguments of a function that takes a generator whole, which gets an array instead.
pub fn opened(name: &str, mut args: Vec<Value>) -> Result<Vec<Value>> {
    let Some(first) = args.first().filter(|first| is(first)).cloned() else { return Ok(args) };
    let keeps = match name.trim_start_matches('\\') {
        "iterator_to_array" => args.get(1).is_none_or(Value::truthy),
        "collect" => true,
        "iterator_count" => false,
        // It is an object for the others, such as is_iterable() and get_class().
        _ => return Ok(args),
    };
    let items = items(&first)?.unwrap_or_default();
    args[0] = if keeps {
        // The last one with a key has the place of the first.
        let mut kept: Vec<(Value, Value)> = Vec::new();
        for (key, value) in items {
            let key = array_key(&key)?;
            match kept.iter_mut().find(|(known, _)| *known == key) {
                Some((_, known)) => *known = value,
                None => kept.push((key, value)),
            }
        }
        Array(kept)
    } else {
        list_of(items.into_iter().map(|(_, value)| value))
    };
    Ok(args)
}

/// Whether the statements of a generator only make what it gives, so that nobody sees when they run.
fn makes_values(statements: &[Stmt]) -> bool {
    statements.iter().all(|statement| match statement {
        Stmt::Expr(Expr::Call(name, args)) if matches!(name.as_str(), "__yield" | "__yield_from") => match args.as_slice() {
            // Another generator of the tests says the same of itself.
            [Expr::Static(class, _, args)] if name == "__yield_from" && matches!(class.as_str(), "self" | "static") => args.iter().all(is_made),
            args => args.iter().all(is_made),
        },
        Stmt::Expr(Expr::Assign(target, value)) => matches!(&**target, Expr::Variable(_)) && is_made(value),
        Stmt::Expr(Expr::Increment(target, _)) => matches!(&**target, Expr::Variable(_)),
        Stmt::Return(value) => value.as_ref().is_none_or(is_made),
        Stmt::Foreach(items, _, target, body) => is_made(items) && matches!(target, Expr::Variable(_) | Expr::Array(_)) && makes_values(body),
        Stmt::For(_, first, conditions, step, body) => {
            let is_step = |part: &Expr| match part {
                Expr::Assign(target, value) => matches!(&**target, Expr::Variable(_)) && is_made(value),
                Expr::Increment(target, _) => matches!(&**target, Expr::Variable(_)),
                part => is_made(part),
            };
            // `while (true)` ends where its reader leaves it.
            let ends = !conditions.is_empty() && !matches!(conditions.last(), Some(Expr::Literal(_)));
            ends && first.iter().chain(conditions).chain(step).all(is_step) && makes_values(body)
        }
        Stmt::If(branches, other) => branches.iter().all(|(condition, body)| is_made(condition) && makes_values(body)) && makes_values(other),
        Stmt::Switch(subject, cases) => is_made(subject) && cases.iter().all(|(case, body)| case.as_ref().is_none_or(is_made) && makes_values(body)),
        Stmt::Break(_) | Stmt::Continue(_) => true,
        _ => false,
    })
}

/// Whether an expression reads only the variables of the generator and changes nothing.
fn is_made(expression: &Expr) -> bool {
    const PURE: [&str; 26] = [
        "range", "count", "sprintf", "str_repeat", "str_pad", "implode", "explode", "strtoupper", "strtolower", "ucfirst", "lcfirst", "trim", "strlen", "substr", "abs", "min", "max", "intdiv", "round", "array_keys",
        "array_values", "array_merge", "array_slice", "array_combine", "in_array", "chr",
    ];
    match expression {
        Expr::Literal(_) | Expr::Constant(..) | Expr::Skipped => true,
        // A closure only runs where somebody calls it.
        Expr::Lambda(_, body) => !matches!(&**body, Expr::Keeping(..)),
        Expr::Variable(name) => name != "this",
        Expr::Array(entries) => entries.iter().all(|(key, item, _)| key.as_ref().is_none_or(is_made) && is_made(item)),
        Expr::Index(one, other) | Expr::Binary(_, one, other) => is_made(one) && is_made(other),
        Expr::Not(one) | Expr::Negate(one) | Expr::Named(_, one) => is_made(one),
        Expr::Ternary(condition, one, other) => is_made(condition) && one.as_ref().is_none_or(|one| is_made(one)) && is_made(other),
        Expr::Match(subject, arms) => is_made(subject) && arms.iter().all(|(conditions, body)| conditions.iter().flatten().all(is_made) && is_made(body)),
        Expr::Call(name, args) => (name.starts_with('(') || PURE.contains(&name.trim_start_matches('\\'))) && args.iter().all(|arg| is_made(arg) && !matches!(arg, Expr::Lambda(..))),
        _ => false,
    }
}
