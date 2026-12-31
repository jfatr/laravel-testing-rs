// `Storage::shouldReceive()` and `Storage::set()` with a double of Mockery. A disk of laravel-rust is a folder or a
// bucket, never an object of the test, so the application gets a bucket whose server is this one: each request is the
// call that PHP makes to the double, and what the double answers or throws is what the bucket says. Until the test puts
// the double there, the bucket keeps its files in a folder of the case.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

/// The setting that puts this bucket in the place of a disk; `*` is all of them, as the double of the facade is.
const DOUBLED: &str = "laravel-test.doubled-disk.";
/// Before the number of the exception that a double threw, in the message of the bucket.
const MARK: &str = "laravel-test exception ";

#[derive(Default)]
struct Doubles {
    facade: Option<Value>,
    disks: Vec<(String, Value)>,
    thrown: Vec<Value>,
    /// The names that `exists()` of a double said that are not there.
    missing: Vec<(Value, String)>,
}

thread_local! {
    /// The application of this thread, in the addresses of its buckets.
    static NUMBER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static DOUBLES: RefCell<Doubles> = RefCell::default();
}

/// The case of each application.
static CASES: Mutex<Option<HashMap<u64, asks::Case>>> = Mutex::new(None);

pub fn is_setting(key: &str) -> bool {
    key.starts_with(DOUBLED)
}

/// Puts the bucket in the place of the disks that the test doubles.
pub fn configure(config: &mut laravel::config::Config, overrides: &[(String, Value)]) -> std::io::Result<()> {
    use laravel::config::filesystems::{DiskConfig, LaravelCloudDisk};
    static APPLICATIONS: AtomicU64 = AtomicU64::new(1);
    let doubled: Vec<(&str, &Value)> = overrides.iter().filter_map(|(key, value)| Some((key.strip_prefix(DOUBLED)?, value))).collect();
    if doubled.is_empty() {
        return Ok(());
    }
    let port = port()?;
    let number = APPLICATIONS.fetch_add(1, Ordering::Relaxed);
    NUMBER.set(number);
    let mut names: Vec<(String, &Value)> = doubled.iter().filter(|(name, _)| *name != "*").map(|(name, value)| ((*name).to_owned(), *value)).collect();
    if let Some((_, value)) = doubled.iter().find(|(name, _)| *name == "*") {
        let others: Vec<String> = config.filesystems.disks.keys().filter(|name| !names.iter().any(|(own, _)| own == *name)).cloned().collect();
        names.extend(others.into_iter().map(|name| (name, *value)));
    }
    for (name, said) in names {
        let (mut bucket, mut public) = match config.filesystems.disks.get(&name) {
            Some(DiskConfig::Local(disk)) => (String::new(), disk.mount.as_ref().filter(|_| disk.public).map(|mount| format!("{}{mount}", config.app.url.trim_end_matches('/')))),
            Some(DiskConfig::S3(disk)) => (disk.bucket.clone(), disk.public_url.clone()),
            Some(DiskConfig::LaravelCloud(disk)) => (disk.bucket.clone(), disk.public_url.clone()),
            _ => (String::new(), None),
        };
        // What the double says of its own configuration.
        if let Some(Text(own)) = said.plain_entry(&text("bucket")) {
            bucket = String::from_utf8_lossy(own).into_owned();
        }
        if bucket.is_empty() {
            bucket.clone_from(&name);
        }
        // `Storage::fake($name, ['url' => '...'])`.
        if let Some(Text(own)) = said.plain_entry(&text("url")) {
            public = Some(String::from_utf8_lossy(own).into_owned());
        }
        // The one of Laravel Cloud: its requests are plain, and it needs no feature of the framework.
        let mut disk = LaravelCloudDisk::new(bucket, format!("http://127.0.0.1:{port}/{number}/{}", encoded(&name)), "key", "secret");
        disk.public_url = public;
        config.filesystems.add_disk(&name, disk);
    }
    Ok(())
}

