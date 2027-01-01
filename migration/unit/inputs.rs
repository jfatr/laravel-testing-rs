// What the models in Rust, their factories and the database of the browser tests are written from: the PHP of the
// application. The command that writes them and the tests that use them read it the same way.

/// The folders and files of the application whose change makes the written models old.
const WATCHED: [&str; 11] = [
    "app",
    "database",
    "config",
    "routes",
    "bootstrap/app.php",
    "bootstrap/providers.php",
    "tests/Pest.php",
    "tests/TestCase.php",
    ".env.testing",
    "phpunit.xml",
    "composer.lock",
];

fn watched(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|end| end == "php" || end == "sql" || end == "json")
}

/// What a run adds to the folders and files of `WATCHED`.
pub struct More<'a> {
    /// `[template] paths`: each file of them, of any kind, can be a row of the database.
    pub paths: &'a [&'a str],
    /// `databases`: the files of SQLite of the suite, which each run writes, don't count.
    pub databases: &'a [&'a str],
}

/// Whether it is a database of the suite, or what the runner keeps beside it: as templateMark() of runner/suite.php.
fn is_output(root: &std::path::Path, file: &std::path::Path, databases: &[&str]) -> bool {
    let file = file.canonicalize().unwrap_or_else(|_| file.to_owned());
    databases.iter().any(|database| {
        let own = root.join(database);
        let folder = own.parent().and_then(|folder| folder.canonicalize().ok());
        let (Some(folder), Some(name)) = (folder, own.file_name()) else {
            return false;
        };
        let journal = |rest: &str| ["", "-wal", "-shm", "-journal"].contains(&rest);
        let linked = own.canonicalize().unwrap_or_else(|_| own.clone());
        [(folder.join(name), true), (linked, false)]
            .iter()
            .any(|(own, has_copies)| {
                let (own, file) = (own.to_string_lossy(), file.to_string_lossy());
                let Some(rest) = file.strip_prefix(own.as_ref()) else {
                    return false;
                };
                let copy = rest.strip_prefix("_test_").map(|rest| {
                    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                    let after = &rest[digits..];
                    digits > 0 && journal(after.strip_prefix(".new").unwrap_or(after))
                });
                journal(rest)
                    || *has_copies
                        && (copy == Some(true)
                            || rest.strip_prefix(".template").is_some_and(journal))
            })
    })
}

fn collect(
    root: &std::path::Path,
    path: &std::path::Path,
    is_read: &dyn Fn(&std::path::Path) -> bool,
    found: &mut Vec<(String, u64)>,
) {
    let full = root.join(path);
    if full.is_dir() {
        let mut entries: Vec<_> = std::fs::read_dir(&full)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        entries.sort();
        for name in entries {
            let inner = path.join(name);
            if root.join(&inner).is_dir() || is_read(&inner) {
                collect(root, &inner, is_read, found);
            }
        }
    } else if let Ok(bytes) = std::fs::read(&full) {
        // FNV-1a: it tells a change, and nobody forges one here.
        let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
            (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
        found.push((path.to_string_lossy().into_owned(), sum));
    }
}

/// Each watched file with the digest of its content, one per line.
pub fn state(root: &std::path::Path, more: &More) -> String {
    let mut found = Vec::new();
    for path in WATCHED {
        collect(root, std::path::Path::new(path), &watched, &mut found);
    }
    for path in more.paths {
        let is_read = |file: &std::path::Path| !is_output(root, &root.join(file), more.databases);
        collect(root, std::path::Path::new(path), &is_read, &mut found);
    }
    found
        .iter()
        .map(|(path, sum)| format!("{sum:016x} {path}\n"))
        .collect()
}

/// The first file that isn't as the record says, if any.
pub fn changed(root: &std::path::Path, more: &More, record: &std::path::Path) -> Option<String> {
    let Ok(before) = std::fs::read_to_string(record) else {
        return Some("nothing says from what they were written".to_owned());
    };
    let now = state(root, more);
    if before == now {
        return None;
    }
    let has = |text: &str, line: &str| text.lines().any(|other| other == line);
    let line = now
        .lines()
        .find(|line| !has(&before, line))
        .or_else(|| before.lines().find(|line| !has(&now, line)));
    Some(line.map_or_else(
        || "their order".to_owned(),
        |line| {
            line.split_once(' ')
                .map_or(line, |(_, path)| path)
                .to_owned()
        },
    ))
}
