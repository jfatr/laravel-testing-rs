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
    let mut mails = String::new();
    if let Some(folder) = krate
        .map(|krate| krate.join("src"))
        .filter(|folder| folder.is_dir())
    {
        mailables(&folder, &folder, &mut mails)?;
    }
    let types = fs::read_to_string(suite.asset("unit/app-jobs.rs"))?;
    Ok(format!(
        "{types}\n#[rustfmt::skip]\npub static JOBS: &[AppJob] = &[\n{rows}];\n\n/// The mailables of the application in Rust, by their modules, with what their documentation writes as code.\n#[rustfmt::skip]\npub static MAILS: &[(&str, &[&str])] = &[\n{mails}];\n"
    ))
}

/// The structs of `folder` that are a `Mailable`, private ones too: a fake records the name of each one.
fn mailables(root: &Path, folder: &Path, rows: &mut String) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(folder)?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            mailables(root, &entry, rows)?;
            continue;
        }
        if entry.extension().is_none_or(|kind| kind != "rs") {
            continue;
        }
        let source = fs::read_to_string(&entry)?;
        let inside = entry.strip_prefix(root)?.with_extension("");
        let module = inside.iter().filter_map(|part| part.to_str());
        let module: String = module
            .filter(|part| !matches!(*part, "mod" | "lib" | "main"))
            .map(|part| format!("{part}::"))
            .collect();
        for (name, says) in documented_mailables(&source) {
            let _ = writeln!(rows, "    ({:?}, &{says:?}),", format!("{module}{name}"));
        }
    }
    Ok(())
}

fn documented_mailables(source: &str) -> Vec<(String, Vec<String>)> {
    let mut found = Vec::new();
    let mut says = Vec::new();
    for line in source.lines() {
        if let Some(text) = line.strip_prefix("///") {
            says.extend(names_in(text));
            continue;
        }
        if line.starts_with("#[") {
            continue;
        }
        let documented = std::mem::take(&mut says);
        let line = line.strip_prefix("pub").map_or(line, |rest| {
            rest.strip_prefix('(')
                .and_then(|rest| rest.split_once(')'))
                .map_or(rest, |(_, rest)| rest)
                .trim_start()
        });
        let Some(rest) = line.strip_prefix("struct ") else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|letter| letter.is_alphanumeric() || *letter == '_')
            .collect();
        let is_one = source.lines().any(|line| {
            line.starts_with("impl")
                && line.split_once("Mailable for ").is_some_and(|(_, rest)| {
                    rest.strip_prefix(name.as_str())
                        .is_some_and(|rest| rest.starts_with([' ', '<']))
                })
        });
        if is_one {
            found.push((name, documented));
        }
    }
    // The only one of a file is what the file says that it is.
    if let [(_, says)] = found.as_mut_slice()
        && says.is_empty()
    {
        let about = source.lines().filter_map(|line| line.strip_prefix("//!"));
        says.extend(about.flat_map(names_in));
    }
    found
}

/// What a line of the documentation writes as code, when it is a name: the last one of a path, and
/// `InvoicePaid::toMail` of the mail that a notification makes.
fn names_in(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split('`').skip(1).step_by(2).filter_map(|word| {
        let of_mail = word.strip_suffix("::toMail");
        let path = of_mail.unwrap_or(word);
        let name = path.rsplit(['\\', ':']).next().unwrap_or(path);
        let is_name = !name.is_empty()
            && name
                .chars()
                .all(|letter| letter.is_alphanumeric() || letter == '_');
        is_name.then(|| of_mail.map_or_else(|| name.to_owned(), |_| format!("{name}::toMail")))
    })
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
        format!("# Written by `cargo laravel-test suite`.\n[package]\nname = \"laravel-test-jobs\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n[dependencies]\n{dependencies}laravel_queue = {{ package = \"laravel-rust-queue\", version = \"*\", default-features = false }}\nlaravel_core = {{ package = \"laravel-rust-core\", version = \"*\" }}\nserde = \"1\"\nserde_json = \"1\"\n").as_bytes(),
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
            says.extend(names_in(text));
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
    fn a_mailable_has_what_its_documentation_names() {
        let source = "/// `CAMPAIGN_LABEL`.\npub const LABEL: &str = \"\";\n\n/// `App\\Mail\\CampaignMail`. Its body.\n#[derive(Clone)]\npub struct Campaign {\n    /// `Other`.\n    pub body: String,\n}\n\nimpl Mailable for Campaign {\n}\n\npub(crate) struct Notice<'a>(&'a str);\n\nimpl laravel::mail::Mailable for Notice<'_> {\n}\n\n/// `NoMail`.\npub struct Campaigns;\n";
        assert_eq!(
            documented_mailables(source),
            [
                ("Campaign".to_owned(), vec!["CampaignMail".to_owned()]),
                ("Notice".to_owned(), vec![]),
            ]
        );
        let alone = "//! `NoticeMail`: a notice.\n\n/// Its title.\npub struct Notice {\n}\n\nimpl Mailable for Notice {\n}\n";
        assert_eq!(
            documented_mailables(alone),
            [("Notice".to_owned(), vec!["NoticeMail".to_owned()])]
        );
        let of_a_notification = alone.replace("NoticeMail", "App\\Notifications\\Noticed::toMail");
        assert_eq!(
            documented_mailables(&of_a_notification),
            [("Notice".to_owned(), vec!["Noticed::toMail".to_owned()])]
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
