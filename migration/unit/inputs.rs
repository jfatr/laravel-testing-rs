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

fn collect(root: &std::path::Path, path: &std::path::Path, found: &mut Vec<(String, u64)>) {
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
            if root.join(&inner).is_dir() || watched(&inner) {
                collect(root, &inner, found);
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
pub fn state(root: &std::path::Path) -> String {
    let mut found = Vec::new();
    for path in WATCHED {
        collect(root, std::path::Path::new(path), &mut found);
    }
    found
        .iter()
        .map(|(path, sum)| format!("{sum:016x} {path}\n"))
        .collect()
}

/// The first file that isn't as the record says, if any.
pub fn changed(root: &std::path::Path, record: &std::path::Path) -> Option<String> {
    let Ok(before) = std::fs::read_to_string(record) else {
        return Some("nothing says from what they were written".to_owned());
    };
    changed_from(root, &before)
}

/// Compare with the inputs recorded when the application was generated.
pub fn changed_from(root: &std::path::Path, before: &str) -> Option<String> {
    let now = state(root);
    if before == now {
        return None;
    }
    let has = |text: &str, line: &str| text.lines().any(|other| other == line);
    let line = now
        .lines()
        .find(|line| !has(before, line))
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
