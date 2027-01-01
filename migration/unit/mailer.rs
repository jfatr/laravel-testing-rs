// The mailer of the tests, whose `array` transport keeps what was sent: an application in Rust sends by the mailer of its
// environment, and the project says which emails those were. Compiled inside backend.rs.
//
// A helper of the project that sends something starts the record with `outbox()`, and `Mail::messages` gives the emails
// of it, each one as `email()` makes it. The helper `Notification::sendNow` does what that method says.

const TRANSPORT: &str = "Illuminate\\Mail\\Transport\\ArrayTransport";
const SENT: &str = "Symfony\\Component\\Mailer\\SentMessage";
const EMAIL: &str = "Symfony\\Component\\Mime\\Email";
const ADDRESS: &str = "Symfony\\Component\\Mime\\Address";
const PART: &str = "Symfony\\Component\\Mime\\Part\\DataPart";
const MAILER: &str = "Illuminate\\Mail\\Mailer";

/// What the application sends while a helper runs it: laravel-rust's fake, which keeps the emails, unless `Mail::fake()`
/// of the test has them already.
pub fn outbox<T>(read: impl FnOnce(&laravel::mail::MailFake) -> T) -> Result<T> {
    // Notification::fake() keeps the emails that go beside each notification.
    if let Some(kept) = forms::kept_mail() {
        return Ok(read(&kept));
    }
    if FAKES.with_borrow(|fakes| fakes.mail.is_none() && fakes.outbox.is_none()) {
        let fake = here(laravel::mail::fake);
        FAKES.with_borrow_mut(|fakes| fakes.outbox = Some(fake));
    }
    FAKES.with_borrow(|fakes| fakes.mail.as_deref().or(fakes.outbox.as_ref()).map(read)).ok_or_else(|| "a mail fake".into())
}

fn address(address: &laravel::mail::Address) -> Value {
    addressed(address.email(), address.name().unwrap_or_default())
}

fn addressed(email: &str, name: &str) -> Value {
    object(ADDRESS, vec![("address".into(), text(email)), ("name".into(), text(name))])
}

/// An email as Symfony keeps it.
pub fn email(email: &laravel::mail::Email) -> Value {
    let all = |addresses: &[laravel::mail::Address]| super::answers::list_of(addresses.iter().map(address));
    let body = |body: Option<&str>| body.map_or(Null, text);
    object(
        EMAIL,
        vec![
            ("subject".into(), text(email.subject())),
            ("html".into(), body(email.html())),
            ("text".into(), body(email.text())),
            ("from".into(), list![address(email.from())]),
            ("replyTo".into(), all(email.reply_to())),
            ("to".into(), all(email.to())),
            ("cc".into(), all(email.cc())),
            ("bcc".into(), all(email.bcc())),
        ],
    )
}

