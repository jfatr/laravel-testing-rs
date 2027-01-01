// The keys and the certificates that a test makes with PHP's functions of OpenSSL, made by the `openssl` command of the
// machine. The answers are those of PHP without a configuration of its own: a request has only the names that it is given,
// and a certificate no extensions.

const KEY: &str = "OpenSSLAsymmetricKey";
const REQUEST: &str = "OpenSSLCertificateSigningRequest";
const CERTIFICATE: &str = "OpenSSLCertificate";

/// `OPENSSL_KEYTYPE_RSA` and `OPENSSL_KEYTYPE_EC`.
const RSA: i64 = 0;
const EC: i64 = 3;

/// The long names of a request as OpenSSL knows them, with the short ones that a certificate says.
const NAMES: [(&str, &str); 11] = [
    ("commonName", "CN"),
    ("countryName", "C"),
    ("emailAddress", "emailAddress"),
    ("givenName", "GN"),
    ("localityName", "L"),
    ("organizationName", "O"),
    ("organizationalUnitName", "OU"),
    ("serialNumber", "serialNumber"),
    ("stateOrProvinceName", "ST"),
    ("surname", "SN"),
    ("title", "title"),
];

/// A folder for the files of one command, which goes with it: a private key doesn't stay on the disk, and only this user reads
/// it meanwhile.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new() -> Result<Self> {
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let number = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("laravel-test-openssl-{}-{number}", std::process::id()));
        let mut folder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(&path)?;
        Ok(Self(path))
    }

    fn file(&self, name: &str, content: &[u8]) -> Result<String> {
        let path = self.0.join(name);
        std::fs::write(&path, content)?;
        Ok(path.to_string_lossy().into_owned())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the command writes, or nothing when it refuses.
fn run(args: &[&str], input: &[u8], password: Option<&str>) -> Result<std::result::Result<Vec<u8>, String>> {
    use std::io::Write;
    let mut child = std::process::Command::new("openssl")
        .args(args)
        .envs(password.map(|password| ("LARAVEL_TEST_PASSWORD", password)))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("needs PHP (openssl_*() without the `openssl` command: {error})"))?;
    // One that refuses may close its input before it has read it all.
    let _ = child.stdin.take().map(|mut stdin| stdin.write_all(input));
    let done = child.wait_with_output()?;
    Ok(if done.status.success() { Ok(done.stdout) } else { Err(String::from_utf8_lossy(&done.stderr).trim().to_owned()) })
}

/// What a command that has no reason to refuse writes.
fn sure(args: &[&str], input: &[u8], password: Option<&str>) -> Result<Vec<u8>> {
    run(args, input, password)?.map_err(|error| format!("needs PHP (openssl {}: {})", args[0], error.lines().next().unwrap_or_default()).into())
}

fn pem_of(value: &Value, class: &str) -> Option<String> {
    let (found, properties) = plain_object(value)?;
    (found == class).then(|| properties.into_iter().find(|(name, _)| name == "pem").and_then(|(_, pem)| string(&pem).ok())).flatten()
}

fn made(class: &str, pem: &str) -> Value {
    object(class, vec![("pem".into(), text(pem))])
}

fn written(pem: Vec<u8>) -> String {
    String::from_utf8_lossy(&pem).into_owned()
}

fn is_public(pem: &str) -> bool {
    pem.contains("PUBLIC KEY-----")
}

/// The key of an argument that is one, or its text.
fn key_of(value: &Value) -> Result<Option<String>> {
    if let Some(pem) = pem_of(value, KEY) {
        return Ok(Some(pem));
    }
    if let Text(pem) = value {
        return key_in(&String::from_utf8_lossy(pem), None, false);
    }
    Err(format!("needs PHP (a key given as {})", shown(value)).into())
}