/// At the start of the case, whose thread answers for its doubles.
pub fn open() {
    DOUBLES.take();
    let number = NUMBER.take();
    if let Some(case) = asks::sender().filter(|_| number != 0) {
        let mut cases = CASES.lock().unwrap_or_else(PoisonError::into_inner);
        let cases = cases.get_or_insert_with(HashMap::new);
        cases.retain(|_, case| !case.is_closed());
        cases.insert(number, case);
    }
}

fn is_set(name: &str) -> bool {
    let key = format!("{DOUBLED}{name}");
    STATE.with_borrow(|state| state.config.iter().any(|(own, _)| *own == key))
}

fn named(disk: Option<&str>) -> String {
    disk.map_or_else(|| laravel::config().filesystems.default.clone(), str::to_owned)
}

fn is_served(disk: &str) -> bool {
    is_set(disk) || is_set("*") && laravel::config().filesystems.disks.contains_key(disk)
}

/// The folder of a disk that this serves.
pub fn folder(disk: Option<&str>) -> Result<Option<std::path::PathBuf>> {
    if !is_set("*") && !STATE.with_borrow(|state| state.config.iter().any(|(key, _)| is_setting(key))) {
        return Ok(None);
    }
    let disk = named(disk);
    if !is_served(&disk) {
        return Ok(None);
    }
    let folder = std::path::PathBuf::from(string(&super::static_call("TemporaryFiles", "directory", Vec::new())?)?).join(format!("disk-{disk}"));
    std::fs::create_dir_all(&folder)?;
    Ok(Some(folder))
}

/// A method of `Storage`, when the test doubles the facade or the disk that it is of.
pub fn static_call(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let facade = DOUBLES.with_borrow(|doubles| doubles.facade.clone());
    if matches!(name, "shouldReceive" | "shouldNotReceive" | "expects" | "allows") {
        if !is_set("*") {
            return Err(again_with(&format!("{DOUBLED}*"), Bool(true)));
        }
        let double = match facade {
            Some(double) => double,
            None => {
                let double = doubles::static_call("Mockery", "mock", &[text("Illuminate\\Filesystem\\FilesystemManager")])?.ok_or("a double")?;
                // The bucket is its place in the application, besides a service that the project has for a disk.
                set_property(&double, "taken", Bool(true));
                DOUBLES.with_borrow_mut(|doubles| doubles.facade = Some(double.clone()));
                if let Some(place) = doubles::place("Storage") {
                    place(vec![double.clone()])?;
                }
                double
            }
        };
        return doubles::method(&double, name, args);
    }
    if let Some(facade) = facade {
        return doubles::call(&facade, name, args).map(Some);
    }
    match (name, args) {
        ("set", [disk, given]) if doubles::target(given) != *given => return static_call(name, &[disk.clone(), doubles::target(given)]),
        ("set", [disk, double]) if ["put", "putFileAs", "get", "exists", "size", "delete", "files", "allFiles"].iter().any(|method| doubles::expects(double, method)) => {
            let disk = string(disk)?;
            if !is_set(&disk) {
                let said = if doubles::expects(double, "getConfig") { doubles::call(double, "getConfig", &[])? } else { Bool(true) };
                return Err(again_with(&format!("{DOUBLED}{disk}"), said));
            }
            set_property(double, "taken", Bool(true));
            DOUBLES.with_borrow_mut(|doubles| {
                doubles.disks.retain(|(name, _)| *name != disk);
                doubles.disks.push((disk, double.clone()));
            });
            Ok(Some(Null))
        }
        ("fake", _) => {
            let disk = args.first().filter(|disk| **disk != Null).map(string).transpose()?;
            // A folder of the framework has no address of its own to give; a bucket does.
            if let Some(options @ Array(given)) = args.get(1).filter(|options| **options != Array(Vec::new())) {
                let name = named(disk.as_deref());
                if args.len() > 2 || !matches!(&given[..], [(option, Text(_))] if *option == text("url")) {
                    return Ok(None);
                }
                if !is_set(&name) {
                    return Err(again_with(&format!("{DOUBLED}{name}"), options.clone()));
                }
            }
            let Some(folder) = folder(disk.as_deref())? else { return Ok(None) };
            std::fs::remove_dir_all(&folder)?;
            std::fs::create_dir_all(&folder)?;
            Ok(Some(array!["__disk" => named(disk.as_deref()).as_str()]))
        }
        ("disk", [] | [_]) => {
            let disk = args.first().filter(|disk| **disk != Null).map(string).transpose()?;
            Ok(set(&named(disk.as_deref())))
        }
        _ => match set(&named(None)) {
            Some(double) => doubles::call(&double, name, args).map(Some),
            None => Ok(None),
        },
    }
}