/// The listeners of the test for the emails that the application sends, and how many each one has heard of.
#[derive(Default)]
pub struct Listening {
    listeners: Vec<(&'static str, Value)>,
    heard: usize,
    /// Of each transaction that began or ended in the step: the emails sent until then, and the transactions open.
    marks: Vec<(usize, i64)>,
    /// The transactions that were open when the email that a listener hears now was sent.
    open_when_sent: Option<i64>,
}

/// A listener hears an email once its step is over: the transactions that were open when it was sent.
pub fn open_when_sent() -> Option<i64> {
    STATE.with_borrow(|state| state.mails.open_when_sent)
}

fn sent() -> Result<Vec<(Value, Value)>> {
    Ok(array_items(helper("Mail::messages").ok_or("Mail::messages")?(Vec::new())?))
}

/// A transaction begins or ends, with these open until now: so they were for the emails sent since the one before.
pub fn sent_until_now(open: i64) -> Result<()> {
    let sent = sent()?.len();
    STATE.with_borrow_mut(|state| state.mails.marks.push((sent, open)));
    Ok(())
}

/// `Event::listen(MessageSending::class, ...)`, and `NotificationSending` when the project says which notification of
/// PHP an email is: the helper `Notification::mailed`, given its place among those of `Mail::messages`.
fn listen(event: &str, listener: &Value) -> Result<bool> {
    let event = match event.trim_start_matches('\\') {
        "Illuminate\\Mail\\Events\\MessageSending" => "MessageSending",
        "Illuminate\\Notifications\\Events\\NotificationSending" if helper("Notification::mailed").is_some() => "NotificationSending",
        _ => return Ok(false),
    };
    if FAKES.with_borrow(|fakes| fakes.mail.is_some() || fakes.notification.is_some()) {
        return Ok(false);
    }
    outbox(|_| ())?;
    let sent = sent()?.len();
    super::facades::tell_mailer();
    STATE.with_borrow_mut(|state| {
        if state.mails.listeners.is_empty() {
            state.mails.heard = sent;
        }
        state.mails.listeners.push((event, listener.clone()));
    });
    Ok(true)
}

/// Tells the test the emails that the application sent since the last step.
pub fn told() -> Result<()> {
    let (listeners, heard) = STATE.with_borrow(|state| (state.mails.listeners.clone(), state.mails.heard));
    if listeners.is_empty() {
        return Ok(());
    }
    let sent = sent()?;
    let marks = STATE.with_borrow_mut(|state| {
        state.mails.heard = sent.len();
        std::mem::take(&mut state.mails.marks)
    });
    for (index, (_, email)) in sent.into_iter().enumerate().skip(heard) {
        let open = marks.iter().find(|(sent, _)| *sent > index).map_or_else(super::facades::open_transactions, |(_, open)| *open);
        for (event, listener) in &listeners {
            let heard = match *event {
                "MessageSending" => object("Illuminate\\Mail\\Events\\MessageSending", vec![("message".into(), email.clone())]),
                _ => match helper("Notification::mailed").ok_or("Notification::mailed")?(vec![Int(index as i64)])? {
                    Null => continue,
                    notification => object("Illuminate\\Notifications\\Events\\NotificationSending", vec![("notification".into(), notification), ("channel".into(), text("mail"))]),
                },
            };
            STATE.with_borrow_mut(|state| state.mails.open_when_sent = Some(open));
            let told = invoke(listener, vec![heard]);
            STATE.with_borrow_mut(|state| state.mails.open_when_sent = None);
            if told? == Bool(false) {
                return Err(format!("needs PHP (a listener of {event} that stops what the application in Rust sent already)").into());
            }
        }
    }
    Ok(())
}

/// `Mail::mailer()`, `Mail::getSymfonyTransport()`, and a notification that the test sends itself.
pub fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if short(class) == "Notification" && name == "sendNow" && FAKES.with_borrow(|fakes| fakes.notification.is_none()) {
        return helper("Notification::sendNow").map(|send| send(args.to_vec())).transpose();
    }
    if let ("Event", "listen", [Text(event), listener @ Callback(_)]) = (short(class), name, args) {
        if helper("Mail::messages").is_some() && listen(&String::from_utf8_lossy(event), listener)? {
            return Ok(Some(Null));
        }
    }
    if short(class) != "Mail" || helper("Mail::messages").is_none() || by_hand() {
        return Ok(None);
    }
    Ok(match (name, args) {
        ("mailer", [] | [Null]) => Some(object(MAILER, Vec::new())),
        ("getSymfonyTransport", []) => Some(transport()?),
        _ => None,
    })
}

/// `resolve('mailer')`, `app('mail.manager')`: the application in Rust has one mailer.
pub fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let ("resolve" | "app", [Text(service)]) = (name, args) else { return Ok(None) };
    let is_manager = matches!(service.strip_prefix(b"\\").unwrap_or(service), b"mail.manager" | b"Illuminate\\Contracts\\Mail\\Factory");
    if helper("Mail::messages").is_none() || !is_manager && (service != b"mailer" || by_hand()) {
        return Ok(None);
    }
    // Who asks for the manager sends with its `array` mailer: the record begins.
    if is_manager && by_hand() {
        outbox(|_| ())?;
    }
    Ok(Some(object(MAILER, Vec::new())))
}

/// Whether the mails of the case are those that it sends itself with `Mail::raw()`: forms.rs keeps them.
fn by_hand() -> bool {
    helper("Mail::deliver").is_some() && FAKES.with_borrow(|fakes| fakes.outbox.is_none())
}

