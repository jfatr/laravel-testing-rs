#![cfg(unix)]
//! The record of the order of the cases, with the numbers that a seed gives.
use std::path::Path;
use std::process::Command;

/// The runner and Laravel, as far as state.php and order.php use them.
const STUBS: &str = r#"<?php
namespace Illuminate\Foundation {
    final class Application implements \ArrayAccess
    {
        public function storagePath(): string { return getcwd().'/storage'; }
        public function bootstrapPath(string $path): string { return getcwd().'/bootstrap/'.$path; }
        public function publicPath(string $path): string { return getcwd().'/public/'.$path; }
        public function basePath(): string { return getcwd(); }
        public function offsetExists(mixed $name): bool { return true; }
        public function offsetGet(mixed $name): mixed { return new class { public function get(string $key, mixed $default = null): mixed { return $default; } }; }
        public function offsetSet(mixed $name, mixed $value): void {}
        public function offsetUnset(mixed $name): void {}
    }
}
namespace PestRustUnit {
    final class Suite
    {
        public static function config(): array { return ['databases'=>['app_testing']]; }
        public static function workerDatabase(string $name, string $token): string { return $name.'_test_'.$token; }
        public static function temporaryDirectory(): string { return '/nowhere'; }
        public static function source(string $case, string $directory): string { return 'tests/ATest.php'; }
    }
}
namespace App {
    final class Box
    {
        public static ?string $name = null;
        public static array $list = [1];
        public static ?object $clock = null;
        public static function count(): int { static $count = 0; return ++$count; }
    }
}
namespace {
    $runner = $argv[1];
}
"#;

/// Runs PHP code after the stubs in a folder of its own, and gives what it prints.
fn php(files: &[&str], code: &str) -> String {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    let requires: String = files
        .iter()
        .map(|file| format!("require $runner.'/{file}';\n"))
        .collect();
    std::fs::create_dir(dir.join("storage")).unwrap();
    let stubs = STUBS.replace(
        "$runner = $argv[1];\n",
        &format!("$runner = $argv[1];\n{requires}{code}\n"),
    );
    std::fs::write(dir.join("test.php"), stubs).unwrap();
    let output = Command::new("php")
        .current_dir(&dir)
        .arg("test.php")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner"))
        .env("UNIT_SUITE_QUEUE", &dir)
        .env("UNIT_OCTANE_SLOT", "3")
        .env("TEST_TOKEN", "3")
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && errors.is_empty(), "{errors}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn each_case_is_written_down_and_draws_the_numbers_of_its_seed() {
    let code = "$draw = static function (string $case, string $batch = '/x/A'): int { PestRustUnit\\beginCase($case,$batch); return mt_rand(); };
        putenv('UNIT_SUITE_SEED=7');
        $first = $draw('case_f0_1_adds');
        $other = $draw('case_f0_2_takes');
        // In another batch the file has another number.
        $again = $draw('case_f4_1_adds','/x/only-A');
        putenv('UNIT_SUITE_SEED=8');
        $seed = $draw('case_f0_1_adds');
        echo json_encode([$first===$again,$first===$other,$first===$seed]),\"\\n\",preg_replace(['/^\\d+/m','/\\d{13}/'],['pid','time'],file_get_contents('ran-3'));";
    assert_eq!(
        php(&["order.php"], code),
        "[true,false,false]\npid A case_f0_1_adds time\npid A case_f0_2_takes time\npid only-A case_f4_1_adds time\npid A case_f0_1_adds time\n"
    );
}
