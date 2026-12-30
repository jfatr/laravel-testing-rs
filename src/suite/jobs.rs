//! The jobs of the application in Rust, for the tests that run or expect one (unit/jobs.rs): where each one is, what its
//! documentation names and its fields.
use super::Suite;
use anyhow::Result;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

/// The file of unit/app-jobs.rs with its `JOBS`, from the crate's `src/jobs`; none without a crate.
pub(super) fn table(suite: &Suite, krate: Option<&Path>) -> Result<String> {
    let mut rows = String::new();
    // Private to the application, or behind one of its features, they have no name here.
    if let Some(folder) = krate
        .filter(|krate| {
            fs::read_to_string(krate.join("src/lib.rs")).is_ok_and(|lib| opens(&lib, "jobs"))
        })
        .map(|krate| krate.join("src/jobs"))
        .filter(|folder| folder.is_dir())
    {
        module(&folder, "app::jobs", &mut rows)?;
    }
    let types = fs::read_to_string(suite.asset("unit/app-jobs.rs"))?;
    Ok(format!(
        "{types}\n#[rustfmt::skip]\npub static JOBS: &[AppJob] = &[\n{rows}];\n"
    ))
}

/// The crate of the application's jobs in `home`, and how the crate of the tests names it.
pub(super) fn write_crate(
    suite: &Suite,
    krate: &Path,
    home: &Path,
    dependencies: &str,
) -> Result<()> {
    super::rust::write_if_changed(
        &home.join("jobs/src/lib.rs"),
        format!(
            "// Written by `cargo laravel-test suite`.\n#![recursion_limit = \"512\"]\n#![allow(dead_code, unused_imports)]\n{}",
            table(suite, Some(krate))?
        )
        .as_bytes(),
    )?;
    super::rust::write_if_changed(
        &home.join("jobs/Cargo.toml"),
        format!("# Written by `cargo laravel-test suite`.\n[package]\nname = \"laravel-test-jobs\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n[dependencies]\n{dependencies}laravel_queue = {{ package = \"laravel-rust-queue\", version = \"*\", default-features = false }}\nserde = \"1\"\nserde_json = \"1\"\n").as_bytes(),
    )
}

/// The dependency on that crate, and its profile: in one unit, since Forge names the same assembly alike in two.
pub(super) const DEPENDENCY: &str =
    "laravel_test_jobs = { package = \"laravel-test-jobs\", path = \"jobs\" }\n";
pub(super) const PROFILE: &str =
    "\n[profile.dev.package.laravel-test-jobs]\nopt-level = 1\ncodegen-units = 1\ndebug = false\n";

fn module(folder: &Path, path: &str, rows: &mut String) -> Result<()> {
    let own = [folder.join("mod.rs"), folder.with_extension("rs")]
        .into_iter()
        .find(|file| file.is_file());
    let Some(own) = own else { return Ok(()) };
    let own = fs::read_to_string(own)?;
    for (name, ..) in jobs(&own) {
        push(&own, &name, path, rows);
    }
    let mut entries: Vec<_> = fs::read_dir(folder)?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for entry in entries {
        let Some(name) = entry.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let public = opens(&own, name);
        if entry.is_dir() {
            if public {
                module(&entry, &format!("{path}::{name}"), rows)?;
            }
            continue;
        }
        if name == "mod"
            || entry.extension().is_none_or(|kind| kind != "rs")
            || entry.with_extension("").is_dir()
        {
            continue;
        }
        let source = fs::read_to_string(&entry)?;
        let shown = shown(&own, name);
        for (job, ..) in jobs(&source) {
            if shown.contains(&job) || shown.contains("*") {
                push(&source, &job, path, rows);
            } else if public {
                push(&source, &job, &format!("{path}::{name}"), rows);
            }
        }
    }
    Ok(())
}

/// Whether the module has `pub mod name;`, always.
fn opens(own: &str, name: &str) -> bool {
    let wanted = format!("pub mod {name};");
    let mut conditional = false;
    for line in own.lines().map(str::trim) {
        if line == wanted {
            return !conditional;
        }
        if line.starts_with("#[cfg") {
            conditional = true;
        } else if !line.starts_with("#[") && !line.starts_with("//") {
            conditional = false;
        }
    }
    false
}

