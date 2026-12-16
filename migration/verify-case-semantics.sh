#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/boot.php"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
require getenv('FIXTURE_AUTOLOAD');
return new stdClass();
PHP
export FIXTURE_AUTOLOAD="${1:?Supply Composer autoload with PHPUnit and Mockery}"
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
test('select only one assignment',function(string $key) {
    $left = 3;
    $right = 4;
    match ($key) {
        'left' => $left = 5,
        'right' => $right = 6,
        default => throw new InvalidArgumentException('unexpected'),
    };
    expect([$left,$right])->toBe($key === 'left' ? [5,4] : [3,6]);
})->with(['left','right']);
test('keep successful locals',function() {
    foreach (range(1,3) as $n) { $last = $n * 2; }
    try { $value = $last + 1; } finally { expect($last)->toBe(6); }
    expect($value)->toBe(7);
})->repeat(2);
test('run when enabled',function() {
    expect(['a','b'])->toHaveCount(2)->each(fn($item)=>$item->toBeString()->not->toBeEmpty());
})->skip(fn()=>!function_exists('strlen'),'requires strings');
test('conditional skip',function() {
    expect(1)->toBe(0);
})->skip(fn()=>function_exists('strlen'),'known reason');
test('suffix exception',function() {
    expect(2)->toBe(2);
    $this->expectException(InvalidArgumentException::class);
    throw new InvalidArgumentException('expected');
});
test('verify a mock without expect',function() {
    $mock = Mockery::mock();
    $mock->shouldReceive('touch')->once();
    $mock->touch();
});
test('typed data',function(float $n,string $class){
    expect($n)->toBe(-5.0);
    expect(fn()=>throw new InvalidArgumentException('input'))->toThrow($class,'input');
})->with(['value'=>[-5,InvalidArgumentException::class]]);
test('dynamic subset and numeric path',function() {
    expect([1,1])->each(fn($item)=>$item->toBe(1));
    expect(['n'=>3])->not->toMatchArray(['n'=>3,'other'=>1]);
    expect(['n'=>3])->not->toMatchArray(['n'=>4]);
    $subset = ['n'=>3];
    expect(['n'=>3,'x'=>4])->toMatchArray($subset);
    expect(['n'=>3,'x'=>4])->toMatchArray(array_merge([],$subset));
    expect(['ok'])->{0}->toBe('ok');
});
PHP
build() {
    php migration/unit-batch.php "$dest/$1" "$dest/$1.php"
    php -l "$dest/$1/bindings.php"
    rustc --edition 2021 -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
cp "$dest/ExampleTest.php" "$dest/good.php"
build good
"$dest/good/run" 2>&1 | tee "$dest/result"
grep -q '9 passed; 0 failed' "$dest/result"
grep -q "1 ignored" "$dest/result"
grep -q "skipped: known reason" "$dest/result"
sed -e 's/\$mock->touch();/\$unused = 1;/' -e 's/throw new InvalidArgumentException(\x27expected\x27);/\$unused = 2;/' "$dest/good.php" > "$dest/bad.php"
build bad
if "$dest/bad/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '2 failed' "$dest/errors"
grep -q "1 ignored" "$dest/errors"
