//! What a suite takes from the application's PHPUnit configuration: its variables, the folders of
//! its test suites and whether it leaves groups out.
use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The names PHPUnit looks for, in its order.
pub const FILES: [&str; 3] = ["phpunit.xml", "phpunit.dist.xml", "phpunit.xml.dist"];

#[derive(Default)]
pub struct Phpunit {
    /// Without comments.
    xml: String,
}

impl Phpunit {
    pub fn read(root: &Path) -> Result<Self> {
        for name in FILES {
            let path = root.join(name);
            match fs::read_to_string(&path) {
                Ok(text) => return Ok(Self::parse(&text)),
                Err(error)
                    if error.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() =>
                {
                    continue;
                }
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("Cannot read {} as UTF-8", path.display()));
                }
            }
        }
        Ok(Self::default())
    }

    fn parse(text: &str) -> Self {
        let mut xml = String::new();
        for (i, part) in text.split("<!--").enumerate() {
            xml.push_str(if i == 0 {
                part
            } else {
                part.split_once("-->").map_or("", |(_, rest)| rest)
            });
        }
        Phpunit { xml }
    }

    /// The variables of `<php>`: name, value and whether it wins over the shell's, as PHPUnit does
    /// for `<env force="true">` and for every `<server>`, where Laravel looks first.
    pub fn variables(&self) -> Vec<(String, String, bool)> {
        let of = |kind: &str| {
            let server = kind == "server";
            self.tags(kind)
                .filter_map(|tag| {
                    let forced = server || attribute(tag, "force").as_deref() == Some("true");
                    Some((attribute(tag, "name")?, attribute(tag, "value")?, forced))
                })
                .collect::<Vec<_>>()
        };
        let mut variables = of("env");
        // The last one of a name is what the application reads.
        variables.extend(of("server"));
        variables
    }

    /// Whether it has `<groups><exclude><group>`.
    pub fn excludes_groups(&self) -> bool {
        self.inside("groups")
            .flat_map(|groups| {
                groups
                    .split("<exclude>")
                    .skip(1)
                    .map(|rest| rest.split("</exclude>").next().unwrap_or(""))
            })
            .any(|exclude| exclude.contains("<group>"))
    }

    /// Additional files not covered by the default tests/ scan.
    pub fn tests_elsewhere(&self, root: &Path) -> Result<BTreeSet<String>> {
        let mut found = BTreeSet::new();
        for suites in self.inside("testsuites") {
            for (_, text) in elements(suites, "file") {
                let path = below(text)?;
                anyhow::ensure!(
                    path.ends_with(".php") && root.join(&path).is_file(),
                    "phpunit.xml: missing or unsupported file {text}"
                );
                check_path(root, &root.join(&path))?;
                found.insert(path);
            }
            for (tag, text) in elements(suites, "directory") {
                let suffix = attribute(tag, "suffix").unwrap_or_else(|| "Test.php".into());
                anyhow::ensure!(
                    suffix.ends_with(".php"),
                    "phpunit.xml: unsupported suffix {suffix:?} for {text}"
                );
                let pattern = below(text)?;
                // The normal scan already visits these folders and checks links.
                if suffix == "Test.php"
                    && pattern.starts_with("tests/")
                    && !pattern.starts_with("tests/Browser")
                    && !pattern.contains(['*', '?', '['])
                {
                    continue;
                }
                for folder in folders(root, &pattern)? {
                    collect(root, &folder, &suffix, &mut found)?;
                }
            }
        }
        found.retain(|file| !super::is_test(file));
        Ok(found)
    }

    fn inside<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a str> {
        let close = format!("</{name}>");
        self.xml
            .split(&format!("<{name}"))
            .skip(1)
            .filter_map(|rest| rest.trim_start().strip_prefix('>'))
            .map(move |rest| rest.split(close.as_str()).next().unwrap_or(""))
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn tags<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a str> {
        self.xml
            .split(&format!("<{name} "))
            .skip(1)
            .map(|rest| rest.split('>').next().unwrap_or(""))
            .collect::<Vec<_>>()
            .into_iter()
    }
}