/// What the module says of another one with `pub use name::{...}`.
fn shown(own: &str, name: &str) -> BTreeSet<String> {
    own.split(&format!("pub use {name}::"))
        .skip(1)
        .filter_map(|rest| rest.split(';').next())
        .flat_map(|names| {
            names.split(|letter: char| !letter.is_alphanumeric() && letter != '_' && letter != '*')
        })
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn push(source: &str, job: &str, path: &str, rows: &mut String) {
    if let Some((name, says, fields)) = jobs(source).into_iter().find(|(name, ..)| name == job) {
        let _ = writeln!(
            rows,
            "    job::<{path}::{name}>({:?}, &{says:?}, &{fields:?}),",
            format!("{path}::{name}")
        );
    }
}

type Job = (String, Vec<String>, Vec<(String, String)>);

/// The public structs with `#[job]` over their `impl`: the name, what the documentation writes as code, the fields.
fn jobs(source: &str) -> Vec<Job> {
    let mut found = Vec::new();
    let mut lines = source.lines().peekable();
    let mut says = Vec::new();
    let mut conditional = false;
    while let Some(line) = lines.next() {
        if let Some(text) = line.strip_prefix("///") {
            let words = text.split('`').skip(1).step_by(2);
            says.extend(
                words
                    .map(|word| word.rsplit(['\\', ':']).next().unwrap_or(word).to_owned())
                    .filter(|word| {
                        !word.is_empty()
                            && word
                                .chars()
                                .all(|letter| letter.is_alphanumeric() || letter == '_')
                    }),
            );
            continue;
        }
        if line.starts_with("#[") {
            conditional |= line.starts_with("#[cfg(");
            continue;
        }
        let behind = std::mem::take(&mut conditional);
        let documented = std::mem::take(&mut says);
        let Some(rest) = line.strip_prefix("pub struct ") else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|letter| letter.is_alphanumeric() || *letter == '_')
            .collect();
        if behind || !is_job(source, &name) {
            continue;
        }
        let mut fields = Vec::new();
        if line.ends_with('{') {
            // The fields one by one, as rustfmt leaves them.
            for line in lines.by_ref().take_while(|line| !line.starts_with('}')) {
                let line = line.trim();
                if line.starts_with("//") || line.starts_with("#[") {
                    continue;
                }
                let line = line
                    .strip_prefix("pub ")
                    .or_else(|| {
                        line.strip_prefix("pub(")
                            .and_then(|rest| rest.split_once(") "))
                            .map(|(_, rest)| rest)
                    })
                    .unwrap_or(line);
                if let Some((field, kind)) = line.split_once(": ") {
                    fields.push((field.to_owned(), kind.trim_end_matches(',').to_owned()));
                }
            }
        } else if !line.ends_with(';') && !line.ends_with("{}") {
            continue;
        }
        found.push((name, documented, fields));
    }
    found
}

fn is_job(source: &str, name: &str) -> bool {
    source
        .match_indices(&format!("\nimpl {name} {{"))
        .any(|(at, _)| {
            let attributes = source[..at].rsplit("\n\n").next().unwrap_or_default();
            attributes
                .lines()
                .any(|line| line.starts_with("#[job") || line.starts_with("#[laravel::queue::job"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_has_its_fields_and_what_its_documentation_names() {
        let source = "use laravel::queue::{job, Queueable};\n\n/// `App\\Jobs\\SendInvoiceJob`: sends the `invoice` twice.\n#[derive(Queueable)]\npub struct SendInvoice {\n    /// Whose.\n    pub order_id: i64,\n    #[serde(default)]\n    pub(crate) queue: Option<String>,\n}\n\n#[job(\n    tries = 3,\n)]\nimpl SendInvoice {\n    async fn handle(self) {}\n}\n\npub struct Other {\n    pub id: i64,\n}\n\nimpl Other {}\n\n#[derive(Queueable)]\npub struct Prune;\n\n#[job]\nimpl Prune {\n}\n\n#[cfg(test)]\npub struct Tried;\n\n#[job]\nimpl Tried {\n}\n\npub struct Close {}\n\n#[job]\nimpl Close {\n}\n";
        assert_eq!(
            jobs(source),
            [
                (
                    "SendInvoice".to_owned(),
                    vec!["SendInvoiceJob".to_owned(), "invoice".to_owned()],
                    vec![
                        ("order_id".to_owned(), "i64".to_owned()),
                        ("queue".to_owned(), "Option<String>".to_owned())
                    ]
                ),
                ("Prune".to_owned(), vec![], vec![]),
                ("Close".to_owned(), vec![], vec![]),
            ]
        );
    }

    #[test]
    fn a_job_is_where_its_module_shows_it() -> Result<()> {
        let krate = tempfile::tempdir()?;
        let folder = krate.path().join("src/jobs");
        fs::create_dir_all(&folder)?;
        let job = |name: &str| format!("pub struct {name};\n\n#[job]\nimpl {name} {{\n}}\n");
        fs::write(
            folder.join("mod.rs"),
            "pub mod open;\n#[cfg(feature = \"more\")]\npub mod behind;\nmod shown;\nmod hidden;\n\npub use shown::{Shown, Other};\n",
        )?;
        for (file, name) in [
            ("open", "Open"),
            ("behind", "Behind"),
            ("shown", "Shown"),
            ("hidden", "Hidden"),
        ] {
            fs::write(folder.join(format!("{file}.rs")), job(name))?;
        }
        let mut table = String::new();
        module(&folder, "app::jobs", &mut table)?;
        assert!(!table.contains("Behind"), "{table}");
        assert!(table.contains("job::<app::jobs::open::Open>("), "{table}");
        assert!(table.contains("job::<app::jobs::Shown>("), "{table}");
        assert!(!table.contains("Hidden"), "{table}");
        Ok(())
    }
}
