#![cfg(unix)]
//! The contexts map loads whatever happens to the test cases and the traits of its tests.
mod support;
use support::Project;

const HOME: &str = "<?php\nuses(Tests\\OldTrait::class);\nit('is home');\n";
const OTHER: &str = "<?php\nit('is other');\n";
const OLD: &str = "<?php\nnamespace Tests;\ntrait OldTrait {}\n";
const NEW: &str = "<?php\nnamespace Tests;\ntrait NewTrait {}\n";
/// A trait whose name is not its file's, so nothing loads it but the test file.
const LOCAL: &str =
    "<?php\nnamespace Tests;\ntrait Shared { public int $number = 1; }\n\\it('is local');\n";
const SHARES: &str = "<?php\nuses(Tests\\Shared::class);\nit('is home');\n";

/// An application whose map has these tests.
fn mapped(files: &[(&str, &str)]) -> Project {
    let project = Project::new(files);
    project.runs(&["test"]);
    project
}

#[test]
fn the_map_loads_after_a_test_changes_a_trait_that_is_deleted() {
    let project = mapped(&[
        ("OldTrait.php", OLD),
        ("NewTrait.php", NEW),
        ("Feature/HomeTest.php", HOME),
        ("Feature/OtherTest.php", OTHER),
    ]);
    assert_eq!(project.loaded(), "HomeTest:Tests\\OldTrait OtherTest:");
    project.delete("OldTrait.php");
    project.test(
        "Feature/HomeTest.php",
        &HOME.replace("OldTrait", "NewTrait"),
    );
    assert_eq!(
        project.runs(&["test", "tests/Feature/HomeTest.php"]),
        [r#"ask ["tests/Feature/HomeTest.php"]"#, "write"]
    );
    assert_eq!(project.loaded(), "HomeTest:Tests\\NewTrait OtherTest:");
}

#[test]
fn a_deleted_test_leaves_the_map_with_the_trait_that_only_it_used() {
    let project = mapped(&[
        ("OldTrait.php", OLD),
        ("Feature/HomeTest.php", HOME),
        ("Feature/OtherTest.php", OTHER),
    ]);
    project.delete("OldTrait.php");
    project.delete("Feature/HomeTest.php");
    assert_eq!(
        project.runs(&["test", "tests/Feature/OtherTest.php"]),
        ["write"]
    );
    assert_eq!(project.loaded(), "OtherTest:");
}

#[test]
fn a_test_whose_trait_is_gone_does_not_stop_the_others() {
    let project = mapped(&[
        ("OldTrait.php", OLD),
        ("Feature/HomeTest.php", HOME),
        ("Feature/OtherTest.php", OTHER),
    ]);
    project.delete("OldTrait.php");
    project.test("Feature/NewTest.php", OTHER);
    let run = project.suite(&["test", "tests/Feature/NewTest.php"]);
    assert!(run.success, "{}", run.text);
    assert_eq!(project.loaded(), "HomeTest:gone NewTest: OtherTest:");
}

#[test]
fn a_test_whose_trait_is_gone_does_not_stop_the_others_after_an_edit_of_a_trait() {
    let project = mapped(&[
        ("OldTrait.php", OLD),
        ("NewTrait.php", NEW),
        ("Feature/HomeTest.php", HOME),
        (
            "Feature/OtherTest.php",
            &HOME.replace("OldTrait", "NewTrait"),
        ),
    ]);
    project.delete("OldTrait.php");
    project.test(
        "NewTrait.php",
        &NEW.replace("{}", "{ public int $one = 1; }"),
    );
    let other = ["test", "tests/Feature/OtherTest.php"];
    assert_eq!(project.runs(&other), ["ask []"]);
    project.test("Feature/NewTest.php", OTHER);
    assert_eq!(
        project.runs(&["test", "tests/Feature/NewTest.php"]),
        ["ask []", r#"ask ["tests/Feature/NewTest.php"]"#, "write"]
    );
    assert_eq!(
        project.loaded(),
        "HomeTest:gone NewTest: OtherTest:Tests\\NewTrait"
    );
    // The answers of the others are still of the trait as it was, until all can be loaded.
    project.test("OldTrait.php", OLD);
    assert_eq!(project.runs(&other), ["ask []"]);
    assert!(project.runs(&other).is_empty());
}

#[test]
fn a_trait_that_leaves_its_test_file_leaves_the_map() {
    let project = mapped(&[
        ("NewTrait.php", NEW),
        ("Feature/ATest.php", LOCAL),
        ("Feature/HomeTest.php", SHARES),
    ]);
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(
        map.contains("// From tests/Feature/ATest.php\n") && map.contains("trait Shared"),
        "{map}"
    );
    assert_eq!(project.loaded(), "ATest: HomeTest:Tests\\Shared");
    project.test("Feature/ATest.php", OTHER);
    project.test(
        "Feature/HomeTest.php",
        &HOME.replace("OldTrait", "NewTrait"),
    );
    project.runs(&["test"]);
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(!map.contains("trait Shared"), "{map}");
    assert_eq!(project.loaded(), "ATest: HomeTest:Tests\\NewTrait");
}

#[test]
fn a_test_asked_for_alone_keeps_one_copy_of_the_trait_of_another_test_file() {
    let project = mapped(&[
        ("Feature/ATest.php", LOCAL),
        ("Feature/BTest.php", SHARES),
        ("Feature/HomeTest.php", SHARES),
    ]);
    // Another trait: the map is written again, with the answers it had for the other tests.
    project.test("NewTrait.php", NEW);
    project.test("Feature/NewTest.php", &HOME.replace("OldTrait", "NewTrait"));
    project.runs(&["test", "tests/Feature/NewTest.php"]);
    assert_eq!(
        project.loaded(),
        "ATest: BTest:Tests\\Shared HomeTest:Tests\\Shared NewTest:Tests\\NewTrait"
    );
}

#[test]
fn a_change_in_the_trait_of_another_test_file_reaches_the_map() {
    let project = mapped(&[
        ("Feature/ATest.php", LOCAL),
        ("Feature/HomeTest.php", SHARES),
    ]);
    project.test("Feature/ATest.php", &LOCAL.replace("= 1", "= 2"));
    // It is for every test that uses it, so all of them are asked for.
    assert_eq!(
        project.runs(&["test", "tests/Feature/HomeTest.php"]),
        ["ask []", "write"]
    );
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(map.contains("$number = 2"), "{map}");
}

#[test]
fn a_map_with_an_old_copy_of_a_trait_is_written_again() {
    let project = mapped(&[
        ("Feature/ATest.php", LOCAL),
        ("Feature/HomeTest.php", SHARES),
    ]);
    let old = std::fs::read(project.map()).unwrap();
    project.test("Feature/ATest.php", &LOCAL.replace("= 1", "= 2"));
    project.runs(&["test"]);
    // Such as a merge that takes the map of the other branch.
    std::fs::write(project.map(), old).unwrap();
    project.runs(&["test"]);
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(map.contains("$number = 2"), "{map}");
}

#[test]
fn a_trait_of_a_test_file_can_be_named_in_another_case() {
    let project = Project::new(&[
        ("Feature/ATest.php", LOCAL),
        ("Feature/HomeTest.php", &SHARES.replace("Shared", "shared")),
    ]);
    let run = project.suite(&["test"]);
    assert!(run.success, "{}", run.text);
    assert_eq!(
        project.loaded(),
        "ATest: HomeTest:Tests\\Shared",
        "{}",
        run.text
    );
}

#[test]
fn an_edit_outside_the_trait_of_a_test_file_leaves_the_map_as_it_was() {
    let project = mapped(&[
        ("Feature/ATest.php", LOCAL),
        ("Feature/HomeTest.php", SHARES),
    ]);
    let map = std::fs::read(project.map()).unwrap();
    project.test("Feature/ATest.php", &LOCAL.replace("is local", "is mine"));
    assert_eq!(project.runs(&["test"]), ["ask []"]);
    assert_eq!(std::fs::read(project.map()).unwrap(), map);
}

#[test]
fn a_trait_that_goes_back_to_what_it_was_goes_back_in_the_map() {
    let project = mapped(&[
        ("Feature/ATest.php", LOCAL),
        ("Feature/HomeTest.php", SHARES),
        ("Feature/OtherTest.php", OTHER),
    ]);
    project.test("Feature/ATest.php", &LOCAL.replace("= 1", "= 2"));
    // The run of another test writes the map with the trait as it is now, and only once.
    let other = ["test", "tests/Feature/OtherTest.php"];
    assert_eq!(project.runs(&other), ["ask []", "write"]);
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(map.contains("$number = 2"), "{map}");
    assert!(project.runs(&other).is_empty());
    project.test("Feature/ATest.php", LOCAL);
    assert_eq!(project.runs(&other), ["ask []", "write"]);
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(map.contains("$number = 1"), "{map}");
}

#[test]
fn a_trait_deleted_with_an_edit_of_a_test_that_is_not_selected_leaves_the_map() {
    let project = mapped(&[
        ("OldTrait.php", OLD),
        ("Feature/HomeTest.php", HOME),
        ("Feature/OtherTest.php", OTHER),
    ]);
    project.test("Feature/HomeTest.php", OTHER);
    project.delete("OldTrait.php");
    assert!(
        project
            .runs(&["test", "tests/Feature/OtherTest.php"])
            .is_empty()
    );
    assert_eq!(project.loaded(), "HomeTest:gone OtherTest:");
}

#[test]
fn a_new_name_of_the_trait_of_every_class_reaches_the_map_from_any_test() {
    let project = Project::new(&[
        ("OldTrait.php", OLD),
        ("Feature/HomeTest.php", OTHER),
        ("PlainTest.php", OTHER),
    ]);
    let config = project.base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    let named = |name| support::write(&config, &format!("trait = \"Tests\\\\{name}\"\n{text}"));
    named("OldTrait");
    project.runs(&["test"]);
    assert_eq!(project.loaded(), "HomeTest:Tests\\OldTrait PlainTest:none");
    project.delete("OldTrait.php");
    project.test("NewTrait.php", NEW);
    named("NewTrait");
    project.runs(&["test", "tests/PlainTest.php"]);
    assert_eq!(project.loaded(), "HomeTest:Tests\\NewTrait PlainTest:none");
}

/// Two parts of a class that exist and use something that is gone.
#[test]
fn a_part_that_cannot_be_loaded_does_not_stop_the_others() {
    let uses_old = "<?php\nnamespace Tests;\ntrait NewTrait { use OldTrait; }\n";
    let base = "<?php\nnamespace Tests;\nabstract class OldCase {}\n";
    let project = mapped(&[
        ("OldTrait.php", OLD),
        ("NewTrait.php", uses_old),
        ("OldCase.php", base),
        (
            "ACase.php",
            "<?php\nnamespace Tests;\nabstract class ACase extends OldCase {}\n",
        ),
        (
            "Unit/ATest.php",
            "<?php\nuses(Tests\\ACase::class);\nit('is a');\n",
        ),
        (
            "Unit/BTest.php",
            "<?php\nuses(Tests\\OldCase::class);\nit('is b');\n",
        ),
        (
            "Feature/HomeTest.php",
            &HOME.replace("OldTrait", "NewTrait"),
        ),
        ("Feature/OtherTest.php", OTHER),
    ]);
    assert_eq!(
        project.loaded(),
        "HomeTest:Tests\\NewTrait OtherTest: ATest: BTest:"
    );
    project.delete("OldTrait.php");
    project.delete("OldCase.php");
    let other = ["test", "tests/Feature/OtherTest.php"];
    assert!(project.runs(&other).is_empty());
    assert_eq!(
        project.loaded(),
        "HomeTest:gone OtherTest: ATest:gone BTest:gone"
    );
    // Also when the map has to be written.
    std::fs::remove_file(project.map()).unwrap();
    let run = project.suite(&other);
    assert!(run.success && run.asked == ["write"], "{}", run.text);
    assert_eq!(
        project.loaded(),
        "HomeTest:gone OtherTest: ATest:gone BTest:gone"
    );
}

#[test]
fn a_copied_trait_that_uses_a_deleted_one_does_not_stop_the_others() {
    let uses_old = &LOCAL.replace("{ public", "{ use OldTrait; public");
    let project = mapped(&[
        ("OldTrait.php", OLD),
        ("Feature/ATest.php", uses_old),
        ("Feature/HomeTest.php", SHARES),
        ("Feature/OtherTest.php", OTHER),
    ]);
    assert_eq!(project.loaded(), "ATest: HomeTest:Tests\\Shared OtherTest:");
    project.delete("OldTrait.php");
    project.runs(&["test", "tests/Feature/OtherTest.php"]);
    assert_eq!(project.loaded(), "ATest: HomeTest:gone OtherTest:");
}

#[test]
fn traits_of_a_test_file_that_use_each_other_are_declared_once() {
    let two = "<?php\nnamespace Tests;\nconst NUMBER = 1;\ntrait Shared { use Inner; }\ntrait Inner { public int $number = NUMBER; }\n\\it('is local');\n";
    let project = mapped(&[
        ("Feature/ATest.php", two),
        ("Feature/HomeTest.php", SHARES),
        ("Feature/It'sTest.php", &SHARES.replace("Shared", "Inner")),
    ]);
    assert_eq!(
        project.loaded(),
        "ATest: HomeTest:Tests\\Shared It'sTest:Tests\\Inner"
    );
}

#[test]
fn a_trait_that_moves_to_its_own_file_leaves_the_map_whoever_runs() {
    let project = mapped(&[
        ("Feature/ATest.php", LOCAL),
        ("Feature/BTest.php", SHARES),
        ("Feature/HomeTest.php", SHARES),
        ("Feature/OtherTest.php", OTHER),
    ]);
    project.test("Feature/ATest.php", OTHER);
    project.test(
        "Shared.php",
        "<?php\nnamespace Tests;\ntrait Shared { public int $number = 2; }\n",
    );
    let other = ["test", "tests/Feature/OtherTest.php"];
    assert_eq!(project.runs(&other), ["ask []", "write"]);
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(!map.contains("trait Shared"), "{map}");
    assert_eq!(
        project.loaded(),
        "ATest: BTest:Tests\\Shared HomeTest:Tests\\Shared OtherTest:"
    );
    assert!(project.runs(&other).is_empty());
}