/// The key that a text has, as OpenSSL writes it.
fn key_in(pem: &str, password: Option<&str>, public: bool) -> Result<Option<String>> {
    if pem.starts_with("file://") {
        return Err("needs PHP (a key in a file)".into());
    }
    let mut args = vec!["pkey"];
    if password.is_some() {
        args.extend(["-passin", "env:LARAVEL_TEST_PASSWORD"]);
    } else if pem.contains("ENCRYPTED") {
        // The command would ask for the password at the terminal.
        return Ok(None);
    }
    if public || is_public(pem) {
        args.extend(["-pubin", "-pubout"]);
    }
    Ok(run(&args, pem.as_bytes(), password)?.ok().map(written))
}

/// The public key of a certificate, or the one that the argument is. None for a private one.
fn public_of(value: &Value) -> Result<Option<String>> {
    if let Some(pem) = pem_of(value, KEY) {
        return Ok(Some(pem).filter(|pem| is_public(pem)));
    }
    match value {
        Text(pem) if !String::from_utf8_lossy(pem).contains("-----BEGIN CERTIFICATE") => key_in(&String::from_utf8_lossy(pem), None, true),
        _ => match certificate_of(value)? {
            Some(pem) => Ok(run(&["x509", "-noout", "-pubkey"], pem.as_bytes(), None)?.ok().map(written)),
            None => Ok(None),
        },
    }
}

fn certificate_of(value: &Value) -> Result<Option<String>> {
    if let Some(pem) = pem_of(value, CERTIFICATE) {
        return Ok(Some(pem));
    }
    match value {
        Text(pem) if pem.starts_with(b"file://") => Err("needs PHP (a certificate in a file)".into()),
        Text(pem) => Ok(run(&["x509"], pem, None)?.ok().map(written)),
        _ => Err(format!("needs PHP (a certificate given as {})", shown(value)).into()),
    }
}

fn option(options: Option<&Value>, name: &str) -> Value {
    options.and_then(|options| options.plain_entry(&text(name))).cloned().unwrap_or(Null)
}

fn only(options: Option<&Value>, known: &[&str]) -> Result<()> {
    match options {
        None | Some(Null) => Ok(()),
        Some(Array(options)) => match options.iter().find(|(name, _)| !string(name).is_ok_and(|name| known.contains(&name.as_str()))) {
            Some((name, _)) => Err(format!("needs PHP (openssl_*() with the option {})", shown(name)).into()),
            None => Ok(()),
        },
        Some(other) => Err(format!("needs PHP (openssl_*() with {})", shown(other)).into()),
    }
}

fn new_key(options: Option<&Value>) -> Result<Value> {
    only(options, &["private_key_bits", "private_key_type", "curve_name", "digest_alg"])?;
    let kind = match option(options, "private_key_type") {
        Null => RSA,
        kind => int_of(&kind)?,
    };
    let pem = match kind {
        RSA => {
            let bits = match option(options, "private_key_bits") {
                Null => 2048,
                bits => int_of(&bits)?,
            };
            sure(&["genpkey", "-algorithm", "RSA", "-pkeyopt", &format!("rsa_keygen_bits:{bits}")], b"", None)?
        }
        EC => {
            let curve = string(&option(options, "curve_name"))?;
            sure(&["genpkey", "-algorithm", "EC", "-pkeyopt", &format!("ec_paramgen_curve:{curve}"), "-pkeyopt", "ec_param_enc:named_curve"], b"", None)?
        }
        _ => return Err("needs PHP (openssl_pkey_new() of a key that is neither RSA nor EC)".into()),
    };
    Ok(made(KEY, &written(pem)))
}

