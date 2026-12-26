//! When PHP looks for unreachable cycles in a process that runs cases.
use std::{path::Path, process::Command};

fn php(ini: &str, code: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("check.php");
    let suite = format!(
        "<?php namespace PestRustUnit;
        final class Suite {{ static function config(): array {{ return ['ini'=>[{ini}]]; }} }}
        final class Node {{ public $self; public $data; static int $freed = 0;
            static function leave(int $bytes): void {{ $node = new self; $node->self = $node; $node->data = str_repeat('x',$bytes); }}
            function __destruct() {{ ++self::$freed; }} }}
        require $argv[1]; {code}"
    );
    std::fs::write(&file, suite).unwrap();
    let output = Command::new("php")
        .args(["-d", "memory_limit=256M"])
        .arg(&file)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/memory.php"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_case_runs_without_collections_until_it_holds_half_of_the_limit() {
    let code = "pauseCollector();
        for ($i=0;$i<20000;++$i) Node::leave(1);
        collectWhenFull();
        echo json_encode([gc_enabled(),Node::$freed]);
        $held = str_repeat('x',130<<20);
        collectWhenFull();
        for ($i=0;$i<20000;++$i) Node::leave(1);
        echo json_encode([gc_enabled(),Node::$freed>20000]);
        pauseCollector();
        echo json_encode(gc_enabled());";
    assert_eq!(php("", code), "[false,0][true,true]false");
}

#[test]
fn a_project_that_sets_the_collector_keeps_it() {
    let code = "pauseCollector(); collectWhenFull(); echo json_encode(gc_enabled());";
    assert_eq!(php("'zend.enable_gc'=>'1'", code), "true");
}

#[test]
fn the_runner_collects_after_some_cases_or_when_they_leave_much_memory() {
    let code = "pauseCollector();
        $freed = [];
        for ($i=0;$i<6;++$i) { collectBetweenCases(4); $freed[] = Node::$freed; Node::leave(1); }
        collectBetweenCases(99);
        Node::leave(70<<20);
        collectBetweenCases(99);
        $freed[] = Node::$freed;
        echo json_encode($freed);";
    assert_eq!(php("", code), "[0,0,0,3,3,3,7]");
}
