#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_LARAVEL_ROOT="$dest"
export UNIT_OCTANE_CONTEXT="$dest/context.php"
export UNIT_AUTOLOAD="${1:?Supply Composer autoload with Laravel and Octane}"
mkdir -p "$dest"/{bootstrap/cache,vendor,storage/logs,config}
echo '<?php require getenv("UNIT_AUTOLOAD");' > "$dest/vendor/autoload.php"
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/composer.json"
cat > "$dest/bootstrap/app.php" <<'PHP'
<?php
file_put_contents(__DIR__.'/boots',"boot\n",FILE_APPEND|LOCK_EX);
return Illuminate\Foundation\Application::configure(basePath:dirname(__DIR__))->create();
PHP
cat > "$dest/context.php" <<'PHP'
<?php
return static function ($app) {
    if (app() !== $app) throw new LogicException('Not the task application');
    return new class {
        public function next(): int { static $count=0; return ++$count; }
        public function apply(Closure $f): int { return $f(41); }
        public function halt(): void { exit(0); }
        public function failLate(): void { register_shutdown_function(static fn()=>exit(11)); }
    };
};
PHP
cat > "$dest/check.php" <<'PHP'
<?php
test('isolated task',function (int $row) {
    expect($this->next())->toBe(1);
    expect($this->next())->toBe(2);
    expect($this->apply(fn(int $n): int => $n+1))->toBe(42);
    expect(str_repeat('x',100000))->toBe(str_repeat('x',100000));
})->with([1,2,3,4,5,6]);
PHP
cat > "$dest/bad.php" <<'PHP'
<?php
test('unmet mock',function () {
    $counter = Mockery::mock();
    $counter->shouldReceive('next')->once();
    expect($this->next())->toBe(1);
});
test('failed callback',function () {
    $this->apply(function ($n) { expect($n)->toBe(0); return $n; });
    expect(true)->toBeTrue();
});
test('failed shutdown',function () {
    $this->failLate();
    expect(true)->toBeTrue();
});
test('clean next task',function () { expect($this->next())->toBe(1); });
PHP
# The minimal CI Laravel installation has no Mockery. Exercise an early
# exit there instead of relying on the process exit code for success.
mockery=1
if ! php -r 'require getenv("UNIT_AUTOLOAD");exit(class_exists("Mockery") ? 0 : 1);'; then
    mockery=0
    sed -e 's/    $counter = Mockery::mock();/    $this->halt();/' -e '/    $counter->shouldReceive/d' "$dest/bad.php" > "$dest/early.php"
    mv "$dest/early.php" "$dest/bad.php"
fi
for suite in check bad;do
    php migration/unit.php "$dest/$suite.php" "$dest/$suite"
    rustc --test --edition=2021 -D warnings "$dest/$suite/tests.rs" -o "$dest/$suite/run"
done
runner=(php migration/octane.php migration/unit/octane-bootstrap.php)
"${runner[@]}" 2 "$dest/check/run" "$dest/check/run" > "$dest/good.log" || { cat "$dest/good.log"; exit 1; }
test "$(grep -c '6 passed; 0 failed' "$dest/good.log")" = 2
test "$(wc -l < "$dest/bootstrap/boots")" -eq 2
if "${runner[@]}" 1 "$dest/bad/run" "$dest/check/run" 2>&1 | cat > "$dest/bad.log"; then exit 1; fi
if [[ $mockery == 1 ]]; then grep -q InvalidCountException "$dest/bad.log"; fi
grep -q '1 passed; 3 failed' "$dest/bad.log"
grep -q '6 passed; 0 failed' "$dest/bad.log"
echo "Verified Octane worker reuse, callback recovery and task isolation"
