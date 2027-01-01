#![cfg(unix)]
//! The order of the hooks in the class of a test's context, with the PHP of the machine.
mod support;
use std::process::Command;
use support::{Project, parser, write};

/// PHPUnit takes the methods of a class by the class that declares each one, in the order of
/// getMethods(), and Pest's class begins with its test. The traits of `uses()` are of that class too, so
/// their hooks come before those of the test case, on every version of PHP.
#[test]
fn the_methods_of_the_traits_come_before_those_of_the_test_case() {
    let project = Project::new(&[
        (
            "Pest.php",
            "<?php uses(Tests\\BaseCase::class, Tests\\Marks::class)->in('Feature');",
        ),
        (
            "BaseCase.php",
            "<?php namespace Tests; abstract class BaseCase { public function inherited() {} }",
        ),
        (
            "Marks.php",
            "<?php namespace Tests; trait Marks { public function mark() {} }",
        ),
        ("Feature/HomeTest.php", "<?php it('opens');"),
    ]);
    project.runs(&["test"]);
    let order = project.base.join("order.php");
    write(
        &order,
        "<?php
require 'vendor/autoload.php';
$groups = [];
foreach ((new ReflectionClass((require $argv[1])['tests/Feature/HomeTest.php']))->getMethods() as $method) $groups[$method->class][] = $method->name;
echo implode(' ', array_intersect(array_merge(...array_values($groups)), ['laravelTestingRsTest', 'mark', 'inherited']));
",
    );
    let output = Command::new("php")
        .current_dir(project.base.join("app"))
        .env("PARSER", parser())
        .arg(&order)
        .arg(project.map())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "laravelTestingRsTest mark inherited"
    );
}