fn set(disk: &str) -> Option<Value> {
    DOUBLES.with_borrow(|doubles| doubles.disks.iter().find(|(name, _)| name == disk).map(|(_, double)| double.clone()))
}

/// The exception that the double threw, when the application passes on what the disk said.
pub fn thrown_by(error: &laravel::Error) -> Option<Value> {
    // What it wraps with a message of its own is another exception.
    if !["can't ", "the storage backend failed"].iter().any(|own| error.to_string().starts_with(own)) {
        return None;
    }
    let said = format!("{error:#}");
    let number = said.split_once(MARK)?.1;
    let number: usize = number[..number.find(':')?].parse().ok()?;
    DOUBLES.with_borrow(|doubles| doubles.thrown.get(number).cloned())
}

// --- The bucket ------------------------------------------------------------------------

struct Asked {
    method: String,
    disk: String,
    key: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Asked {
    fn query(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str())
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str())
    }
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    /// The size of the file, which the answer to HEAD says without its contents.
    size: usize,
    body: Vec<u8>,
}

impl Reply {
    fn of(body: Vec<u8>) -> Self {
        Self { status: 200, headers: Vec::new(), size: body.len(), body }
    }

    fn error(status: u16, code: &str, message: &str) -> Self {
        let body = format!("<Error><Code>{code}</Code><Message>{}</Message></Error>", escaped(message));
        Self { status, ..Self::of(body.into_bytes()) }
    }

    fn missing() -> Self {
        Self::error(404, "NoSuchKey", "The file doesn't exist.")
    }

    /// A method of the double that gives false where PHP gives true.
    fn refused() -> Self {
        Self::error(403, "AccessDenied", "The double of the test gave false.")
    }
}

fn escaped(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn encoded(value: &str) -> String {
    value.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn decoded(value: &str) -> String {
    url_decode(&value.replace('+', "%2B"))
}

/// The port of the buckets of every case of this binary.
fn port() -> std::io::Result<u16> {
    static PORT: OnceLock<u16> = OnceLock::new();
    if let Some(port) = PORT.get() {
        return Ok(*port);
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let own = listener.local_addr()?.port();
    if PORT.set(own).is_ok() {
        let runtime = &*super::RUNTIME;
        let _guard = runtime.enter();
        let listener = tokio::net::TcpListener::from_std(listener)?;
        runtime.spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                tokio::spawn(serve(client));
            }
        });
    }
    Ok(*PORT.get().unwrap_or(&own))
}

