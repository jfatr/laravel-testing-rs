#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
declare(strict_types=1);
namespace Tests\Unit;
use App\Example as Service;
describe('group', function () {
    $fixture = ['items' => [1, 2]];
    it('passes arrays', function () use ($fixture): void {
        $copy = Service::copy($fixture);
        expect($copy['items'])->toHaveCount(2)->and($copy['items'][1])->toBe(2);
    });
});
test('values', function (mixed $input, mixed $expected): void {
    expect(Service::copy($input))->toBe($expected);
})->with(['text'=>["a\nb","a\nb"],'float'=>[2.5,2.5],'null'=>[null,null]]);
test('local', function () {
    expect('rust')->not->toContain('php');
});
PHP
cat > "$dest/service.php" <<'PHP'
<?php
namespace App;
final class Example {
    public static function copy(mixed $input): mixed { return $input; }
}
PHP
php migration/unit-audit.php "$dest" "$dest/audit.json"
php migration/unit.php "$dest/ExampleTest.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
export UNIT_BOOTSTRAP="$dest/service.php"
"$dest/out/run"
php -r '
$s=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR)["summary"];
if ($s["declared"]!==3 || $s["complete_files"]!==1 || $s["service"]!==2 || $s["standalone"]!==1) exit(1);
' "$dest/audit.json"
sed 's/return $input;/return $input === 2.5 ? 2 : $input;/' "$dest/service.php" > "$dest/bad.php"
if UNIT_BOOTSTRAP="$dest/bad.php" "$dest/out/run" > "$dest/negative"; then exit 1; fi
grep -F 'test case_1_1 ... FAILED' "$dest/negative"
grep -F '4 passed; 1 failed' "$dest/negative"
cat > "$dest/ReviewTest.php" <<'PHP'
<?php
test('partial', function () {
    expect(App\Example::copy(42))->toBe(42);
    unsupported();
});
test('reference', function () use (&$shared) { expect(true)->toBeTrue(); });
PHP
status=0
php migration/unit.php "$dest/ReviewTest.php" "$dest/review" || status=$?
test "$status" = 2
test ! -e "$dest/review/tests.rs"
test ! -e "$dest/review/bindings.php"

# A comment or a multiline string does not use a result. An alias and a copy do.
php <<'PHP'
<?php
require 'migration/unit/readable.php';

final class Example {
    use UnitReadable { readableCase as public render; }
}

$code = <<<'RUST'
let _result_1 = app.call("é _result_1
_result_1");
let _result_10 = app.get("x"); // _result_1
let _result_2 = app.post("x");
let _local_3 = _result_2;
let _response_4 = _local_3.clone();
send(_response_4, _result_10);
RUST;
$want = <<<'RUST'
app.call("é _result_1
_result_1");
let fetched = app.get("x"); // _result_1
let answer = app.post("x");
send(answer.clone(), fetched);
RUST;
$got = (new Example)->render($code,['_local_3'=>'answer','_result_10'=>'fetched'],[]);
if ($got!==$want) throw new RuntimeException($got);

// Each rewrite changes which names are still present for the next pass.
$examples = [
    // Removing the alias frees the name "value_2".
    ["let _local_1 = seed();\nlet _response_2 = _local_1;\nread(_response_2, _local_3, _local_3);",
     "let response = seed();\nread(response, value_2, value_2);"],
    // Removing an unused copy leaves the result unused too.
    ["let _result_1 = app.call(1);\nlet _response_2 = _result_1.clone();\ndone();",
     "app.call(1);\ndone();"],
    // Removing the unused result frees a name before the final renaming.
    ["let _result_6 = app.scalar(_result_6);\nlet _result_9 = create!(_response_11); // _result_9\n_response_1 = _local_12;",
     "let value_2 = app.scalar(value_2);\ncreate!(_response); // _result_9\n_response_2 = _value;"],
];
foreach ($examples as [$code,$want]) {
    $got = (new Example)->render($code,[],[]);
    if ($got!==$want) throw new RuntimeException($got);
}
PHP

# The runtime names are shared, the imports belong to one file.
php <<'PHP'
<?php
require 'migration/source.php';

foreach (['DeliveryMode','PaymentMode'] as $name) {
    $source = new RustSource('','','');
    $source->enums = ['Checks',$name];
    [$rust] = $source->render([],"$name.php");
    if (!str_contains($rust,"use enums::{{$name}};")) throw new RuntimeException($rust);
}
PHP