fn details(key: &Value) -> Result<Value> {
    let Some(pem) = pem_of(key, KEY) else { return Err(format!("needs PHP (openssl_pkey_get_details() of {})", shown(key)).into()) };
    let public = if is_public(&pem) { pem } else { written(sure(&["pkey", "-pubout"], pem.as_bytes(), None)?) };
    let said = written(sure(&["pkey", "-pubin", "-text", "-noout"], public.as_bytes(), None)?);
    let bits = said.split_once("Public-Key: (").and_then(|(_, rest)| rest.split_once(" bit")).and_then(|(bits, _)| bits.parse().ok()).ok_or("needs PHP (the bits of a key)")?;
    let is_rsa = said.contains("Modulus:");
    // The numbers of the key are only of PHP: whoever reads one gets a value that says so.
    let numbers = object("the numbers of a key, which only PHP reads", Vec::new());
    Ok(array!["bits" => Int(bits), "key" => text(&public), if is_rsa { "rsa" } else { "ec" } => numbers, "type" => Int(if is_rsa { RSA } else { EC })])
}

/// A digest of the options, by the name that the command gives it.
fn digest(options: Option<&Value>) -> Result<String> {
    Ok(match option(options, "digest_alg") {
        Null => "-sha256".to_owned(),
        name => format!("-{}", string(&name)?.to_ascii_lowercase()),
    })
}

fn request(names: &Value, key: &Value, options: Option<&Value>) -> Result<Value> {
    only(options, &["digest_alg"])?;
    let Some(key) = pem_of(key, KEY) else { return Err("needs PHP (openssl_csr_new() without a key)".into()) };
    let mut config = "[req]\nprompt = no\nutf8 = yes\nstring_mask = utf8only\ndistinguished_name = names\n[names]\n".to_owned();
    for (name, value) in array_items(names.clone()) {
        let name = string(&name)?;
        let Some((name, _)) = NAMES.iter().find(|(long, short)| *long == name || *short == name) else {
            return Err(format!("needs PHP (openssl_csr_new() with the name {name})").into());
        };
        let Text(value) = value else { return Err(format!("needs PHP (openssl_csr_new() with {} as {name})", shown(&value)).into()) };
        let value = String::from_utf8(value).map_err(|_| "needs PHP (openssl_csr_new() with a name that is not UTF-8)")?;
        if value.contains(['\n', '\r']) {
            return Err("needs PHP (openssl_csr_new() with a name of two lines)".into());
        }
        // A quoted value keeps its spaces, and only these mean something in it.
        let value = value.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
        config.push_str(&format!("{name} = \"{value}\"\n"));
    }
    let folder = Folder::new()?;
    let (config, key) = (folder.file("config", config.as_bytes())?, folder.file("key", key.as_bytes())?);
    let pem = sure(&["req", "-new", "-utf8", &digest(options)?, "-config", &config, "-key", &key], b"", None)?;
    Ok(made(REQUEST, &written(pem)))
}

fn signed(args: &[Value]) -> Result<Value> {
    let [request, issuer, key, days, rest @ ..] = args else { return Err("openssl_csr_sign() without its arguments".into()) };
    only(rest.first(), &["digest_alg"])?;
    let Some(request) = pem_of(request, REQUEST) else { return Err(format!("needs PHP (openssl_csr_sign() of {})", shown(request)).into()) };
    let Some(key) = key_of(key)? else { return Ok(Bool(false)) };
    let days = int_of(days)?;
    if days < 1 {
        return Err(format!("needs PHP (openssl_csr_sign() for {days} days)").into());
    }
    let (days, serial) = (days.to_string(), rest.get(1).map_or(Ok(0), int_of)?.to_string());
    let folder = Folder::new()?;
    let key = folder.file("key", key.as_bytes())?;
    let extensions = folder.file("extensions", b"[none]\nsubjectKeyIdentifier = none\nauthorityKeyIdentifier = none\n")?;
    let digest = digest(rest.first())?;
    let mut command = vec!["x509", "-req", &digest, "-days", &days, "-set_serial", &serial];
    let issuer = match issuer {
        Null => None,
        issuer => match certificate_of(issuer)? {
            Some(pem) => Some(folder.file("issuer", pem.as_bytes())?),
            None => return Ok(Bool(false)),
        },
    };
    match &issuer {
        Some(issuer) => command.extend(["-CA", issuer, "-CAkey", &key]),
        None => command.extend(["-signkey", &key]),
    }
    let bare = command.len();
    command.extend(["-extfile", &extensions, "-extensions", "none"]);
    let pem = match run(&command, request.as_bytes(), None)? {
        Ok(pem) => pem,
        // An older command adds none by itself, and doesn't know how to be told so.
        Err(_) => sure(&command[..bare], request.as_bytes(), None)?,
    };
    Ok(made(CERTIFICATE, &written(pem)))
}

