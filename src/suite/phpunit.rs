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
    pub fn read(root: &Path) -> Self {
        let text = FILES
            .iter()
            .find_map(|name| fs::read_to_string(root.join(name)).ok())
            .unwrap_or_default();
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

    /// The files of its test suites that are not below `tests/`, such as those of each module.
    pub fn tests_elsewhere(&self, root: &Path) -> Result<BTreeSet<String>> {
        let mut found = BTreeSet::new();
        for suites in self.inside("testsuites") {
            for (_, text) in elements(suites, "file") {
                if let Some(path) = below(text)
                    && root.join(&path).is_file()
                {
                    found.insert(path);
                }
            }
            for (tag, text) in elements(suites, "directory") {
                let suffix = attribute(tag, "suffix").unwrap_or_else(|| "Test.php".into());
                // What the suite knows of each test is its path, with .php at the end.
                if !suffix.ends_with(".php") {
                    continue;
                }
                let Some(pattern) = below(text) else { continue };
                for folder in folders(root, &pattern)? {
                    collect(root, &folder, &suffix, &mut found)?;
                }
            }
        }
        Ok(found)
    }

    fn inside<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a str> {
        let close = format!("</{name}>");
        self.xml
            .split(&format!("<{name}>"))
            .skip(1)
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
    let at = tag
        .match_indices(&format!("{name}=\""))
        .find(|(at, _)| *at == 0 || tag.as_bytes()[at - 1].is_ascii_whitespace())?
        .0;
    let value = tag[at + name.len() + 2..].split('"').next()?;
    Some(
        value
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// A path of the application out of `tests/`, whose files the suite always has.
fn below(text: &str) -> Option<String> {
    let path = text.trim_start_matches("./").trim_end_matches('/');
    let outside = path.is_empty()
        || path == "."
        || path.starts_with('/')
        || path.split('/').any(|part| part == "..");
    (!outside && path != "tests" && !path.starts_with("tests/")).then(|| path.to_string())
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
        let mut next = Vec::new();
        for folder in found {
            for entry in fs::read_dir(&folder).into_iter().flatten() {
                let entry = entry?;
                if matches.is_match(entry.file_name()) && entry.path().is_dir() {
                    next.push(entry.path());
                }
            }
        }
        found = next;
    }
    found.retain(|folder| folder.is_dir());
    found.sort();
    Ok(found)
}

fn collect(root: &Path, folder: &Path, suffix: &str, found: &mut BTreeSet<String>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(root, &path, suffix, found)?;
        } else if path.to_string_lossy().ends_with(suffix) {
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
        let phpunit = Phpunit::read(dir.path());
        (dir, phpunit)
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
