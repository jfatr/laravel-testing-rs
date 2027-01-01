//! Keep the installed Cargo subcommand independent of its build directory.
use anyhow::Result;
use std::{
    fs,
    path::{Path, PathBuf},
};

macro_rules! assets {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../migration/", $path)) as &[u8])),*]
    };
}

const FILES: &[(&str, &[u8])] = assets![
    "audit.php",
    "batch.php",
    "jobs.php",
    "project-module.php",
    "tenant-tables.php",
    "relation-type.php",
    "browser-accessibility.rs",
    "browser-compiler.php",
    "browser-data.php",
    "browser-portable.php",
    "data-steps.php",
    "browser-context.php",
    "browser-direct.php",
    "browser-roles.php",
    "browser-direct.rs",
    "browser-grammar.php",
    "browser-ops.php",
    "browser-ops.rs",
    "browser-page.php",
    "browser-poll.php",
    "browser-runtime.rs",
    "browser-selectors.grammar",
    "browser-selectors.php",
    "browser-setup.php",
    "browser-try.rs",
    "browser-visits.php",
    "cases.php",
    "compare.php",
    "compiler.php",
    "groups.php",
    "junit.php",
    "known.txt",
    "migrate.php",
    "mobile.mjs",
    "mobile/compiler.mjs",
    "mobile/names.mjs",
    "mobile/suite.mjs",
    "mobile/types.mjs",
    "mobile/typescript.mjs",
    "models.php",
    "models/around.php",
    "models/backend.rs",
    "models/connections.rs",
    "models/dates.rs",
    "models/deeds.php",
    "models/events.php",
    "models/fake.rs",
    "models/found.php",
    "models/listeners.php",
    "models/methods.php",
    "models/queries.php",
    "models/reads.php",
    "models/tables.php",
    "models/trust.php",
    "octane.php",
    "outline.php",
    "page-amount.php",
    "page-blobs.php",
    "page-direct.php",
    "page-reads.php",
    "page-scripts.php",
    "page-select.php",
    "pages.php",
    "project-functions.php",
    "pest.php",
    "rows.php",
    "source.php",
    "tia/extension.lock",
    "tia/extension.toml",
    "tia/src/lib.rs",
    "unit-audit.php",
    "unit-batch.php",
    "unit-bench.php",
    "unit-build.php",
    "unit-check.php",
    "unit.php",
    "runner/browser-app.php",
    "runner/browser-schema.php",
    "runner/databases.php",
    "runner/browser-server.php",
    "runner/classes.php",
    "runner/clock.php",
    "runner/classes-kept.php",
    "runner/compiled.php",
    "runner/connection.php",
    "runner/factories.php",
    "runner/contexts.php",
    "runner/crash.php",
    "runner/datasets.php",
    "runner/dispatch.php",
    "runner/functions.php",
    "runner/lifecycle.php",
    "runner/login-wait.php",
    "runner/doctor.php",
    "runner/program-env.php",
    "runner/warm.php",
    "runner/loose.php",
    "runner/reaches.php",
    "runner/steady.php",
    "runner/order.php",
    "runner/memory.php",
    "runner/patched.php",
    "runner/permits.php",
    "runner/pool.php",
    "runner/ready.php",
    "runner/rows.php",
    "runner/rust-data.php",
    "runner/run.php",
    "runner/scanned-commands.php",
    "runner/scans.php",
    "runner/state.php",
    "runner/suite.php",
    "runner/template.php",
    "runner/mysql.php",
    "runner/temporary.php",
    "runner/whole.php",
    "runner/worker.php",
    "unit/adapter.php",
    "unit/architecture-context.php",
    "unit/architecture.php",
    "unit/backend.rs",
    "unit/batch.rs",
    "unit/browser.rs",
    "unit/cases.rs",
    "unit/case-aliases.php",
    "unit/catalogues.php",
    "unit/classes.php",
    "unit/closures.php",
    "unit/control.php",
    "unit/data.rs",
    "unit/datasets.php",
    "unit/events.rs",
    "unit/tenancy.rs",
    "unit/packages.rs",
    "unit/features.rs",
    "unit/middleware.rs",
    "unit/media.rs",
    "unit/translations.rs",
    "unit/seeders.rs",
    "unit/shared.rs",
    "unit/fakes.php",
    "unit/helpers.php",
    "unit/inactive.php",
    "unit/json-datasets.php",
    "unit/loaded.php",
    "unit/inputs.rs",
    "unit/no-sleep.rs",
    "unit/manual.php",
    "unit/models.rs",
    "unit/objects.php",
    "unit/octane-bootstrap.php",
    "unit/octane-task.php",
    "unit/page.cjs",
    "unit/native-steps.php",
    "unit/native.php",
    "unit/page.php",
    "unit/page-server.php",
    "unit/readable.php",
    "unit/references.php",
    "unit/runtime.rs",
    "unit/sources.php",
    "unit/steps.rs",
    "unit/services.rs",
    "unit/jobs.rs",
    "unit/app-jobs.rs",
    "unit/answers.rs",
    "unit/facades.rs",
    "unit/forms.rs",
    "unit/logs.rs",
    "unit/environment.rs",
    "unit/mailer.rs",
    "unit/disks.rs",
    "unit/connections.rs",
    "unit/bindings.rs",
    "unit/relay.rs",
    "unit/wire.rs",
    "unit/checkout.rs",
    "unit/fixtures.rs",
    "unit/caches.rs",
    "unit/guzzle.rs",
    "unit/support.rs",
    "unit/language.rs",
    "unit/spreadsheets.rs",
    "unit/word.rs",
    "unit/images.rs",
    "unit/workbooks.rs",
    "unit/pdfs.rs",
    "unit/validators.rs",
    "unit/xml.rs",
    "unit/openssl.rs",
    "unit/processes.rs",
    "unit/laravel_data.rs",
    "unit/load_schema.rs",
    "unit/doubles.rs",
    "unit/doubled_disks.rs",
    "unit/packages.php",
    "unit/page-rules.php",
    "unit/project-methods.php",
    "unit/page-objects.php",
    "unit/page-rewrites.php",
    "unit/project.php",
    "unit/test-context.php",
    "unit/testing-api.php",
    "unit/tidy.php",
    "unit/testing.rs",
];

