#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/service.php" <<'PHP'
<?php
namespace App;
final class Processor {
    public static function apply(array $values, callable $fn): array { return array_map($fn,$values); }
    public static function twice(int $n): int { return 2*$n; }
    public static function fail(): int { throw new \LogicException('unexpected branch'); }
}
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use App\Processor;
test('nested callbacks capture by value', function () {
    $base = 2;
    $fn = function (int $value) use ($base): array {
        return Processor::apply([$value, $base], fn(int $n): int => Processor::twice($n));
    };
    $base = 3;
    expect(Processor::apply([1,4],$fn))->toBe([[2,4],[8,4]]);
});
test('named callback arguments and spread', function () {
    $make = fn(string $name = 'guest', array $attributes = []) => ['name'=>$name,...$attributes];
    expect($make(attributes: ['id'=>7]))->toBe(['name'=>'guest','id'=>7]);
});
test('branches are lazy', function () {
    $key = 'two';
    $n = match ($key) {
        'zero' => Processor::fail(),
        'one','two' => Processor::twice(1),
        default => throw new LogicException('no match'),
    };
    if ($n !== 2 || (false && Processor::fail())) { Processor::fail(); }
    expect($n === 2 ? $n : Processor::fail())->toBe(2);
});
PHP
php migration/unit.php "$dest/example.php" "$dest/out"
export UNIT_BOOTSTRAP="$dest/service.php"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
