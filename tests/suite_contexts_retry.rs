#![cfg(unix)]
//! `suite` keeps Pest's answer for each test file, and the contexts map that comes from the answers.
mod support;
use serde_json::{Value, json};
use support::Project;

const PLAIN: &str = "<?php\nit('works');\n";
const TRAIT: &str = "<?php\nnamespace Tests;\ntrait Extra {}\n";
const EXTRA: &str = "<?php\nuses(Tests\\Extra::class);\nit('works');\n";
const A: &str = r#"ask ["tests/Feature/ATest.php"]"#;
const ALL: &str = "ask []";

fn project() -> Project {
    let project = Project::new(&[
        ("Extra.php", TRAIT),
        ("Feature/ATest.php", PLAIN),
        ("Feature/BTest.php", PLAIN),
    ]);
    project.runs(&["test"]);
    assert_eq!(project.loaded(), "ATest: BTest:");
    // Nothing changed, so PHP does not even start.
    assert!(project.runs(&["test"]).is_empty());
    project
}

#[test]
fn a_context_that_could_not_be_written_is_asked_for_again() {
    let project = project();
    project.test("Feature/ATest.php", EXTRA);
    let run = project.suite_with(&["test"], "yes", "0");
    assert!(!run.success && run.asked == [A, ALL], "{}", run.text);
    // Nothing can take the place of a folder.
    std::fs::remove_file(project.map()).unwrap();
    std::fs::create_dir(project.map()).unwrap();
    let run = project.suite(&["test"]);
    assert!(!run.success && run.asked == [A], "{}", run.text);
    assert!(run.text.contains("Cannot write"), "{}", run.text);
    for file in ["contexts.php.tmp", "contexts.answers.json.tmp"] {
        assert!(!project.base.join("translated").join(file).exists());
    }
    std::fs::remove_dir(project.map()).unwrap();
    assert_eq!(project.runs(&["test"]), [A, "write"]);
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:");
}

#[test]
fn a_test_that_suite_translate_translated_has_its_context_asked_for() {
    let project = project();
    project.test("Feature/ATest.php", EXTRA);
    assert!(project.runs(&["translate"]).is_empty());
    assert_eq!(project.runs(&["test"]), [A, "write"]);
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:");
}

#[test]
fn a_change_that_keeps_the_context_does_not_write_the_map() {
    let project = project();
    project.test("Feature/ATest.php", &PLAIN.replace("works", "also works"));
    assert_eq!(project.runs(&["test"]), [A]);
    assert!(project.runs(&["test"]).is_empty());
}