/// The names of `-nameopt multiline`, by the short name that PHP says.
fn names_in(lines: &[&str]) -> Result<Value> {
    let mut names: Vec<(Value, Value)> = Vec::new();
    for line in lines {
        let Some((long, value)) = line.trim_start().split_once(" = ") else { continue };
        let long = long.trim_end();
        let short = NAMES.iter().find(|(name, _)| *name == long).map_or(long, |(_, short)| short);
        let (name, value) = (text(short), text(value));
        match names.iter_mut().find(|(known, _)| *known == name) {
            // Two of a name are a list.
            Some((_, Array(all))) => all.push((Int(all.len() as i64), value)),
            Some((_, first)) => *first = list![first.clone(), value],
            None => names.push((name, value)),
        }
    }
    Ok(Array(names))
}

fn parsed(pem: &str) -> Result<Value> {
    let ask = |args: &[&str]| sure(&[&["x509", "-noout"], args].concat(), pem.as_bytes(), None).map(written);
    let of = |what: &str| -> Result<Value> {
        let said = ask(&[what, "-nameopt", "multiline,utf8,-esc_msb"])?;
        names_in(&said.lines().skip(1).collect::<Vec<_>>())
    };
    let hex = ask(&["-serial"])?;
    let hex = hex.trim().trim_start_matches("serial=").to_owned();
    // PHP writes a number of less than 128 bits, and the others as they are in hexadecimal.
    let serial = i128::from_str_radix(&hex, 16).map_or_else(|_| format!("0x{hex}"), |serial| serial.to_string());
    let dates = ask(&["-dates", "-dateopt", "iso_8601"])?;
    let date = |name: &str| -> Result<i64> {
        let said = dates.lines().find_map(|line| line.strip_prefix(name)).ok_or("needs PHP (the dates of a certificate)")?;
        let moment: laravel::time::Timestamp = said.trim().replace(' ', "T").parse()?;
        Ok(moment.as_second())
    };
    let only_php = || object("what only PHP says of a certificate", Vec::new());
    Ok(array![
        "name" => only_php(),
        "subject" => of("-subject")?,
        "hash" => text(ask(&["-subject_hash"])?.trim()),
        "issuer" => of("-issuer")?,
        "version" => only_php(),
        "serialNumber" => text(&serial),
        "serialNumberHex" => text(&hex),
        "validFrom" => only_php(),
        "validTo" => only_php(),
        "validFrom_time_t" => Int(date("notBefore=")?),
        "validTo_time_t" => Int(date("notAfter=")?),
        "signatureTypeSN" => only_php(),
        "signatureTypeLN" => only_php(),
        "signatureTypeNID" => only_php(),
        "purposes" => only_php(),
        "extensions" => only_php()
    ])
}

fn bundle(certificate: &Value, key: &Value, password: &Value, options: Option<&Value>) -> Result<Option<Vec<u8>>> {
    only(options, &["friendly_name"])?;
    let (Some(certificate), Some(key)) = (certificate_of(certificate)?, key_of(key)?) else { return Ok(None) };
    let folder = Folder::new()?;
    let (certificate, key) = (folder.file("certificate", certificate.as_bytes())?, folder.file("key", key.as_bytes())?);
    let mut command = vec!["pkcs12", "-export", "-in", &certificate, "-inkey", &key, "-passout", "env:LARAVEL_TEST_PASSWORD"];
    let name = option(options, "friendly_name");
    let name = if name == Null { String::new() } else { string(&name)? };
    if !name.is_empty() {
        command.extend(["-name", &name]);
    }
    // A key that isn't the one of the certificate has no bundle.
    Ok(run(&command, b"", Some(&string(password)?))?.ok())
}