/// Each `<name ...>text</name>`: its attributes and its text.
fn elements<'a>(xml: &'a str, name: &str) -> Vec<(&'a str, &'a str)> {
    let open = format!("<{name}");
    xml.split(open.as_str())
        .skip(1)
        .filter_map(|rest| {
            let (tag, rest) = rest.split_once('>')?;
            Some((tag, rest.split('<').next()?.trim()))
        })
        .collect()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag.trim_start();
    loop {
        let (key, tail) = rest.split_once('=')?;
        let tail = tail.trim_start();
        let quote = tail.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, next) = tail[1..].split_once(quote)?;
        if key.trim_end() == name {
            return Some(unescape(value));
        }
        rest = next.trim_start();
    }
}

fn unescape(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn below(text: &str) -> Result<String> {
    let decoded = unescape(text);
    let path = decoded.trim_start_matches("./").trim_end_matches('/');
    anyhow::ensure!(
        !path.is_empty()
            && !path.starts_with('/')
            && !path.split('/').any(|part| matches!(part, "." | ".." | "")),
        "phpunit.xml: unsupported test path {text:?}"
    );
    Ok(path.to_string())
}

/// The folders of a pattern such as `modules/*/tests`.
fn folders(root: &Path, pattern: &str) -> Result<Vec<PathBuf>> {
    let mut found = vec![root.to_path_buf()];
    for part in pattern.split('/') {
        if !part.contains(['*', '?', '[']) {
            found = found.into_iter().map(|folder| folder.join(part)).collect();
            continue;
        }
        let matches = globset::Glob::new(part)
            .with_context(|| format!("phpunit.xml: {pattern}"))?
            .compile_matcher();
        let mut next = BTreeSet::new();
        while let Some(folder) = found.pop() {
            if !folder.try_exists()? {
                continue;
            }
            if folder.is_symlink() && !super::follows_directory(&folder) {
                continue;
            }
            if part == "**" && !next.insert(folder.clone()) {
                continue;
            }
            for entry in fs::read_dir(&folder)? {
                let entry = entry?;
                if matches.is_match(entry.file_name()) && entry.path().is_dir() {
                    if part == "**" {
                        found.push(entry.path());
                    } else {
                        next.insert(entry.path());
                    }
                }
            }
        }
        found = next.into_iter().collect();
    }
    found.retain(|folder| folder.is_dir());
    found.sort();
    Ok(found)
}

fn check_path(root: &Path, path: &Path) -> Result<()> {
    anyhow::ensure!(
        path.canonicalize()? == root.canonicalize()?.join(path.strip_prefix(root)?),
        "Linked PHPUnit path: {}",
        path.display()
    );
    Ok(())
}

fn collect(root: &Path, folder: &Path, suffix: &str, found: &mut BTreeSet<String>) -> Result<()> {
    // Reject links only if they lead to a selected test. Do not follow cycles.
    if folder.is_symlink() && !super::follows_directory(folder) {
        return Ok(());
    }
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(root, &path, suffix, found)?;
        } else if path.to_string_lossy().ends_with(suffix) {
            check_path(root, &path)?;
            found.insert(path.strip_prefix(root)?.to_string_lossy().into_owned());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Phpunit;
    use std::fs;

    fn with(name: &str, xml: &str) -> (tempfile::TempDir, Phpunit) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(name), xml).unwrap();
        let phpunit = Phpunit::read(dir.path()).unwrap();
        (dir, phpunit)
    }

    #[test]
    fn unreadable_xml_cannot_silently_hide_modules() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("phpunit.xml"), [0xff, 0xfe]).unwrap();
        fs::write(dir.path().join("phpunit.xml.dist"), "<phpunit/>").unwrap();
        let error = Phpunit::read(dir.path()).err().unwrap().to_string();
        assert!(
            error.contains("phpunit.xml") && error.contains("UTF-8"),
            "{error}"
        );
    }

    #[test]
    fn reads_the_excluded_groups() {
        let with = |xml| with("phpunit.xml", xml).1.excludes_groups();
        assert!(with(
            "<phpunit><groups>\n<exclude>\n<group>load</group>\n</exclude></groups></phpunit>"
        ));
        assert!(!with(
            "<phpunit><groups><include><group>load</group></include></groups></phpunit>"
        ));
        assert!(!with(
            "<phpunit><source><exclude><file>a.php</file></exclude></source></phpunit>"
        ));
        assert!(!with(
            "<phpunit><!-- <groups><exclude><group>x</group></exclude></groups> --></phpunit>"
        ));
    }

    #[test]
    fn reads_env_and_server_as_phpunit_does() {
        let (_dir, phpunit) = with(
            "phpunit.xml.dist",
            r#"<php>
                <env name="A" value="x &amp; y"/>
                <env force="true" name="B" value="2"/>
                <!-- <env name="C" value="3"/> -->
                <server name="D" value=""/>
            </php>"#,
        );
        let variable = |name: &str, value: &str, forced| (name.into(), value.into(), forced);
        assert_eq!(
            phpunit.variables(),
            [
                variable("A", "x & y", false),
                variable("B", "2", true),
                variable("D", "", true)
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_selected_linked_tests_stop_discovery() {
        let (dir, xml) = with(
            "phpunit.xml",
            "<testsuites><directory>modules/**/tests</directory><directory>tests</directory></testsuites>",
        );
        let other = tempfile::tempdir().unwrap();
        for name in ["tests", "modules"] {
            let folder = dir.path().join(name);
            fs::create_dir(&folder).unwrap();
            std::os::unix::fs::symlink(other.path(), folder.join("linked")).unwrap();
        }
        fs::create_dir(other.path().join("tests")).unwrap();
        fs::write(other.path().join("tests/fixture.php"), "<?php").unwrap();
        assert!(xml.tests_elsewhere(dir.path()).unwrap().is_empty());
        fs::write(other.path().join("tests/LinkedTest.php"), "<?php").unwrap();
        assert!(xml.tests_elsewhere(dir.path()).is_err());
    }

    #[test]
    fn phpunit_entries_are_discovered_or_named_in_an_error() {
        let (dir, xml) = with(
            "phpunit.xml",
            r#"<testsuites ><testsuite name="Cases">
            <directory>modules/**/tests</directory>
            <directory suffix = '.spec.php'>tests/Unit</directory>
            <file>tests/smoke.php</file>
        </testsuite></testsuites>"#,
        );
        let files = [
            "modules/tests/ZeroTest.php",
            "modules/a/b/tests/DeepTest.php",
            "tests/Unit/a.spec.php",
            "tests/smoke.php",
        ];
        for file in files {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "<?php").unwrap();
        }
        assert_eq!(
            xml.tests_elsewhere(dir.path()).unwrap(),
            files.map(String::from).into()
        );
        for entry in ["../ext", ".", "/absolute"] {
            let (_, xml) = with(
                "phpunit.xml",
                &format!("<testsuites><directory>{entry}</directory></testsuites>"),
            );
            assert!(
                xml.tests_elsewhere(dir.path())
                    .unwrap_err()
                    .to_string()
                    .contains(&format!("{entry:?}"))
            );
        }
        let (_, xml) = with(
            "phpunit.xml",
            "<testsuites><directory suffix='.phtml'>tests</directory></testsuites>",
        );
        assert!(
            xml.tests_elsewhere(dir.path())
                .unwrap_err()
                .to_string()
                .contains(".phtml")
        );
    }

    #[test]
    fn finds_the_tests_that_are_not_below_tests() {
        let (dir, phpunit) = with(
            "phpunit.xml",
            r#"<testsuites>
                <testsuite name="Unit"><directory>tests/Unit</directory></testsuite>
                <testsuite name="Modules"><directory>./modules/*/tests/</directory></testsuite>
                <testsuite name="Views"><directory suffix=".test.php">resources/views</directory></testsuite>
                <testsuite name="One"><file>src/OneTest.php</file><directory>gone</directory></testsuite>
            </testsuites>
            <source><include><directory>app</directory></include></source>"#,
        );
        for file in [
            "tests/Unit/ATest.php",
            "modules/shop/tests/Feature/BuyTest.php",
            "modules/shop/tests/Helper.php",
            "modules/shop/src/NotATest.php",
            "resources/views/pages/show.test.php",
            "resources/views/pages/show.blade.php",
            "src/OneTest.php",
            "app/ContestTest.php",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "<?php").unwrap();
        }
        let found = phpunit.tests_elsewhere(dir.path()).unwrap();
        assert_eq!(
            found.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "modules/shop/tests/Feature/BuyTest.php",
                "resources/views/pages/show.test.php",
                "src/OneTest.php"
            ]
        );
    }
}