#[test]
fn a_map_that_is_not_the_one_of_the_answers_is_written_again() {
    let project = project();
    let old = std::fs::read(project.map()).unwrap();
    project.test("Feature/ATest.php", EXTRA);
    project.runs(&["test"]);
    // Such as a merge that takes the map of the other branch.
    std::fs::write(project.map(), old).unwrap();
    assert_eq!(
        project.runs(&["test", "tests/Feature/BTest.php"]),
        ["write"]
    );
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:");
    project.test("Feature/ATest.php", "<?php\nit('works')->group('load');\n");
    project.runs(&["test"]);
    std::fs::write(project.base.join("translated/feature-excluded.json"), "{}").unwrap();
    assert!(project.runs(&["test"]).is_empty());
    let excluded = std::fs::read(project.base.join("translated/feature-excluded.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&excluded).unwrap(),
        json!({"tests/Feature/ATest.php": ["it works"]})
    );
}

#[test]
fn two_runs_at_once_keep_the_answers_of_both() {
    let project = project();
    project.test("Feature/ATest.php", EXTRA);
    project.test("Feature/BTest.php", EXTRA);
    std::thread::scope(|scope| {
        // Pest has answered both before either writes the map.
        for file in ["tests/Feature/ATest.php", "tests/Feature/BTest.php"] {
            let project = &project;
            scope.spawn(move || {
                let run = project.suite_with(&["test", file], "", "1");
                assert!(run.success, "{}", run.text);
            });
        }
    });
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:Tests\\Extra");
    assert!(project.runs(&["test"]).is_empty());
}

#[test]
fn the_uses_that_a_test_gives_to_others_ask_for_all() {
    let project = project();
    let gives = "<?php\nuses(Tests\\Extra::class)->in('Feature');\nit('works');\n";
    project.test("GivesTest.php", gives);
    // Pest is asked for one, and answers for all.
    assert_eq!(
        project.runs(&["test", "tests/GivesTest.php"]),
        [r#"ask ["tests/GivesTest.php"]"#, "write"]
    );
    assert_eq!(
        project.loaded(),
        "ATest:Tests\\Extra BTest:Tests\\Extra GivesTest:none"
    );
    project.test("GivesTest.php", PLAIN);
    assert_eq!(
        project.runs(&["test", "tests/Feature/ATest.php"]),
        [ALL, "write"]
    );
    assert_eq!(project.loaded(), "ATest: BTest: GivesTest:none");
    project.test("GivesTest.php", gives);
    project.runs(&["test"]);
    project.delete("GivesTest.php");
    assert_eq!(
        project.runs(&["test", "tests/Feature/ATest.php"]),
        [ALL, "write"]
    );
    assert_eq!(project.loaded(), "ATest: BTest:");
}

#[test]
fn a_run_without_the_answers_for_all_asks_for_all_once() {
    let project = project();
    let path = project.base.join("translated/contexts.answers.json");
    let answers = std::fs::read_to_string(&path).unwrap();
    let mut other: Value = serde_json::from_str(&answers).unwrap();
    other["files"]["tests/Feature/ATest.php"]["by"] = json!("another version");
    // None, a merge that is not finished, and the one of a merge with another version.
    for text in ["", "<<<<<<< HEAD", &other.to_string()] {
        std::fs::write(&path, text).unwrap();
        assert_eq!(
            project.runs(&["test", "tests/Feature/BTest.php"]),
            [ALL],
            "{text}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), answers);
    }
}

#[test]
fn answers_that_change_while_pest_works_are_not_taken_for_all() {
    let project = project();
    project.test("Feature/ATest.php", EXTRA);
    std::thread::scope(|scope| {
        let run = scope.spawn(|| project.suite_with(&["test"], "", "2"));
        std::thread::sleep(std::time::Duration::from_secs(1));
        std::fs::remove_file(project.base.join("translated/contexts.answers.json")).unwrap();
        let run = run.join().unwrap();
        assert!(
            run.success && run.asked == [A, ALL, "write"],
            "{:?}",
            run.asked
        );
    });
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:");
}

#[test]
fn a_file_without_pest_tests_is_asked_for_once() {
    let project = project();
    project.test("PlainTest.php", "<?php\nabstract class PlainTest {}\n");
    assert_eq!(project.runs(&["test"]), [r#"ask ["tests/PlainTest.php"]"#]);
    assert!(project.runs(&["test"]).is_empty());
    assert_eq!(project.loaded(), "ATest: BTest:");
}

#[test]
fn suite_contexts_works_before_the_first_translation() {
    let project = Project::new(&[("Extra.php", TRAIT), ("Feature/ATest.php", EXTRA)]);
    assert_eq!(project.runs(&["contexts"]), [ALL, "write"]);
    assert_eq!(project.loaded(), "ATest:Tests\\Extra");
    assert!(!project.base.join("translated/manifest.json").exists());
    project.runs(&["test"]);
    project.test("Pest.php", "<?php\n");
    // A change in what the tests share needs the whole map.
    assert_eq!(project.runs(&["contexts"]), [ALL, "write"]);
    assert_eq!(project.loaded(), "ATest:none");
}

#[test]
fn a_test_without_translation_stays_in_the_map() {
    let project = Project::new(&[("Feature/ATest.php", PLAIN), ("Feature/BTest.php", PLAIN)]);
    project.runs(&["contexts"]);
    project.runs(&["test", "tests/Feature/ATest.php"]);
    assert_eq!(project.loaded(), "ATest: BTest:");
}

#[test]
fn another_trait_for_every_class_writes_the_map() {
    let project = project();
    let config = project.base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("trait = \"Tests\\\\Extra\"\n{text}")).unwrap();
    let asked = project.runs(&["test"]);
    assert_eq!(asked.last().unwrap(), "write");
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:Tests\\Extra");
    assert!(project.runs(&["test"]).is_empty());
}

#[test]
fn an_empty_trait_for_every_class_is_none() {
    let project = project();
    let config = project.base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("trait = \"\"\n{text}")).unwrap();
    project.runs(&["test"]);
    assert_eq!(project.loaded(), "ATest: BTest:");
}

#[test]
fn the_answers_never_take_the_place_of_another_file_of_the_suite() {
    for name in ["manifest", "feature-excluded"] {
        let load = "<?php\nit('waits')->group('load');\n";
        let project = Project::new(&[("Feature/ATest.php", load)]);
        project.runs(&["translate"]);
        project.runs(&["contexts"]);
        let file = project.base.join(format!("translated/{name}.json"));
        let old = std::fs::read_to_string(&file).unwrap();
        let config = project.base.join("laravel-testing.toml");
        let text = std::fs::read_to_string(&config).unwrap();
        let map = format!("translated/{name}.php");
        std::fs::write(&config, text.replace("translated/contexts.php", &map)).unwrap();
        // Another name for the answers, or an error that says why not.
        project.suite(&["contexts"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), old, "{name}");
    }
}

#[test]
fn a_map_that_cannot_be_written_keeps_the_list_of_excluded_tests() {
    let project = Project::new(&[("Feature/ATest.php", "<?php\nit('waits')->group('slow');\n")]);
    project.runs(&["contexts"]);
    let excluded = project.base.join("translated/feature-excluded.json");
    let old = std::fs::read_to_string(&excluded).unwrap();
    let xml = project.base.join("app/phpunit.xml");
    let text = std::fs::read_to_string(&xml).unwrap();
    std::fs::write(&xml, text.replace("load", "slow")).unwrap();
    project.test("Pest.php", "<?php\n");
    // Nothing can be written where a folder is.
    let stage = project.base.join("translated/contexts.php.tmp");
    std::fs::create_dir(&stage).unwrap();
    let run = project.suite(&["contexts"]);
    assert!(!run.success, "{}", run.text);
    assert_eq!(std::fs::read_to_string(&excluded).unwrap(), old);
    std::fs::remove_dir(&stage).unwrap();
    project.runs(&["contexts"]);
    assert_ne!(std::fs::read_to_string(&excluded).unwrap(), old);
}

#[test]
fn a_test_without_translation_keeps_the_uses_that_another_file_gives_it() {
    let gives = "<?php\nuses(Tests\\Extra::class)->in('Feature');\n";
    let project = Project::new(&[
        ("Extra.php", TRAIT),
        ("GivesTest.php", gives),
        ("Feature/ATest.php", PLAIN),
    ]);
    project.runs(&["contexts"]);
    assert_eq!(project.loaded(), "ATest:Tests\\Extra");
    project.test("NewTest.php", PLAIN);
    project.runs(&["test", "tests/NewTest.php"]);
    assert_eq!(project.loaded(), "ATest:Tests\\Extra NewTest:none");
}

#[test]
fn a_broken_test_does_not_stop_another_one() {
    let project = Project::new(&[
        ("Extra.php", TRAIT),
        ("Feature/ATest.php", PLAIN),
        ("Feature/BTest.php", PLAIN),
    ]);
    project.runs(&["contexts"]);
    project.test("Feature/ATest.php", EXTRA);
    project.test("Feature/BTest.php", "<?php\nit(");
    assert_eq!(
        project.runs(&["test", "tests/Feature/ATest.php"]),
        [A, "write"]
    );
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:");
}

#[test]
fn an_answer_always_has_the_uses_of_another_file() {
    let gives = "<?php\nuses(Tests\\Extra::class)->in('Feature');\n";
    let project = Project::new(&[
        ("Extra.php", TRAIT),
        ("GivesTest.php", gives),
        ("Feature/ATest.php", PLAIN),
        ("Feature/BTest.php", PLAIN),
    ]);
    project.runs(&["contexts"]);
    assert!(
        project
            .runs(&["test", "tests/Feature/ATest.php"])
            .is_empty()
    );
    project.test("Feature/ATest.php", &PLAIN.replace("works", "also works"));
    // Pest cannot load all the files, so it does not see the uses() of GivesTest.php.
    project.test("Feature/BTest.php", "<?php\nit(");
    assert!(!project.suite(&["test", "tests/Feature/ATest.php"]).success);
    project.test("Feature/BTest.php", PLAIN);
    assert_eq!(project.runs(&["test", "tests/Feature/ATest.php"]), [ALL]);
    assert_eq!(project.loaded(), "ATest:Tests\\Extra BTest:Tests\\Extra");
    // `suite translate` forgets a deleted test, and its answer stays until all are asked for.
    project.delete("GivesTest.php");
    project.runs(&["translate"]);
    assert_eq!(
        project.runs(&["test", "tests/Feature/ATest.php"]),
        [ALL, "write"]
    );
    assert_eq!(project.loaded(), "ATest: BTest:");
}

#[test]
fn an_edited_test_does_not_make_tia_run_everything() {
    let project = project();
    let git = |arguments: &[&str]| {
        let output = std::process::Command::new("git")
            .current_dir(&project.base)
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(arguments)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    // The base also has the files of this harness, which change with each run.
    std::fs::write(
        project.base.join(".git/info/exclude"),
        "/*\n!/app\n!/translated\n!/laravel-testing.toml\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "one"]);
    git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    project.test("Feature/ATest.php", &PLAIN.replace("works", "also works"));
    project.runs(&["test"]);
    // A file without cases is not selected, and the translator of these tests gives none.
    let manifest = project.base.join("translated/manifest.json");
    let mut rows: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    rows["tests/Feature/ATest.php"]["cases"] = json!([["also works", "also works"]]);
    std::fs::write(&manifest, rows.to_string()).unwrap();
    let answers = project.base.join("translated/contexts.answers.json");
    let old = std::fs::read(&answers).unwrap();
    let run = project.suite(&["impact"]);
    assert!(run.text.contains("TIA: 1 of 2 test files"), "{}", run.text);
    assert_eq!(std::fs::read(&answers).unwrap(), old);
    // The map says what changed for the tests, so it can still be any of them.
    project.test("Feature/ATest.php", EXTRA);
    project.runs(&["test"]);
    let run = project.suite(&["impact"]);
    assert!(run.text.contains("contexts.php changed"), "{}", run.text);
}

#[test]
fn a_file_that_the_tests_read_as_they_load_refreshes_the_answers() {
    let groups = |name: &str| {
        format!("<?php\nnamespace Tests;\nfinal class Groups {{ const SLOW = '{name}'; }}\n")
    };
    let project = Project::new(&[
        ("Groups.php", &groups("load")),
        (
            "Feature/ATest.php",
            "<?php\nit('works')->group(Tests\\Groups::SLOW);\n",
        ),
        ("Feature/BTest.php", PLAIN),
    ]);
    project.runs(&["test"]);
    let excluded = || {
        let list = project.base.join("translated/feature-excluded.json");
        serde_json::from_slice::<Value>(&std::fs::read(list).unwrap()).unwrap()
    };
    assert_eq!(excluded(), json!({"tests/Feature/ATest.php": ["it works"]}));
    assert!(project.runs(&["test"]).is_empty());
    project.test("Groups.php", &groups("other"));
    assert!(project.runs(&["test"]).contains(&ALL.to_string()));
    assert_eq!(excluded(), json!({}));
    assert!(project.runs(&["test"]).is_empty());
}

#[test]
fn shared_pest_inputs_refresh_answers() {
    let project = project();
    for file in [
        "tests/Pest.php",
        "tests/TestCase.php",
        "tests/Helpers.php",
        "tests/Expectations/Money.php",
        "phpunit.xml",
    ] {
        let path = project.base.join("app").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut bytes = std::fs::read(&path).unwrap_or_default();
        bytes.extend_from_slice(b"\n");
        std::fs::write(path, bytes).unwrap();
        assert!(project.runs(&["test"]).contains(&ALL.to_string()), "{file}");
    }
    // Another file, such as a broken one, does not stop the tests that do not use it.
    for file in ["tests/Datasets/Names.php", "tests/Support/row.php"] {
        let path = project.base.join("app").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "<?php\n").unwrap();
        assert!(project.runs(&["test"]).is_empty(), "{file}");
    }
}

#[test]
fn the_lock_file_travels_with_the_answers() {
    let project = project();
    let root = project.base.join("app");
    std::fs::write(root.join("composer.lock"), "{}").unwrap();
    assert!(project.runs(&["test"]).contains(&ALL.to_string()));
    std::fs::create_dir_all(root.join("vendor/composer")).unwrap();
    for path in ["one", "two"] {
        std::fs::write(
            root.join("vendor/composer/installed.json"),
            json!({"packages":[{"name":"a/b","install-path":path}]}).to_string(),
        )
        .unwrap();
        assert!(project.runs(&["test"]).is_empty());
    }
}

#[test]
fn a_link_to_an_ancestor_ends_the_search() {
    let project = project();
    let tests = project.base.join("app/tests");
    std::fs::write(
        project.base.join("app/phpunit.xml"),
        "<testsuites><directory>tests/Feature</directory></testsuites>",
    )
    .unwrap();
    project.runs(&["test"]);
    std::os::unix::fs::symlink("missing", tests.join("fixture.json")).unwrap();
    std::os::unix::fs::symlink(&tests, tests.join("Feature/back")).unwrap();
    assert!(project.runs(&["test"]).is_empty());
    std::os::unix::fs::symlink("ATest.php", tests.join("Feature/LinkedTest.php")).unwrap();
    let run = project.suite(&["test"]);
    assert!(
        !run.success && run.text.contains("LinkedTest.php"),
        "{}",
        run.text
    );
}