/// The translator's own PHP, and the grammar that it reads: a test translated by another one is translated again. The runner's
/// PHP only runs the binaries and never reaches the translation, and models.php writes no test, so a change to them
/// keeps the tests.
pub fn translator() -> &'static str {
    // All callers in this process see exactly the same embedded bytes.
    static DIGEST: std::sync::LazyLock<String> = std::sync::LazyLock::new(translator_digest);
    &DIGEST
}

fn translator_digest() -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for (name, body) in FILES.iter().filter(|(name, _)| {
        (name.ends_with(".php") || name.ends_with(".grammar"))
            && !name.starts_with("runner/")
            && !name.starts_with("models")
    }) {
        hash.update(name.as_bytes());
        hash.update((body.len() as u64).to_le_bytes());
        hash.update(body);
    }
    crate::suite::hex(&hash.finalize()[..8])
}

pub fn extract(root: &Path) -> Result<()> {
    for (name, body) in FILES {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("asset path has a parent"))?;
        fs::write(path, body)?;
    }
    Ok(())
}

/// The scripts in a folder that stays between runs, so that PHP can keep them compiled. `vendor`:
/// what identifies the application's packages, which PHP compiles too. A folder without use for two
/// weeks goes.
pub fn keep(folder: &Path, vendor: &[u8]) -> Result<PathBuf> {
    use sha2::{Digest, Sha256};
    let packages = crate::suite::hex(&Sha256::digest(vendor)[..8]);
    let root = folder.join(format!("{}-{packages}", translator()));
    let compiled = root.join("opcache");
    fs::create_dir_all(&compiled)?;
    // Before the scripts, so that another run does not take the folder for one without use.
    fs::write(root.join("used"), b"")?;
    // PHP does not start with a folder it cannot write, nor with one whose path php.ini's syntax changes.
    tempfile::NamedTempFile::new_in(&compiled)?;
    let root = root.canonicalize()?;
    let plain = |path: &str| !path.contains(['"', '$', '\\', ';']);
    anyhow::ensure!(
        root.to_str().is_some_and(plain),
        "a path that php.ini cannot have"
    );
    for (name, body) in FILES {
        let path = root.join(name);
        // A file that is as it was keeps its date, which PHP looks at.
        if fs::read(&path).is_ok_and(|text| text == *body) {
            continue;
        }
        let parent = path.parent().expect("asset path has a parent");
        fs::create_dir_all(parent)?;
        // Another run can be reading it.
        let new = tempfile::NamedTempFile::new_in(parent)?;
        fs::write(new.path(), body)?;
        new.persist(&path)?;
    }
    let limit = std::time::Duration::from_secs(14 * 24 * 3600);
    for entry in fs::read_dir(folder)?.flatten() {
        let used = fs::metadata(entry.path().join("used")).and_then(|used| used.modified());
        if used.is_ok_and(|used| used.elapsed().is_ok_and(|age| age > limit)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::{FILES, keep};

    #[test]
    fn the_translator_key_is_the_digest_of_this_binary() {
        assert_eq!(super::translator(), super::translator_digest());
        assert!(std::ptr::eq(super::translator(), super::translator()));
    }

    #[test]
    fn the_package_has_every_embedded_script() {
        let manifest: toml::Value = toml::from_str(include_str!("../Cargo.toml")).unwrap();
        let mut included = globset::GlobSetBuilder::new();
        for path in manifest["package"]["include"].as_array().unwrap() {
            let path = path.as_str().unwrap().trim_start_matches('/');
            included.add(globset::Glob::new(path).unwrap());
        }
        let included = included.build().unwrap();
        for (name, _) in FILES {
            assert!(included.is_match(format!("migration/{name}")), "{name}");
        }
    }

    #[test]
    fn the_kept_scripts_are_those_of_this_version() {
        let dir = tempfile::tempdir().unwrap();
        let root = keep(dir.path(), b"one").unwrap();
        let script = root.join("source.php");
        let date = || std::fs::metadata(&script).unwrap().modified().unwrap();
        let first = date();
        assert_eq!(keep(dir.path(), b"one").unwrap(), root);
        assert_eq!(date(), first);
        std::fs::write(&script, "<?php // cut").unwrap();
        std::fs::remove_file(root.join("unit/tidy.php")).unwrap();
        keep(dir.path(), b"one").unwrap();
        for (name, body) in FILES {
            assert!(std::fs::read(root.join(name)).unwrap() == *body, "{name}");
        }
        // Other packages have another folder, and one without use goes.
        let used = std::fs::File::options()
            .write(true)
            .open(root.join("used"))
            .unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(15 * 24 * 3600);
        used.set_modified(old).unwrap();
        let other = keep(dir.path(), b"two").unwrap();
        assert!(other.is_dir() && other != root && !root.exists());
        // PHP would not start with these.
        assert!(keep(&dir.path().join("a \"b\""), b"one").is_err());
        assert!(keep(&dir.path().join("${HOME}"), b"one").is_err());
        std::fs::remove_dir(other.join("opcache")).unwrap();
        std::fs::write(other.join("opcache"), "").unwrap();
        assert!(keep(dir.path(), b"two").is_err());
    }

    // Every file a packaged script loads through __DIR__ must be packaged too:
    // the installed binary has no repository to fall back on.
    #[test]
    fn packaged_scripts_only_load_packaged_files() {
        let names: Vec<&str> = FILES.iter().map(|(name, _)| *name).collect();
        let mut missing = Vec::new();
        for (name, body) in FILES {
            if !name.ends_with(".php") {
                continue;
            }
            let text = String::from_utf8_lossy(body);
            let dir = name.rsplit_once('/').map_or("", |(dir, _)| dir);
            for part in text.split("__DIR__.'/").skip(1) {
                let Some(target) = part.split('\'').next() else {
                    continue;
                };
                if target.is_empty() || target.contains('$') || target.ends_with('/') {
                    continue;
                }
                let mut path: Vec<&str> = if dir.is_empty() {
                    Vec::new()
                } else {
                    dir.split('/').collect()
                };
                for piece in target.split('/') {
                    match piece {
                        ".." => {
                            path.pop();
                        }
                        "." | "" => {}
                        piece => path.push(piece),
                    }
                }
                let resolved = path.join("/");
                // Only files that live in this source tree are packaged.
                if std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("migration")
                    .join(&resolved)
                    .is_file()
                    && !names.contains(&resolved.as_str())
                {
                    missing.push(format!("{name} loads {resolved}"));
                }
            }
        }
        assert!(missing.is_empty(), "not packaged: {missing:#?}");
    }

    #[test]
    fn packaged_modules_only_import_packaged_files() {
        let names: Vec<&str> = FILES.iter().map(|(name, _)| *name).collect();
        for (name, body) in FILES.iter().filter(|(name, _)| name.ends_with(".mjs")) {
            let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
            for part in String::from_utf8_lossy(body).split("from './").skip(1) {
                let target = part.split('\'').next().expect("an import ends");
                let target = format!("{folder}/{target}");
                let target = target.trim_start_matches('/');
                assert!(names.contains(&target), "{name} imports {target}");
            }
        }
    }
}