/// The mailer of the tests, with the emails it has sent so far.
fn transport() -> Result<Value> {
    // A mail that waits in a faked queue was sent to nobody.
    if FAKES.with_borrow(|fakes| fakes.mail.is_some() || fakes.notification.is_some() || fakes.pushed.is_some() || fakes.bus.is_some()) {
        return Err("needs PHP (the emails of the mailer, in a case that fakes the mail or the queue)".into());
    }
    if FAKES.with_borrow(|fakes| fakes.outbox.is_none()) {
        return Err("needs PHP (the emails of the mailer: no helper of the project kept what the application sent)".into());
    }
    let sent = helper("Mail::messages").ok_or("Mail::messages")?(Vec::new())?;
    let messages = array_items(sent).into_iter().map(|(index, email)| (index, object(SENT, vec![("original".into(), email)]))).collect();
    Ok(object(TRANSPORT, vec![("messages".into(), Array(messages))]))
}

pub fn construct(class: &str, args: &[Value]) -> Result<Option<Value>> {
    Ok(match (class.trim_start_matches('\\'), args) {
        (EMAIL, []) => {
            let empty = ["subject", "html", "text"].map(|part| (part.to_owned(), Null));
            Some(object(EMAIL, empty.into_iter().chain(["from", "replyTo", "to", "cc", "bcc", "attachments"].map(|part| (part.to_owned(), list![]))).collect()))
        }
        ("Illuminate\\Mail\\Events\\MessageSending", [message @ Object(_), rest @ ..]) if rest.len() <= 1 => {
            Some(object("Illuminate\\Mail\\Events\\MessageSending", vec![("message".into(), message.clone()), ("data".into(), rest.first().cloned().unwrap_or(list![]))]))
        }
        (PART, args @ [Text(_), ..]) if args.len() <= 3 => Some(part(args)?),
        (ADDRESS, [email]) => Some(addressed(string(email)?.trim(), "")),
        (ADDRESS, [email, name]) => Some(addressed(string(email)?.trim(), string(name)?.replace(['\n', '\r'], "").trim())),
        _ => None,
    })
}

/// A file of an email, from its content, its name and its type.
fn part(args: &[Value]) -> Result<Value> {
    let kind = match args.get(2) {
        None | Some(Null) => text("application/octet-stream"),
        Some(kind) => kind.clone(),
    };
    Ok(object(PART, vec![("body".into(), Text(bytes_of(&args[0])?)), ("name".into(), args.get(1).cloned().unwrap_or(Null)), ("type".into(), kind)]))
}

/// `Address::create()`: an address, or `Ana <ana@example.com>`.
fn address_of(given: &Value) -> Result<Value> {
    if plain_object(given).is_some_and(|(class, _)| class == ADDRESS) {
        return Ok(given.clone());
    }
    let given = string(given)?;
    let (name, email) = match given.split_once('<') {
        None => ("", given.trim()),
        Some((name, rest)) => match rest.strip_suffix('>') {
            Some(email) if !name.contains(['"', '\\', '\'']) => (name.trim_matches(' '), email),
            _ => return Err(format!("needs PHP (the address {given:?})").into()),
        },
    };
    // The plain ones, which Symfony takes without asking its validator.
    let word = |part: &str, more: &str| !part.is_empty() && part.chars().all(|letter| letter.is_ascii_alphanumeric() || more.contains(letter));
    let plain = email.split_once('@').is_some_and(|(user, host)| {
        let label = |part: &str| word(part, "-") && part.len() <= 30 && !part.starts_with('-') && !part.ends_with('-');
        let last = host.rsplit('.').next().unwrap_or_default();
        user.len() <= 64 && host.len() <= 63 && user.split('.').all(|part| word(part, "_+-")) && host.contains('.') && host.split('.').all(label) && last.starts_with(|first: char| first.is_ascii_alphabetic())
    });
    if plain { Ok(addressed(email, name)) } else { Err(format!("needs PHP (the address {given:?})").into()) }
}

