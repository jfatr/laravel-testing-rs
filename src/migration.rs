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
    "octane.php",
    "page-amount.php",
    "page-blobs.php",
    "page-reads.php",
    "page-scripts.php",
    "page-select.php",
    "pages.php",
    "pest.php",
    "unit-audit.php",
    "unit-batch.php",
    "unit-bench.php",
    "unit-build.php",
    "unit-check.php",
    "unit.php",
    "flesip/browser_roles.rs",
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
