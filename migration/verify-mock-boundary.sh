#!/usr/bin/env bash
# Run from verify-template.sh's disposable Laravel project parent.
set -euo pipefail
migration=$1
bin=$2
export UNIT_LARAVEL_ROOT="$PWD/app" APP_ENV=testing UNIT_REPORT_CASES=1
export UNIT_BOOTSTRAP="$PWD/mock-bootstrap.php" UNIT_OCTANE_CONTEXT="$PWD/mock-context.php"
cat > mock-bootstrap.php <<'PHP'
<?php
require_once getenv('UNIT_LARAVEL_ROOT').'/vendor/autoload.php';
return new class('scenario') extends PHPUnit\Framework\TestCase {
    public $m;
    public function __call($method, $args) { return $this->$method(...$args); }
};
PHP
echo '<?php return static fn () => require __DIR__."/mock-bootstrap.php";' > mock-context.php
cat > app/tests/Unit/BoundaryTest.php <<'PHP'
<?php
beforeEach(function () { $this->m = $this->createMock(Countable::class); });
afterEach(function () { $this->m->count(); });

test('late call', function () {
    $this->m->expects($this->once())->method('count');
    expect(true)->toBeTrue();
});
test('skipped body', function () {
    $mock = $this->createMock(Countable::class);
    $mock->expects($this->once())->method('count');
    $this->markTestSkipped('skip this mock');
});
test('mock alone', function () {
    $mock = $this->createMock(Countable::class);
    $mock->expects($this->once())->method('count');
    $mock->count();
});
PHP
if (cd app && vendor/bin/pest tests/Unit/BoundaryTest.php --log-junit ../boundary.xml > ../boundary-pest.log 2>&1); then exit 1; fi
php <<'PHP' > expected
<?php
foreach (simplexml_load_file('boundary.xml')->xpath('//testcase') as $i => $case) {
    $status = isset($case->failure) ? 'FAIL' : (isset($case->skipped) ? 'SKIP' : 'PASS');
    echo "$status case_f0_$i\n";
}
PHP
grep -q 'never invoked' boundary.xml
printf 'FAIL case_f0_0\nSKIP case_f0_1\nPASS case_f0_2\n' | diff -u - expected
php "$migration/unit-batch.php" boundary app/tests/Unit/BoundaryTest.php
rustc --edition 2021 -D warnings boundary/tests.rs -o boundary/run
for mode in bootstrap octane; do
    command=()
    if [[ $mode == octane ]]; then command=(php "$migration/octane.php" "$migration/unit/octane-bootstrap.php" 1); fi
    if "${command[@]}" "$PWD/boundary/run" > "$mode.log" 2>&1; then exit 1; fi
    awk '/^(FAIL|SKIP|PASS) / {print $1, $2}' "$mode.log" | sort -k2 | diff -u expected - || { cat "$mode.log"; exit 1; }
    grep -q 'ExpectationFailedException' "$mode.log"
    if grep -q 'never invoked' "$mode.log"; then exit 1; fi
done
# A bootstrap can set expectations before a body that makes no PHP calls.
cat > app/tests/Unit/ContextTest.php <<'PHP'
<?php
afterEach(function () { $this->ready->count(); });
it('uses the mock of the context', function () { expect(1)->toBe(1); });
PHP
cat > ready.php <<'PHP'
<?php
require_once getenv('UNIT_LARAVEL_ROOT').'/vendor/autoload.php';
$case = new class('scenario') extends PHPUnit\Framework\TestCase {
    public $ready;
    public function prepare() {
        $this->ready = $this->createMock(Countable::class);
        $this->ready->expects($this->once())->method('count');
    }
};
$case->prepare();
return $case;
PHP
# Give Pest the same setup separately, keeping it out of the translated body.
cat > app/tests/Unit/ReadyTest.php <<'PHP'
<?php
beforeEach(function () {
    $this->ready = $this->createMock(Countable::class);
    $this->ready->expects($this->once())->method('count');
});
require __DIR__.'/ContextTest.php';
PHP
if (cd app && vendor/bin/pest tests/Unit/ReadyTest.php --log-junit ../ready.xml > ../ready-pest.log 2>&1); then exit 1; fi
grep -q 'never invoked' ready.xml
php "$migration/unit-batch.php" ready app/tests/Unit/ContextTest.php
rustc --edition 2021 -D warnings ready/tests.rs -o ready/run
if UNIT_BOOTSTRAP="$PWD/ready.php" ready/run > ready.log 2>&1; then cat ready.log; exit 1; fi
grep -q '^FAIL case_f0_0 ' ready.log
grep -q 'ExpectationFailedException' ready.log

# A wholly native case must not start PHP, even with a bootstrap configured.
echo "<?php test('native', function () { expect(1)->toBe(1); });" > NativeTest.php
php "$migration/unit-batch.php" native NativeTest.php
rustc --edition 2021 -D warnings native/tests.rs -o native/run
printf '#!/bin/sh\ntouch php-started\nexit 1\n' > native/php
chmod +x native/php
PATH="$PWD/native:$PATH" native/run > native.log 2>&1
grep -q '^PASS case_f0_0' native.log
test ! -e php-started

unset UNIT_BOOTSTRAP UNIT_OCTANE_CONTEXT UNIT_REPORT_CASES UNIT_LARAVEL_ROOT

# Mapped cases use FeatureLifecycle. The teardown callback must also be too late.
file=tests/Feature/Own/BoundaryTest.php
cp app/tests/Unit/BoundaryTest.php "app/$file"
cat >> "app/$file" <<'PHP'
test('callback after body', function () {
    $mock = $this->createMock(Countable::class);
    $mock->expects($this->once())->method('count');
    $this->beforeApplicationDestroyed(fn () => $mock->count());
    expect(true)->toBeTrue();
});
PHP
if (cd app && vendor/bin/pest "$file" --log-junit ../mapped.xml > ../mapped-pest.log 2>&1); then exit 1; fi
if "$bin" laravel-test suite test --config plain.toml --workers 1 "$file" > mapped.log 2>&1; then exit 1; fi
php <<'PHP'
<?php
$expected = $actual = [];
foreach (simplexml_load_file('mapped.xml')->xpath('//testcase') as $case) {
    $expected[(string) $case['name']] = isset($case->failure) ? 'FAIL' : (isset($case->skipped) ? 'SKIP' : 'PASS');
}
foreach (file('mapped.log') as $line) {
    if (preg_match('/^(PASS|FAIL|SKIP) .*BoundaryTest.php: (.+)$/', $line, $match)) $actual[$match[2]] = $match[1];
}
if ($expected != ['late call'=>'FAIL', 'skipped body'=>'SKIP', 'mock alone'=>'PASS', 'callback after body'=>'FAIL'] || $actual != $expected) {
    var_dump($expected, $actual);
    exit(1);
}
PHP
echo 'Verified PHPUnit mock boundaries with Pest, bootstrap, Octane and mapped cases'