/// What a test writes in an email of its own. One that the application sent has no list of files here.
fn written(target: &Value, class: &str, properties: &[(String, Value)], name: &str, args: &[Value]) -> Result<Option<Value>> {
    let of = |name: &str| steps::property(properties, name).clone();
    let list = |name: &str| match name {
        "from" | "addFrom" => Some("from"),
        "replyTo" | "addReplyTo" => Some("replyTo"),
        "to" | "addTo" => Some("to"),
        "cc" | "addCc" => Some("cc"),
        "bcc" | "addBcc" => Some("bcc"),
        _ => None,
    };
    Ok(Some(match (class, name, args) {
        (EMAIL, "subject", [Text(_)]) | (EMAIL, "text" | "html", [Text(_) | Null]) => {
            put(target, name, args[0].clone())?;
            target.clone()
        }
        (EMAIL, name, given) if !given.is_empty() && list(name).is_some() => {
            let part = list(name).unwrap_or_default();
            let before = if name.starts_with("add") { array_items(of(part)) } else { Vec::new() };
            let given = given.iter().map(address_of).collect::<Result<Vec<_>>>()?;
            put(target, part, super::answers::list_of(before.into_iter().map(|(_, address)| address).chain(given)))?;
            target.clone()
        }
        (EMAIL, "attach", [Text(_), ..]) | (EMAIL, "addPart", [Object(_)]) if matches!(of("attachments"), Array(_)) => {
            let file = if name == "attach" { part(args)? } else { args[0].clone() };
            let before = array_items(of("attachments"));
            put(target, "attachments", super::answers::list_of(before.into_iter().map(|(_, file)| file).chain([file])))?;
            target.clone()
        }
        (EMAIL, "getAttachments", []) if matches!(of("attachments"), Array(_)) => {
            let files = of("attachments");
            data::objects::listed_by_helper(&files);
            files
        }
        (PART, "getBody", []) => of("body"),
        (PART, "getFilename" | "getName", []) => of("name"),
        (PART, "getContentType", []) => of("type"),
        (PART, ..) => return Err(format!("needs PHP (->{name}() of {class})").into()),
        _ => return Ok(None),
    }))
}

pub fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if let Some((class, properties)) = plain_object(target) {
        if let Some(value) = written(target, &class, &properties, name, args)? {
            return Ok(Some(value));
        }
    }
    let Some((class, properties)) = plain_object(target).filter(|_| !by_hand()) else { return Ok(None) };
    let property = |name: &str| Ok(Some(steps::property(&properties, name).clone()));
    match (class.as_str(), name, args) {
        (MAILER, "getSymfonyTransport", []) => transport().map(Some),
        (MAILER, "mailer", [] | [_]) => Ok(Some(target.clone())),
        (TRANSPORT, "messages", []) => property("messages"),
        (SENT, "getOriginalMessage", []) => property("original"),
        (EMAIL, "getSubject", []) => property("subject"),
        (EMAIL, "getHtmlBody", []) => property("html"),
        (EMAIL, "getTextBody", []) => property("text"),
        // Arrays, where the messages of the transport are a collection.
        (EMAIL, "getFrom" | "getReplyTo" | "getTo" | "getCc" | "getBcc", []) => {
            let addresses = property(match name {
                "getFrom" => "from",
                "getReplyTo" => "replyTo",
                "getTo" => "to",
                "getCc" => "cc",
                _ => "bcc",
            })?;
            data::objects::listed_by_helper(addresses.as_ref().unwrap_or(&Null));
            Ok(addresses)
        }
        (ADDRESS, "getAddress", []) => property("address"),
        (ADDRESS, "getName", []) => property("name"),
        (MAILER | TRANSPORT | SENT | EMAIL | ADDRESS, ..) => Err(format!("needs PHP (->{name}() of {class})").into()),
        _ => Ok(None),
    }
}

/// Gives an `object()` a property, as PHP's `$this->$name = $value` does.
pub fn put(target: &Value, name: &str, value: Value) -> Result<()> {
    if set_property(target, name, value) { Ok(()) } else { Err(format!("->{name} of {}", shown(target)).into()) }
}
