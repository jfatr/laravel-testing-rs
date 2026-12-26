//! An application with tests, and `suite` over it with a translator that translates nothing. The
//! contexts map is the one that the real contexts.php writes, with the Pest of pest.php.
#![allow(dead_code)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const AUTOLOAD: &str = include_str!("pest.php");

/// `php` in the PATH of `suite`. FAIL: contexts.php ends badly. SLOW: seconds that Pest takes.
const PHP: &str = r#"#!/bin/sh
for argument; do last=$argument; done
case "$*" in
*source.php*) exec "$PHP" "$TRANSLATOR" "$last" ;;
*contexts.php*)
    printf 'ask %s\n' "$(cat "$last")" >> "$ASKED"
    [ "$FAIL" ] && exit 1
    "$PHP" "$@" || exit 1
    sleep "$SLOW"
    ;;
*) echo "unexpected php $*"; exit 1 ;;
esac
"#;

/// Writes a manifest with the sha256 of each test and no case, so there is nothing to run.
const TRANSLATOR: &str = r#"<?php
$options = json_decode(file_get_contents($argv[1]), true);
$files = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator('tests', FilesystemIterator::SKIP_DOTS)) as $file)
    if (str_ends_with((string)$file, 'Test.php') && (!$options['only'] || in_array((string)$file, $options['only'], true)))
        $files[(string)$file] = ['sha256'=>hash_file('sha256', (string)$file), 'cases'=>[], 'inactive'=>[]];
file_put_contents($options['target'].'/manifest.json', json_encode((object)$files, JSON_UNESCAPED_SLASHES));
"#;

pub fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub fn parser() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tenancy/vendor/nikic/php-parser")
}

pub struct Project {
    pub base: PathBuf,
    php: String,
    _folder: tempfile::TempDir,
}

pub struct Run {
    pub success: bool,
    pub text: String,
    /// What contexts.php was started for in this run, `ask ["tests/ATest.php"]`, and `write` if
    /// `suite` wrote the map.
    pub asked: Vec<String>,
}

impl Project {
    /// An application with these files in `tests/`, and a test case for the tests of `tests/Feature`.
    pub fn new(files: &[(&str, &str)]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path().canonicalize().unwrap();
        let output = Command::new("php")
            .args(["-r", "echo PHP_BINARY;"])
            .output()
            .unwrap();
        let project = Project {
            php: String::from_utf8(output.stdout).unwrap(),
            _folder: folder,
            base,
        };
        let base = &project.base;
        write(&base.join("app/bootstrap/app.php"), "<?php\n");
        write(&base.join("app/vendor/autoload.php"), AUTOLOAD);
        write(
            &base.join("app/phpunit.xml"),
            "<phpunit><groups><exclude><group>load</group></exclude></groups></phpunit>",
        );
        project.test(
            "TestCase.php",
            "<?php\nnamespace Tests;\nabstract class TestCase {}\n",
        );
        project.test(
            "Pest.php",
            "<?php\nuses(Tests\\TestCase::class)->in('Feature');\n",
        );
        std::fs::create_dir_all(base.join("app/tests/Feature")).unwrap();
        for (file, text) in files {
            project.test(file, text);
        }
        std::fs::create_dir(base.join("translated")).unwrap();
        write(
            &base.join("laravel-testing.toml"),
            "root = \"app\"\ntests = \"translated\"\ncontexts = \"translated/contexts.php\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n",
        );
        write(&base.join("translator.php"), TRANSLATOR);
        let php = base.join("bin/php");
        write(&php, PHP);
        std::fs::set_permissions(&php, std::fs::Permissions::from_mode(0o755)).unwrap();
        project
    }

    pub fn test(&self, file: &str, text: &str) {
        write(&self.base.join("app/tests").join(file), text);
    }

    pub fn delete(&self, file: &str) {
        std::fs::remove_file(self.base.join("app/tests").join(file)).unwrap();
    }

    pub fn suite(&self, arguments: &[&str]) -> Run {
        self.suite_with(arguments, "", "0")
    }

    pub fn suite_with(&self, arguments: &[&str], fail: &str, slow: &str) -> Run {
        let asked = tempfile::NamedTempFile::new().unwrap();
        let path = std::env::var("PATH").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
            .current_dir(&self.base)
            .env(
                "PATH",
                format!("{}:{path}", self.base.join("bin").display()),
            )
            // GitHub sets it for a pull request, and it is the base of --tia.
            .env_remove("GITHUB_BASE_REF")
            .env("PHP", &self.php)
            .env("TRANSLATOR", self.base.join("translator.php"))
            .env("PARSER", parser())
            .env("ASKED", asked.path())
            .env("FAIL", fail)
            .env("SLOW", slow)
            .arg("suite")
            .args(arguments)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr);
        let written = format!("Wrote {}\n", self.map().display());
        let asked = std::fs::read_to_string(asked.path()).unwrap();
        Run {
            success: output.status.success(),
            asked: asked
                .lines()
                .chain(text.contains(&written).then_some("write"))
                .map(String::from)
                .collect(),
            text,
        }
    }

    /// `suite` that ends well, and its `asked`.
    pub fn runs(&self, arguments: &[&str]) -> Vec<String> {
        let run = self.suite(arguments);
        assert!(run.success, "{arguments:?}: {}", run.text);
        run.asked
    }

    pub fn map(&self) -> PathBuf {
        self.base.join("translated/contexts.php")
    }

    /// The map loads. Each test file in it, with the traits of its class, or `gone` if PHP cannot
    /// declare it. One process for each, as PHP 8.4 stops there.
    pub fn loaded(&self) -> String {
        let load = self.base.join("load.php");
        write(
            &load,
            r#"<?php
ini_set('display_errors','stderr');
require 'vendor/autoload.php';
$map = require $argv[1];
if (!isset($argv[2])) exit(implode("\n",array_keys($map)));
$class = $map[$argv[2]];
echo $class ? implode(',',array_diff(class_uses($class),['PestRustUnit\FeatureLifecycle'])) : 'none';
"#,
        );
        let php = |file: Option<&str>| {
            Command::new(&self.php)
                .current_dir(self.base.join("app"))
                .env("PARSER", parser())
                .arg(&load)
                .arg(self.map())
                .args(file)
                .output()
                .unwrap()
        };
        let all = php(None);
        assert!(
            all.status.success(),
            "{}",
            String::from_utf8_lossy(&all.stderr)
        );
        let files = String::from_utf8(all.stdout).unwrap();
        let entries: Vec<String> = files
            .lines()
            .map(|file| {
                let output = php(Some(file));
                let traits = String::from_utf8(output.stdout).unwrap();
                let name = Path::new(file).file_stem().unwrap().to_str().unwrap();
                format!(
                    "{name}:{}",
                    if output.status.success() {
                        &traits
                    } else {
                        "gone"
                    }
                )
            })
            .collect();
        entries.join(" ")
    }
}
