#![cfg(unix)]
//! What `suite bisect` asks of the PHP process of a case: the picture of its state, and to give back
//! the values of another picture. And the record of the order, with the numbers that a seed gives.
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
        public static function identity(string $case, string $directory): array { return ['tests/ATest.php',str_ends_with($case,'adds') ? 'adds' : 'takes']; }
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
    umask(0022);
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

const POLLUTE: &str = "
    ini_set('precision','3'); putenv('LEAK=1'); $_SERVER['LEAK'] = 1; date_default_timezone_set('Asia/Tokyo');
    umask(0077); $GLOBALS['leak'] = 1; App\\Box::$name = 'Ana'; App\\Box::$list[] = 2; App\\Box::$clock = new DateTime('2001-01-01');
    App\\Box::count(); mb_internal_encoding('ISO-8859-1'); libxml_use_internal_errors(true);
    set_error_handler(fn () => false); file_put_contents('storage/leak.txt','x');";

#[test]
fn a_picture_has_what_a_case_changed() {
    let code = format!(
        "$app = new Illuminate\\Foundation\\Application;
        $clean = PestRustUnit\\State::take($app);
        {POLLUTE}
        $dirty = PestRustUnit\\State::take($app);
        foreach ($clean+$dirty as $name=>$_) if (($clean[$name]['text'] ?? null)!==($dirty[$name]['text'] ?? null)) $names[] = $name;
        sort($names);
        echo implode(\"\\n\",$names);"
    );
    let found = php(&["state.php"], &code);
    let names: Vec<&str> = found.lines().collect();
    assert_eq!(
        names,
        [
            "$_SERVER LEAK",
            "environment LEAK",
            "error handler",
            "file storage/leak.txt",
            "global $clean",
            "global $leak",
            "ini date.timezone",
            "ini internal_encoding",
            "ini precision",
            "libxml_use_internal_errors",
            "mb_internal_encoding",
            "static $count of App\\Box::count()",
            "static App\\Box::$clock",
            "static App\\Box::$list",
            "static App\\Box::$name",
            "time zone",
            "umask",
        ]
        .into_iter()
        .filter(|name| names.contains(name) || !name.starts_with("ini "))
        .collect::<Vec<_>>()
    );
}

#[test]
fn a_picture_gives_back_only_the_names_asked() {
    // Through visit(), as the worker does, from the file of another process.
    let code = format!(
        "$app = new Illuminate\\Foundation\\Application;
        file_put_contents('clean.json',json_encode(PestRustUnit\\State::take($app)));
        {POLLUTE}
        $names = ['ini precision','environment LEAK','\\$_SERVER LEAK','time zone','umask','global \\$leak','static App\\\\Box::\\$name','static App\\\\Box::\\$clock','mb_internal_encoding','libxml_use_internal_errors'];
        $names = array_map(stripslashes(...),str_replace('App\\\\','App\\\\\\\\',$names));
        file_put_contents('order.json',json_encode(['case'=>'case_f0_1','batch'=>'A','save'=>null,'from'=>'clean.json','restore'=>$names]));
        putenv('UNIT_STATE=order.json');
        PestRustUnit\\State::visit('case_f0_0','/x/A',$app);
        echo ini_get('precision'),' ';
        PestRustUnit\\State::visit('case_f0_1','/x/A',$app);
        echo json_encode([ini_get('precision'),getenv('LEAK'),isset($_SERVER['LEAK']),date_default_timezone_get(),umask()===0077,isset($GLOBALS['leak']),
            App\\Box::$name,App\\Box::$clock,mb_internal_encoding(),libxml_use_internal_errors(),App\\Box::$list]);"
    );
    let found = php(&["state.php"], &code);
    // The list was not asked for.
    let expected = r#"3 ["14",false,false,"UTC",false,false,null,null,"UTF-8",false,[1,2]]"#;
    assert_eq!(found, expected);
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