/// One request of a connection, which ends with its answer.
async fn serve(mut client: tokio::net::TcpStream) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut read = Vec::new();
    let end = loop {
        if let Some(at) = read.windows(4).position(|part| part == b"\r\n\r\n") {
            break at;
        }
        if client.read_buf(&mut read).await? == 0 {
            return Ok(());
        }
    };
    let head = String::from_utf8_lossy(&read[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, target) = (first.next().unwrap_or_default().to_owned(), first.next().unwrap_or_default().to_owned());
    let headers: Vec<(String, String)> = lines.filter_map(|line| line.split_once(':')).map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned())).collect();
    let length = headers.iter().find(|(name, _)| name == "content-length").and_then(|(_, value)| value.parse().ok()).unwrap_or(0);
    let mut body = read.split_off(end + 4);
    while body.len() < length {
        if client.read_buf(&mut body).await? == 0 {
            return Ok(());
        }
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let query = query.split('&').filter(|part| !part.is_empty()).map(|part| part.split_once('=').unwrap_or((part, ""))).map(|(name, value)| (decoded(name), decoded(value))).collect();
    // The number of the application, the disk, its bucket and the file.
    let mut parts = path.trim_start_matches('/').splitn(4, '/');
    let number: u64 = parts.next().and_then(|number| number.parse().ok()).unwrap_or(0);
    let disk = decoded(parts.next().unwrap_or_default());
    let key = decoded(parts.nth(1).unwrap_or_default());
    let is_head = method == "HEAD";
    let asked = Asked { method, disk, key, query, headers, body };
    let case = CASES.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|cases| cases.get(&number).cloned());
    let reply = asks::on_case(&case, "a double of a disk", move || doubles::for_application(|| answer(&asked)).map_err(|error| error.to_string()))
        .unwrap_or_else(|why| Reply::error(403, "AccessDenied", &why));
    let mut said = format!("HTTP/1.1 {} -\r\nconnection: close\r\ncontent-length: {}\r\n", reply.status, reply.size);
    for (name, value) in &reply.headers {
        said.push_str(&format!("{name}: {value}\r\n"));
    }
    said.push_str("\r\n");
    client.write_all(said.as_bytes()).await?;
    if !is_head {
        client.write_all(&reply.body).await?;
    }
    client.shutdown().await
}

/// What the disk says, on the thread of the case.
fn answer(asked: &Asked) -> Result<Reply> {
    if asked.query("uploads").is_some() || asked.query("uploadId").is_some() || asked.header("x-amz-copy-source").is_some() {
        return Err("needs PHP (a double of a disk that gets a file in parts, or a copy of another one)".into());
    }
    let answered = catching(|| match double_of(&asked.disk)? {
        Some(double) => by_double(&double, asked),
        None => by_folder(&folder(Some(&asked.disk))?.ok_or("the folder of a disk")?, asked),
    });
    let error = match answered {
        Ok(reply) => return Ok(reply),
        Err(error) => error,
    };
    let Some(thrown) = error.downcast_ref::<ServiceException>() else { return Err(error) };
    let number = DOUBLES.with_borrow_mut(|doubles| {
        doubles.thrown.push(super::language::caught(thrown));
        doubles.thrown.len() - 1
    });
    Ok(Reply::error(403, "AccessDenied", &format!("{MARK}{number}: {}", string(&thrown.message).unwrap_or_default())))
}

/// `Storage::disk($name)`, whose methods the application calls: none while the test has put no double there.
fn double_of(disk: &str) -> Result<Option<Value>> {
    let Some(facade) = DOUBLES.with_borrow(|doubles| doubles.facade.clone()) else { return Ok(set(disk)) };
    if disk == named(None) && !doubles::expects(&facade, "disk") {
        return Ok(Some(facade));
    }
    let given = doubles::call(&facade, "disk", &[text(disk)])?;
    if doubles::is_double(&given) {
        return Ok(Some(given));
    }
    Err("needs PHP (a double of Storage whose disk() gives something else than a double)".into())
}

