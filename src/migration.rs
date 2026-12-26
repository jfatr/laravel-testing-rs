//! Keep the installed Cargo subcommand independent of its build directory.
use anyhow::Result;
use std::{fs, path::Path};

macro_rules! assets {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../migration/", $path)) as &[u8])),*]
    };
}

const FILES: &[(&str, &[u8])] = assets![
    "audit.php",
    "batch.php",
    "browser-accessibility.rs",
    "browser-compiler.php",
    "browser-context.php",
    "browser-ops.php",
    "browser-ops.rs",
    "browser-page.php",
    "browser-poll.php",
    "browser-runtime.rs",
    "browser-setup.php",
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
    "models/dates.rs",
    "models/deeds.php",
    "models/fake.rs",
    "octane.php",
    "page-amount.php",
    "page-blobs.php",
    "page-reads.php",
    "page-scripts.php",
    "page-select.php",
    "pages.php",
    "pest.php",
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
    "flesip/browser_roles.rs",
    "runner/connection.php",
    "runner/factories.php",
    "runner/contexts.php",
    "runner/crash.php",
    "runner/dispatch.php",
    "runner/functions.php",
    "runner/lifecycle.php",
    "runner/permits.php",
    "runner/pool.php",
    "runner/ready.php",
    "runner/run.php",
    "runner/scanned-commands.php",
    "runner/scans.php",
    "runner/suite.php",
    "runner/template.php",
    "runner/temporary.php",
    "runner/worker.php",
    "unit/adapter.php",
    "unit/architecture-context.php",
    "unit/architecture.php",
    "unit/backend.rs",
    "unit/batch.rs",
    "unit/catalogues.php",
    "unit/closures.php",
    "unit/control.php",
    "unit/datasets.php",
    "unit/fakes.php",
    "unit/helpers.php",
    "unit/inactive.php",
    "unit/json-datasets.php",
    "unit/manual.php",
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
    "unit/packages.php",
    "unit/page-rules.php",
    "unit/test-context.php",
    "unit/testing-api.php",
    "unit/tidy.php",
    "unit/testing.rs",
];

/// The translator's own PHP: a test translated by another one is translated again. The runner's
/// PHP only runs the binaries and never reaches the translation, and models.php writes no test, so a change to them
/// keeps the tests.
pub fn translator() -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for (name, body) in FILES.iter().filter(|(name, _)| {
        name.ends_with(".php") && !name.starts_with("runner/") && !name.starts_with("models")
    }) {
        hash.update(name.as_bytes());
        hash.update((body.len() as u64).to_le_bytes());
        hash.update(body);
    }
    hash.finalize()[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn extract(root: &Path) -> Result<()> {
    for (name, body) in FILES {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("asset path has a parent"))?;
        fs::write(path, body)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::FILES;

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
