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
    "browser-cases.php",
    "browser-setup.php",
    "cases.php",
    "compare.php",
    "expectations.php",
    "groups.php",
    "junit.php",
    "known.txt",
    "migrate.php",
    "pages.php",
    "unit.php",
    "unit-batch.php",
    "unit-check.php",
    "unit-bench.php",
    "unit-audit.php",
    "unit-build.php",
    "octane.php",
    "browser/batch.php",
    "browser/browser-audit.php",
    "browser/browser-compiler.php",
    "browser/browser-ops.php",
    "browser/browser-ops.rs",
    "browser/browser-page.php",
    "browser/browser-poll.php",
    "browser/browser-runtime.rs",
    "browser/browser-setup.php",
    "browser/cases.php",
    "browser/compiler.php",
    "browser/migrate.php",
    "browser/page-amount.php",
    "browser/page-reads.php",
    "browser/page-scripts.php",
    "browser/page-select.php",
    "browser/pages.php",
    "browser/pest.php",
    "browser/unit/adapter.php",
    "browser/unit/architecture.php",
    "browser/unit/control.php",
    "browser/unit/datasets.php",
    "browser/unit/fakes.php",
    "browser/unit/helpers.php",
    "browser/unit/inactive.php",
    "browser/unit/objects.php",
    "browser/unit/references.php",
    "browser/unit/runtime.rs",
    "browser/unit/sources.php",
    "unit/adapter.php",
    "unit/architecture-context.php",
    "unit/architecture.php",
    "unit/batch.rs",
    "unit/catalogues.php",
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
    "unit/page.php",
    "unit/references.php",
    "unit/runtime.rs",
    "unit/sources.php",
    "unit/test-context.php",
];

pub fn extract(root: &Path) -> Result<()> {
    for (name, body) in FILES {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("asset path has a parent"))?;
        fs::write(path, body)?;
    }
    Ok(())
}
