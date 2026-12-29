//! Screenshot references shared by Pest and translated tests.
use base64::prelude::{BASE64_STANDARD, Engine as _};
use laravel_browser::{Page, playwright_rs::protocol as pw};
use std::cell::Cell;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Per-test screenshot sequence. Each dataset row has its own sequence.
#[derive(Debug)]
pub struct ScreenshotSnapshots {
    source: PathBuf,
    name: String,
    ordinal: Cell<usize>,
}

impl ScreenshotSnapshots {
    /// Use the test file relative to the Pest tests directory without its
    /// extension, and the evaluable Pest description including dataset names.
    pub fn new(source: &str, name: &str) -> Self {
        Self {
            source: source.into(),
            name: name.into(),
            ordinal: Cell::new(0),
        }
    }

    fn next_path(&self) -> Result<PathBuf> {
        if self.source.as_os_str().is_empty()
            || self
                .source
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || self.name.is_empty()
            || self.name.contains(['/', '\\'])
        {
            return Err("invalid Pest screenshot path".into());
        }
        let count = self.ordinal.get() + 1;
        self.ordinal.set(count);
        let suffix = if count == 1 {
            String::new()
        } else {
            format!("__{count}")
        };
        Ok(self.source.join(format!("{}{suffix}.snap", self.name)))
    }

    /// Compare a stable Chromium PNG against the next base64 Pest snapshot.
    ///
    /// # Errors
    /// Returns an error on capture or filesystem failure, missing references
    /// in CI, or a mismatch. A mismatch stores a local comparison page.
    pub async fn check(&self, page: &Page, full: bool, open_diff: Option<bool>) -> Result<()> {
        let relative = self.next_path()?;
        let root = std::env::var_os("PEST_SNAPSHOTS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "tests/.pest/snapshots".into());
        let path = root.join(&relative);
        let tab = page.playwright().clone();
        let image = laravel_browser::run(async move {
            tab.add_style_tag(pw::AddStyleTagOptions::builder().content(
                "* {transition:none!important;animation:none!important;font-family:Arial,sans-serif!important;}
                 body {-webkit-font-smoothing:antialiased!important;-moz-osx-font-smoothing:grayscale!important;}"
            ).build()).await?;
            tab.wait_for_load_state(Some(pw::WaitUntil::NetworkIdle)).await?;
            tab.wait_for_function("() => document.readyState === 'complete'", None).await?;
            tokio::time::sleep(Duration::from_millis(100)).await;
            tab.screenshot(pw::ScreenshotOptions::builder()
                .full_page(full).scale(pw::Scale::Css).caret(pw::Caret::Hide)
                .animations(pw::Animations::Disabled).build()).await
        }).await?;
        let actual = BASE64_STANDARD.encode(image);
        let update = std::env::var("PEST_UPDATE_SNAPSHOTS").as_deref() == Ok("1");
        let Some(expected) = compare(&path, &actual, update, in_ci())? else {
            return Ok(());
        };
        let dir = std::env::var_os("PEST_SCREENSHOTS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "tests/Browser/Screenshots".into())
            .join("ImageDiffView");
        std::fs::create_dir_all(&dir)?;
        let mut view = tempfile::Builder::new()
            .prefix("screenshot-")
            .suffix(".html")
            .tempfile_in(dir)?;
        // Restrict both data URLs to the base64 alphabet, even if a snapshot
        // was hand-edited. Never interpolate a test description into HTML.
        let expected = BASE64_STANDARD
            .decode(expected)
            .map_err(|_| format!("Invalid base64 screenshot at {}", path.display()))?;
        let html = include_str!("snapshot-diff.html")
            .replace("EXPECTED_PNG", &BASE64_STANDARD.encode(expected))
            .replace("ACTUAL_PNG", &actual);
        view.write_all(html.as_bytes())?;
        let (_, diff) = view.keep()?;
        if open_diff.unwrap_or_else(|| std::env::var("PEST_OPEN_DIFF").as_deref() == Ok("1")) {
            open_view(&diff);
        }
        Err(format!(
            "Screenshot does not match {}. Comparison at {}",
            relative.display(),
            diff.display()
        )
        .into())
    }
}

// Create the first reference atomically. In a paired run the other backend
// must compare against the winner, even if both observed a missing file.
fn compare(path: &Path, actual: &str, update: bool, ci: bool) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(expected) if expected == actual => return Ok(None),
        Ok(expected) if !update => return Ok(Some(expected)),
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if ci && !update {
                return Err(format!("Snapshot is missing at {}", path.display()).into());
            }
        }
        Err(e) => return Err(e.into()),
    }
    let dir = path.parent().ok_or("missing snapshot directory")?;
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(actual.as_bytes())?;
    if update {
        temp.persist(path)?;
    } else if let Err(e) = temp.persist_noclobber(path) {
        if e.error.kind() != ErrorKind::AlreadyExists {
            return Err(e.into());
        }
        let expected = std::fs::read_to_string(path)?;
        return Ok((expected != actual).then_some(expected));
    }
    Ok(None)
}

pub(crate) fn in_ci() -> bool {
    [
        "CI",
        "GITHUB_ACTIONS",
        "GITLAB_CI",
        "CIRCLECI",
        "TRAVIS",
        "APPVEYOR",
        "BITBUCKET_BUILD_NUMBER",
        "BUILDKITE",
        "TEAMCITY_VERSION",
        "JENKINS_URL",
        "SYSTEM_COLLECTIONURI",
        "CI_NAME",
        "TASKCLUSTER_ROOT_URL",
        "DRONE",
        "WERCKER",
        "NEVERCODE",
        "SEMAPHORE",
        "NETLIFY",
        "NOW_BUILDER",
    ]
    .iter()
    .any(|name| std::env::var_os(name).is_some())
}

fn open_view(path: &Path) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Ok(absolute) = path.canonicalize() {
        let _ = std::process::Command::new(program).arg(absolute).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_created_once_and_ci_requires_a_baseline() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let series = ScreenshotSnapshots::new("Browser/HomeTest", "it_matches");
        let path = fixture.path().join(series.next_path()?);
        assert!(path.ends_with("Browser/HomeTest/it_matches.snap"));
        assert!(series.next_path()?.ends_with("it_matches__2.snap"));
        assert!(compare(&path, "first", false, true).is_err());
        assert!(!path.exists());
        assert_eq!(compare(&path, "first", false, false)?, None);
        assert_eq!(
            compare(&path, "second", false, false)?.as_deref(),
            Some("first")
        );
        assert_eq!(compare(&path, "first", false, true)?, None);
        assert_eq!(compare(&path, "second", true, true)?, None);
        assert_eq!(std::fs::read_to_string(path)?, "second");
        assert!(
            ScreenshotSnapshots::new("../outside", "it_matches")
                .next_path()
                .is_err()
        );
        Ok(())
    }
}
