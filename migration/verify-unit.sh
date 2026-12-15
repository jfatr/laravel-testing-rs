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