/// `OPENSSL_CMS_DETACHED` and `OPENSSL_CMS_BINARY`.
const DETACHED: i64 = 64;
const BINARY: i64 = 128;

/// The signature of a file by `openssl_cms_sign()`, which it writes in another one.
fn cms(content: &Value, signature: &Value, certificate: &Value, key: &Value, form: &str, flags: i64, others: Option<&Value>) -> Result<Value> {
    let (Some(certificate), Some(key)) = (certificate_of(certificate)?, key_of(key)?) else { return Ok(Bool(false)) };
    let content = string(content)?;
    let folder = Folder::new()?;
    let (certificate, key) = (folder.file("certificate", certificate.as_bytes())?, folder.file("key", key.as_bytes())?);
    let others = others.filter(|others| **others != Null).map(string).transpose()?;
    let mut command = vec!["cms", "-sign", "-binary", "-in", &content, "-signer", &certificate, "-inkey", &key, "-outform", form];
    if flags & DETACHED == 0 {
        command.push("-nodetach");
    }
    if let Some(others) = &others {
        command.extend(["-certfile", others]);
    }
    // A file that isn't there is what PHP refuses too. What else a command refuses depends on which one it is.
    if std::iter::once(&content).chain(&others).any(|file| std::fs::read(file).is_err()) {
        return Ok(Bool(false));
    }
    super::write_file(signature, &sure(&command, b"", None)?, "openssl_cms_sign()")?;
    Ok(Bool(true))
}

fn unbundled(bundle: &Value, password: &Value) -> Result<Option<Value>> {
    let folder = Folder::new()?;
    let (file, password) = (folder.file("bundle", &bytes_of(bundle)?)?, string(password)?);
    let read = |what: &[&str]| run(&[&["pkcs12", "-in", &file, "-passin", "env:LARAVEL_TEST_PASSWORD"], what].concat(), b"", Some(&password));
    let Ok(certificate) = read(&["-clcerts", "-nokeys"])? else { return Ok(None) };
    let Ok(key) = read(&["-nocerts", "-nodes"])? else { return Ok(None) };
    let others = read(&["-cacerts", "-nokeys"])?.unwrap_or_default();
    let mut found = Vec::new();
    // Around each there is what the bundle calls it.
    if certificate.windows(10).any(|part| part == b"-----BEGIN") {
        found.push((text("cert"), text(&written(sure(&["x509"], &certificate, None)?))));
    }
    if key.windows(10).any(|part| part == b"-----BEGIN") {
        found.push((text("pkey"), text(&written(sure(&["pkey"], &key, None)?))));
    }
    if others.windows(10).any(|part| part == b"-----BEGIN") {
        found.push((text("extracerts"), object("the other certificates of a bundle, which only PHP reads", Vec::new())));
    }
    Ok(Some(Array(found)))
}

/// `OPENSSL_ALGO_*`, by its number or by its name.
fn algorithm(given: Option<&Value>) -> Result<String> {
    Ok(match given {
        None | Some(Int(1)) => "-sha1".into(),
        Some(Int(7)) => "-sha256".into(),
        Some(Int(8)) => "-sha384".into(),
        Some(Int(9)) => "-sha512".into(),
        Some(Text(name)) => format!("-{}", String::from_utf8_lossy(name).to_ascii_lowercase()),
        Some(other) => return Err(format!("needs PHP (the algorithm {} of OpenSSL)", shown(other)).into()),
    })
}

/// What an Ed25519 private key in DER says before its 32 bytes.
const ED25519: [u8; 16] = [0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20];

