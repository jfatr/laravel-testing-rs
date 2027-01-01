// Guzzle's client with a handler that answers, which a test gives to a service of the application. The service in Rust
// has laravel-rust's client instead: the helper that makes it says with `answered_by()` which of its requests get these
// answers. Compiled inside backend.rs, with the application in Rust.

use super::steps::property;
use super::*;

const CLIENT: &str = "GuzzleHttp\\Client";
const STACK: &str = "GuzzleHttp\\HandlerStack";
const MOCK: &str = "GuzzleHttp\\Handler\\MockHandler";
const MIDDLEWARE: &str = "GuzzleHttp\\Middleware";
const CREATE: &str = "GuzzleHttp\\Promise\\Create";
const PROMISE: &str = "GuzzleHttp\\Promise\\FulfilledPromise";
/// The middleware that keeps what the client sends.
const HISTORY: &str = "GuzzleHttp\\Middleware::history";

pub fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (class.trim_start_matches('\\'), args) {
        (CLIENT, []) => object(CLIENT, vec![("config".into(), list![])]),
        (CLIENT, [config @ Array(_)]) => object(CLIENT, vec![("config".into(), config.clone())]),
        (STACK, [handler]) => stack(handler.clone()),
        (MOCK, [] | [Null]) => object(MOCK, vec![("queue".into(), list![])]),
        (MOCK, [Array(queue)]) => object(MOCK, vec![("queue".into(), queued(list![], queue.iter().map(|(_, answer)| answer))?)]),
        _ => return Ok(None),
    }))
}

pub fn static_call_of(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(Some(match (class.trim_start_matches('\\'), name, args) {
        (STACK, "create", [handler]) if *handler != Null => stack(handler.clone()),
        (MOCK, "createWithMiddleware", [Array(_)]) => stack(construct(MOCK, args)?.ok_or("a handler")?),
        (MIDDLEWARE, "history", [list @ Object(_)]) => object(HISTORY, vec![("list".into(), list.clone())]),
        (CREATE, "promiseFor", [value]) if held(value, PROMISE).is_some() => value.clone(),
        (CREATE, "promiseFor" | "rejectionFor", [value]) => object(PROMISE, vec![("value".into(), value.clone())]),
        _ => return Ok(None),
    }))
}

/// The adapter's middleware for a list of the test, which a function adds to.
pub fn function(name: &str, args: &[Value]) -> Option<Value> {
    match (name, args) {
        ("recordHistory", [append @ Callback(_)]) => Some(object(HISTORY, vec![("list".into(), append.clone())])),
        _ => None,
    }
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    Ok(Some(match (class.as_str(), name, args) {
        (STACK, "push", [middleware] | [middleware, _]) => {
            if held(middleware, HISTORY).is_none() {
                return Err("needs PHP (HandlerStack->push() of a middleware of the test)".into());
            }
            let mut all = property(&properties, "middleware").clone();
            all.push_item(middleware.clone())?;
            set_property(target, "middleware", all);
            Null
        }
        (MOCK, "append", answers) => {
            set_property(target, "queue", queued(property(&properties, "queue").clone(), answers.iter())?);
            Null
        }
        (MOCK, "reset", []) => {
            set_property(target, "queue", list![]);
            Null
        }
        (MOCK, "count", []) => Int(array_items(property(&properties, "queue").clone()).len() as i64),
        _ => return Ok(None),
    }))
}

fn held(value: &Value, wanted: &str) -> Option<Vec<(String, Value)>> {
    plain_object(value).filter(|(class, _)| class == wanted).map(|(_, properties)| properties)
}

fn stack(handler: Value) -> Value {
    object(STACK, vec![("handler".into(), handler), ("middleware".into(), list![])])
}

fn queued<'a>(mut queue: Value, answers: impl Iterator<Item = &'a Value>) -> Result<Value> {
    for answer in answers {
        queue.push_item(answer.clone())?;
    }
    Ok(queue)
}

/// What the handler of a client answers a request: PHP's own sends it to the network.
fn answer(handler: &Value, request: &Value) -> Result<Value> {
    let found = match handler {
        Callback(_) => invoke(handler, vec![request.clone(), list![]])?,
        handler => {
            let queue = held(handler, MOCK).ok_or("needs PHP (a handler of Guzzle that is no MockHandler)")?;
            let mut queue = array_items(property(&queue, "queue").clone());
            if queue.is_empty() {
                return Err("needs PHP (OutOfBoundsException: Mock queue is empty)".into());
            }
            let (_, next) = queue.remove(0);
            set_property(handler, "queue", steps::list_of(queue.into_iter().map(|(_, answer)| answer)));
            match next {
                Callback(_) => invoke(&next, vec![request.clone(), list![]])?,
                next => next,
            }
        }
    };
    Ok(held(&found, PROMISE).map_or(found, |promise| property(&promise, "value").clone()))
}

/// The requests of the application in Rust to this address get the answers of a client that the test made, and its
/// history has them: `answered_by(&args[0], "https://rates.test/*")` in the helper that makes the service.
pub fn answered_by(client: &Value, address: &str) -> Result<()> {
    let config = held(client, CLIENT).ok_or_else(|| format!("expected a client of Guzzle, got {}", shown(client)))?;
    let handler = property(&config, "config").plain_entry(&text("handler")).cloned().ok_or("needs PHP (a client of Guzzle without a handler, which sends its requests)")?;
    let (handler, middleware) = match held(&handler, STACK) {
        Some(stack) => (property(&stack, "handler").clone(), property(&stack, "middleware").clone()),
        None => (handler, list![]),
    };
    let lists: Vec<Value> = array_items(middleware).iter().filter_map(|(_, one)| held(one, HISTORY)).map(|history| property(&history, "list").clone()).collect();
    let answers = Application::current()?.register(move |_, args| {
        let request = args.first().ok_or("a request")?;
        let response = answer(&handler, request)?;
        let failed = facades::failed_reason(&response).is_some();
        let (fine, error) = if failed { (Null, response.clone()) } else { (response.clone(), Null) };
        let entry = array!["request" => request.clone(), "response" => fine, "error" => error];
        for list in &lists {
            match list {
                Callback(_) => invoke(list, vec![entry.clone()])?,
                list => super::function("withItem", vec![list.clone(), list![], entry.clone()])?,
            };
        }
        Ok(response)
    });
    facades::answer_for_guzzle(address, http_handler(&answers)?)
}