fn by_double(double: &Value, asked: &Asked) -> Result<Reply> {
    // The first of the methods that the double expects, or the one that it then refuses.
    let one_of = |methods: &[&'static str]| methods.iter().find(|method| doubles::expects(double, method)).copied().unwrap_or(methods[0]);
    let done = |answer: Value| if answer.truthy() { Reply::of(Vec::new()) } else { Reply::refused() };
    let path = text(&asked.key);
    Ok(match asked.method.as_str() {
        "HEAD" => {
            let method = one_of(&["exists", "fileExists", "missing", "size"]);
            let said = doubles::call(double, method, std::slice::from_ref(&path))?;
            if method == "exists" && !said.truthy() {
                DOUBLES.with_borrow_mut(|doubles| doubles.missing.push((double.clone(), asked.key.clone())));
            }
            let size = match method {
                "size" => said,
                _ if said.truthy() == (method == "missing") => return Ok(Reply::missing()),
                _ if doubles::expects(double, "size") => doubles::call(double, "size", std::slice::from_ref(&path))?,
                _ => Int(0),
            };
            Reply { size: usize::try_from(int_of(&size)?)?, ..Reply::of(Vec::new()) }
        }
        "GET" if !asked.key.is_empty() => match doubles::call(double, "get", &[path])? {
            Null => Reply::missing(),
            contents => Reply::of(bytes(&contents)?),
        },
        "GET" => {
            let folder = asked.query("prefix").unwrap_or_default().trim_end_matches('/');
            let of_folder = if folder.is_empty() { Vec::new() } else { vec![text(folder)] };
            if asked.query("max-keys") == Some("1") {
                // PHP's exists() is of files and folders: its false said of this folder, too, that it isn't there.
                let is_told = !doubles::expects(double, "directoryExists")
                    && DOUBLES.with_borrow(|doubles| doubles.missing.iter().any(|(own, key)| own == double && key == folder));
                if is_told {
                    return Ok(listing(&[], &[]));
                }
                let is_there = doubles::call(double, "directoryExists", &of_folder)?.truthy();
                return Ok(listing(&if is_there { vec![format!("{folder}/-")] } else { Vec::new() }, &[]));
            }
            let method = match asked.query("delimiter") {
                Some(_) if doubles::expects(double, "files") && doubles::expects(double, "directories") => return Err("needs PHP (a double of a disk that lists its files and its folders)".into()),
                Some(_) => one_of(&["files", "directories"]),
                None => one_of(&["allFiles", "files", "deleteDirectory"]),
            };
            let said = doubles::call(double, method, &of_folder)?;
            if method == "deleteDirectory" {
                return Ok(if said.truthy() { listing(&[], &[]) } else { Reply::refused() });
            }
            let paths = array_items(data::objects::opened(&said)).iter().map(|(_, path)| string(path)).collect::<Result<Vec<_>>>()?;
            if method == "directories" { listing(&[], &paths) } else { listing(&paths, &[]) }
        }
        "PUT" if asked.key.ends_with('/') => done(doubles::call(double, "makeDirectory", &[text(asked.key.trim_end_matches('/'))])?),
        "PUT" => {
            let contents = Text(asked.body.clone());
            if one_of(&["put", "putFileAs"]) == "put" {
                return Ok(done(doubles::call(double, "put", &[path, contents])?));
            }
            let (folder, name) = asked.key.rsplit_once('/').unwrap_or(("", &asked.key));
            match doubles::call(double, "putFileAs", &[text(folder), contents, text(name)])? {
                Text(at) if at != asked.key.as_bytes() => return Err("needs PHP (a double of a disk that keeps a file where it wasn't told to)".into()),
                said => done(said),
            }
        }
        "DELETE" => done(doubles::call(double, "delete", &[path])?),
        "POST" => {
            let keys = deleted(&asked.body);
            let given = Array(keys.iter().enumerate().map(|(at, key)| (Int(at as i64), text(key))).collect());
            if doubles::call(double, "delete", &[given])?.truthy() {
                return Ok(Reply::of(b"<DeleteResult></DeleteResult>".to_vec()));
            }
            // PHP's false says of no file which one it was.
            let errors: String = keys.iter().map(|key| format!("<Error><Key>{}</Key><Code>AccessDenied</Code><Message>The double of the test gave false.</Message></Error>", escaped(key))).collect();
            Reply::of(format!("<DeleteResult>{errors}</DeleteResult>").into_bytes())
        }
        method => return Err(format!("needs PHP ({method} to a double of a disk)").into()),
    })
}

fn bytes(contents: &Value) -> Result<Vec<u8>> {
    Ok(if let Text(contents) = contents { contents.clone() } else { string(contents)?.into_bytes() })
}

/// The files that a request to delete several names.
fn deleted(body: &[u8]) -> Vec<String> {
    let xml = String::from_utf8_lossy(body);
    let plain = |key: &str| key.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&");
    xml.split("<Key>").skip(1).filter_map(|rest| rest.split_once("</Key>")).map(|(key, _)| plain(key)).collect()
}

fn listing(files: &[String], folders: &[String]) -> Reply {
    let files: String = files.iter().map(|path| format!("<Contents><Key>{}</Key></Contents>", escaped(path))).collect();
    let folders: String = folders.iter().map(|path| format!("<CommonPrefixes><Prefix>{}/</Prefix></CommonPrefixes>", escaped(path))).collect();
    Reply::of(format!("<ListBucketResult>{files}{folders}</ListBucketResult>").into_bytes())
}

/// The disk before its double: the files of a folder.
fn by_folder(root: &std::path::Path, asked: &Asked) -> Result<Reply> {
    use std::fs;
    fn walk(root: &std::path::Path, folder: &std::path::Path, found: &mut Vec<String>) -> Result<()> {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(root, &path, found)?;
            } else {
                found.push(path.strip_prefix(root)?.to_string_lossy().into_owned());
            }
        }
        Ok(())
    }
    let remove = |key: &str| match fs::remove_file(root.join(key)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => std::io::Result::Ok(()),
    };
    let file = root.join(&asked.key);
    Ok(match asked.method.as_str() {
        "HEAD" | "GET" if !asked.key.is_empty() => {
            if !file.is_file() {
                return Ok(Reply::missing());
            }
            let changed = laravel::time::Timestamp::try_from(fs::metadata(&file)?.modified()?)?;
            let mut reply = Reply::of(fs::read(&file)?);
            reply.headers = vec![("etag", "\"file\"".to_owned()), ("last-modified", changed.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())];
            let range = asked.header("range").and_then(|range| range.strip_prefix("bytes=")?.split_once('-'));
            if let Some((start, end)) = range.and_then(|(start, end)| Some((start.parse::<usize>().ok()?, end.parse::<usize>().ok()?))) {
                if let Some(part) = reply.body.get(start..=end).map(<[u8]>::to_vec) {
                    reply.headers.push(("content-range", format!("bytes {start}-{end}/{}", reply.size)));
                    reply.status = 206;
                    reply.size = part.len();
                    reply.body = part;
                }
            }
            reply
        }
        "GET" => {
            let prefix = asked.query("prefix").unwrap_or_default();
            let mut files = Vec::new();
            walk(root, root, &mut files)?;
            files.retain(|path| path.starts_with(prefix));
            files.sort();
            let mut folders = Vec::new();
            if asked.query("delimiter").is_some() {
                files.retain(|path| match path[prefix.len()..].split_once('/') {
                    None => true,
                    Some((folder, _)) => {
                        folders.push(format!("{prefix}{folder}"));
                        false
                    }
                });
                folders.dedup();
            }
            listing(&files, &folders)
        }
        "PUT" if asked.key.ends_with('/') => {
            fs::create_dir_all(&file)?;
            Reply::of(Vec::new())
        }
        "PUT" => {
            fs::create_dir_all(file.parent().ok_or("a path of a file")?)?;
            fs::write(&file, &asked.body)?;
            Reply::of(Vec::new())
        }
        "DELETE" => {
            remove(&asked.key)?;
            Reply::of(Vec::new())
        }
        "POST" => {
            for key in deleted(&asked.body) {
                remove(&key)?;
            }
            Reply::of(b"<DeleteResult></DeleteResult>".to_vec())
        }
        method => return Err(format!("needs PHP ({method} to a disk of the test)").into()),
    })
}