/// The signatures of sodium, which are those of Ed25519: a secret key is its 32 bytes with the public ones after them, and
/// a pair is the secret key with the public one again.
fn sodium(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let last = |der: Vec<u8>| der[der.len() - 32..].to_vec();
    let sized = |value: &Value, size: usize| -> Result<Vec<u8>> {
        let bytes = bytes_of(value)?;
        // PHP throws a SodiumException, which no test asks for.
        if bytes.len() == size { Ok(bytes) } else { Err(format!("needs PHP ({name}() with {} bytes where it wants {size})", bytes.len()).into()) }
    };
    Ok(Some(match (name, args) {
        ("sodium_crypto_sign_keypair", []) => {
            let der = sure(&["genpkey", "-algorithm", "ed25519", "-outform", "DER"], &[], None)?;
            let public = last(sure(&["pkey", "-inform", "DER", "-pubout", "-outform", "DER"], &der, None)?);
            Text([last(der), public.clone(), public].concat())
        }
        ("sodium_crypto_sign_secretkey", [pair]) => Text(sized(pair, 96)?[..64].to_vec()),
        ("sodium_crypto_sign_publickey", [pair]) => Text(sized(pair, 96)?[64..].to_vec()),
        // The command of OpenSSL 3.0 can't sign empty data: that error says so, and the step is one for PHP.
        ("sodium_crypto_sign_detached", [data, key]) => {
            let folder = Folder::new()?;
            let key = folder.file("key", &[&ED25519, &sized(key, 64)?[..32]].concat())?;
            let data = folder.file("data", &bytes_of(data)?)?;
            Text(sure(&["pkeyutl", "-sign", "-rawin", "-keyform", "DER", "-inkey", &key, "-in", &data], &[], None)?)
        }
        _ => return Ok(None),
    }))
}

/// `FixtureCertificates`, by which a translated step makes its keys: the functions above by their name, where those that
/// write an argument answer with both.
pub(super) fn static_call(class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if short(class) != "FixtureCertificates" {
        return Ok(None);
    }
    Ok(match (name, args) {
        ("written", [key]) => Some(key.clone()),
        ("run", [operation, Array(args)]) => {
            let (operation, args) = (string(operation)?, args.iter().map(|(_, value)| value.clone()).collect::<Vec<_>>());
            if writes(&operation).is_some() {
                let (answer, written) = writing(&operation, &args)?;
                Some(Array(vec![(Int(0), answer), (Int(1), written.unwrap_or(Null))]))
            } else {
                function(&operation, &args)?
            }
        }
        _ => None,
    })
}

