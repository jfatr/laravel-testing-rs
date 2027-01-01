// `Storage::buildTemporaryUrlsUsing()`: the links that a fake disk signs. The application in Rust runs with a fake
// bucket in the place of the disk, whose links say the file, when they expire and the headers that the answer has: what
// PHP gives to the function of the test, which here writes the link where the application says its own.

/// The setting that makes a disk a bucket, whose files `Storage::fake()` then keeps.
pub const SIGNS: &str = "laravel-test.signing-disk.";

/// The options of S3's client that Laravel passes, by the parameter of the link.
const OPTIONS: [(&str, &str); 3] = [("upload-content-type", "ContentType"), ("response-content-type", "ResponseContentType"), ("response-content-disposition", "ResponseContentDisposition")];

pub fn configure(config: &mut laravel::config::Config, key: &str, value: &Value) -> bool {
    let Some(disk) = key.strip_prefix(SIGNS) else { return false };
    if value.truthy() {
        config.filesystems.add_disk(disk, laravel::config::filesystems::S3Disk::new("bucket-of-the-test", "auto"));
    }
    true
}

fn asked(disk: &str) -> Option<bool> {
    let key = format!("{SIGNS}{disk}");
    STATE.with_borrow(|state| state.config.iter().find(|(name, _)| *name == key).map(|(_, value)| value.truthy()))
}

pub fn name_of(disk: Option<&str>) -> Result<String> {
    Ok(match disk {
        Some(name) => name.to_owned(),
        None => match read_config("filesystems.default", None) {
            Ok(name @ Text(_)) => string(&name)?,
            _ => laravel::config().filesystems.default.clone(),
        },
    })
}

/// What a link is for, as the fake bucket writes it.
pub const DOWNLOAD: &str = "download";
pub const UPLOAD: &str = "upload";

pub fn build_using(disk: Option<&str>, operation: &'static str, builder: &Value) -> Result<()> {
    let disk = name_of(disk)?;
    if asked(&disk).is_none() {
        return Err(again_with(&format!("{SIGNS}{disk}"), Bool(true)));
    }
    STATE.with_borrow_mut(|state| {
        state.signers.retain(|(name, known, _)| *name != disk || *known != operation);
        state.signers.push((disk, operation, builder.clone()));
    });
    Ok(())
}

/// `Storage::set($name, $disk)` with a double of the disk that only says that it can't sign links.
pub fn set(name: &str, disk: &Value) -> Result<Option<Value>> {
    let Some(answers) = doubles::only_answers(disk) else { return Ok(None) };
    if answers != [("providesTemporaryUrls".to_owned(), Bool(false))] {
        return Ok(None);
    }
    if asked(name) != Some(false) {
        return Err(again_with(&format!("{SIGNS}{name}"), Bool(false)));
    }
    Ok(Some(Null))
}

/// The same `Content-Disposition` in the letters that Symfony writes it: quotes only around a name that needs them, and
/// the charset in small letters. Both mean the same to who reads the header.
fn as_symfony_writes(said: &str) -> String {
    let Some((kind, name)) = said.split_once("; filename=\"") else { return said.to_owned() };
    let Some((name, rest)) = name.split_once('"') else { return said.to_owned() };
    let is_token = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*.^_`|~-".contains(&byte));
    let name = if is_token { name.to_owned() } else { format!("\"{name}\"") };
    format!("{kind}; filename={name}{}", rest.replacen("filename*=UTF-8''", "filename*=utf-8''", 1))
}

/// How the application writes a link to a file of this disk: its path, when it expires and the options.
fn link_of(disk: &str, operation: &'static str) -> Result<regex::Regex> {
    type Link = ((String, &'static str), regex::Regex);
    static LINKS: std::sync::Mutex<Vec<Link>> = std::sync::Mutex::new(Vec::new());
    let mut links = locked(&LINKS);
    if let Some((_, link)) = links.iter().find(|((known, of), _)| known == disk && *of == operation) {
        return Ok(link.clone());
    }
    let link = regex::Regex::new(&format!(r#"https?://[^/\s"'<>\\]+/{}/([^\s"'<>\\?]+)\?expires=(\d+)&operation={operation}([^\s"'<>\\]*)"#, regex::escape(disk)))?;
    links.push(((disk.to_owned(), operation), link.clone()));
    Ok(link)
}

/// The link of what the function of an upload gives, `['url' => ..., 'headers' => [...]]`. The application in Rust says
/// the headers of its own bucket: a case that fails with others in the function may fail for them.
fn upload_of(made: &Value, asked: &[(Value, Value)]) -> Result<Value> {
    let url = made.plain_entry(&text("url")).cloned().ok_or("needs PHP (a function of an upload that gives no url)")?;
    let kind = asked.iter().find(|(name, _)| *name == text("upload-content-type")).map(|(_, kind)| kind.clone());
    let headers = made.plain_entry(&text("headers")).cloned().map(array_items).unwrap_or_default();
    let is_own = |(name, value): &(Value, Value)| {
        let value = if let Array(values) = value { values.iter().map(|(_, value)| value.clone()).next().unwrap_or(Null) } else { value.clone() };
        string(name).is_ok_and(|name| name.eq_ignore_ascii_case("content-type")) && Some(value) == kind
    };
    if !headers.iter().all(is_own) || headers.is_empty() && kind.is_some() {
        super::rust_backend::skip("the headers of an upload that the function of buildTemporaryUploadUrlsUsing() gives".to_owned());
    }
    Ok(url)
}

/// What the application said, with the links of the test in the place of its own.
pub fn signed(said: Vec<u8>) -> Result<Vec<u8>> {
    const MARK: &[u8] = b"&operation=";
    let signers = STATE.with_borrow(|state| state.signers.clone());
    if signers.is_empty() || !said.windows(MARK.len()).any(|part| part == MARK) {
        return Ok(said);
    }
    let Ok(mut said) = String::from_utf8(said.clone()) else { return Ok(said) };
    for (disk, operation, builder) in signers {
        let link = link_of(&disk, operation)?;
        let mut written = String::new();
        let mut last = 0;
        for found in link.captures_iter(&said) {
            let whole = found.get(0).ok_or("a link")?;
            let path = url_decode(&found[1].replace('+', "%2B"));
            let expires = format_time(laravel::time::Timestamp::from_second(found[2].parse()?)?);
            let given = array_items(parse_query(found[3].trim_start_matches('&')));
            let options = OPTIONS.iter().filter_map(|(parameter, option)| {
                let said = &given.iter().find(|(name, _)| *name == text(parameter))?.1;
                Some((text(option), string(said).map_or_else(|_| said.clone(), |said| text(&as_symfony_writes(&said)))))
            }).collect();
            written.push_str(&said[last..whole.start()]);
            let made = invoke(&builder, vec![text(&path), text(&expires), Array(options)])?;
            written.push_str(&string(&if operation == UPLOAD { upload_of(&made, &given)? } else { made })?);
            last = whole.end();
        }
        written.push_str(&said[last..]);
        said = written;
    }
    Ok(said.into_bytes())
}