/// The functions that answer with a value.
pub(super) fn function(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let one = |pem: Option<String>, class: &str| pem.map_or(Bool(false), |pem| made(class, &pem));
    Ok(Some(match (name, args) {
        ("openssl_pkey_new", [] | [_]) => new_key(args.first())?,
        ("openssl_pkey_get_private" | "openssl_get_privatekey", [key, rest @ ..]) if rest.len() <= 1 => match key {
            Text(pem) => {
                let password = rest.first().filter(|password| **password != Null).map(string).transpose()?;
                let pem = String::from_utf8_lossy(pem);
                one(if is_public(&pem) { None } else { key_in(&pem, password.as_deref(), false)? }, KEY)
            }
            _ => one(key_of(key)?, KEY),
        },
        ("openssl_pkey_get_public" | "openssl_get_publickey", [key]) => one(public_of(key)?, KEY),
        ("openssl_pkey_get_details", [key]) => details(key)?,
        ("openssl_csr_new", [names, key, rest @ ..]) if rest.len() <= 1 => request(names, key, rest.first())?,
        ("openssl_csr_sign", [_, _, _, _, rest @ ..]) if rest.len() <= 2 => signed(args)?,
        ("openssl_x509_read", [certificate]) => one(certificate_of(certificate)?, CERTIFICATE),
        ("openssl_x509_parse", [certificate]) => certificate_of(certificate)?.map_or(Ok(Bool(false)), |pem| parsed(&pem))?,
        ("openssl_x509_check_private_key", [certificate, key]) => {
            let (Some(certificate), Some(key)) = (certificate_of(certificate)?, key_of(key)?) else { return Ok(Some(Bool(false))) };
            Bool(sure(&["x509", "-noout", "-pubkey"], certificate.as_bytes(), None)? == sure(&["pkey", "-pubout"], key.as_bytes(), None)?)
        }
        ("openssl_verify", [data, signature, key, rest @ ..]) if rest.len() <= 1 => {
            let Some(key) = public_of(key)? else { return Ok(Some(Bool(false))) };
            let folder = Folder::new()?;
            let (key, signature) = (folder.file("key", key.as_bytes())?, folder.file("signature", &bytes_of(signature)?)?);
            Int(run(&["dgst", &algorithm(rest.first())?, "-verify", &key, "-signature", &signature], &bytes_of(data)?, None)?.is_ok() as i64)
        }
        ("openssl_x509_export_to_file", [certificate, file] | [certificate, file, Bool(true)]) => {
            let Some(pem) = certificate_of(certificate)? else { return Ok(Some(Bool(false))) };
            super::write_file(file, pem.as_bytes(), "openssl_x509_export_to_file()")?;
            Bool(true)
        }
        // Without BINARY it changes the ends of the lines, and a header goes only in a message.
        ("openssl_cms_sign", [content, signature, certificate, key, Null | Array(_), Int(flags), Int(encoding @ (0 | 2)), rest @ ..])
            if flags & !(DETACHED | BINARY) == 0 && flags & BINARY != 0 && rest.len() <= 1 =>
        {
            cms(content, signature, certificate, key, if *encoding == 0 { "DER" } else { "PEM" }, *flags, rest.first())?
        }
        _ if name.starts_with("sodium_") => return sodium(name, args),
        _ if name.starts_with("openssl_") => return Err(format!("needs PHP ({name}() with these arguments)").into()),
        _ => return Ok(None),
    }))
}

/// Which argument each of these functions writes, from 0.
pub(super) fn writes(name: &str) -> Option<usize> {
    matches!(name, "openssl_pkey_export" | "openssl_x509_export" | "openssl_csr_export" | "openssl_pkcs12_export" | "openssl_pkcs12_read" | "openssl_sign").then_some(1)
}

/// The functions that write an argument, without it: what they answer, and what they write when they do.
pub(super) fn writing(name: &str, args: &[Value]) -> Result<(Value, Option<Value>)> {
    let found = match (name, args) {
        ("openssl_pkey_export", [key] | [key, Null]) => key_of(key)?.filter(|pem| !is_public(pem)).map(|pem| text(&pem)),
        ("openssl_x509_export", [certificate] | [certificate, Bool(true)]) => certificate_of(certificate)?.map(|pem| text(&pem)),
        ("openssl_csr_export", [request] | [request, Bool(true)]) => pem_of(request, REQUEST).map(|pem| text(&pem)),
        ("openssl_pkcs12_export", [certificate, key, password, rest @ ..]) if rest.len() <= 1 => bundle(certificate, key, password, rest.first())?.map(Text),
        ("openssl_pkcs12_read", [bundle, password]) => unbundled(bundle, password)?,
        ("openssl_sign", [data, key, rest @ ..]) if rest.len() <= 1 => match key_of(key)? {
            None => None,
            Some(key) => {
                let folder = Folder::new()?;
                let key = folder.file("key", key.as_bytes())?;
                Some(Text(sure(&["dgst", &algorithm(rest.first())?, "-sign", &key], &bytes_of(data)?, None)?))
            }
        },
        _ => return Err(format!("needs PHP ({name}() with these arguments)").into()),
    };
    Ok((Bool(found.is_some()), found))
}
