#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/context.php" UNIT_REPORT_CHECKS=1
cat > "$dest/context.php" <<'PHP'
<?php
namespace App;
final class Batch {
    public const SERVICE_URL = 'https://example.test/';
    public static function apply(array $items, callable $check): void {
        foreach ($items as $item) $check($item);
    }
}
PHP
cat > "$dest/case.php" <<'PHP'
<?php
use App\Batch;
beforeEach(function () { expect(true)->toBeTrue(); });
test('branches',function () {
    foreach ([1,2,3] as $n) {
        if ($n === 1) { expect($n)->toBe(1); }
        else { expect($n)->toBeGreaterThan(1); }
    }
});
test('callback',function () {
    $client = Batch::class;
    expect($client::SERVICE_URL)->toBe('https://example.test/');
    Batch::apply([5,6],function (int $n): void {
        $frames = debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS);
        expect(array_column($frames,'class'))->toContain(Batch::class);
        expect(array_column($frames,'args'))->toBe([]);
        expect($n)->toBeLessThan(7);
    });
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite case
"$dest/case/run" --nocapture > "$dest/log" 2>&1 || { head -c680 "$dest/log"; exit 1; }
grep -q 'case_0: 4 checks' "$dest/log"
grep -q 'case_1: 8 checks' "$dest/log"
sed -e 's/\[1,2,3\]/[]/' -e 's/\[5,6\]/[5,7]/' "$dest/case.php" > "$dest/bad.php"
compile_suite bad
if "$dest/bad/run" > "$dest/bad.log" 2>&1; then exit 1; fi
grep -q 'test body executed no checks' "$dest/bad.log"
grep -q 'toBeLessThan at PHP line' "$dest/bad.log"
grep -q '0 passed; 2 failed' "$dest/bad.log"
export CLEANUP_LOG="$dest/cleanup"
cat >> "$dest/context.php" <<'PHP'
enum Kind {
    case Example;
    public static function label(): string { return 'sample'; }
    public static function broken(): void { throw new \RuntimeException('failure'); }
}
return new class {
    public function setup(): void {}
    public function cleanup(): void { file_put_contents(getenv('CLEANUP_LOG'),"done\n",FILE_APPEND); }
};
PHP
cat > "$dest/loops.php" <<'PHP'
<?php
use App\Kind as Label;
beforeEach(fn() => $this->setup());
$read = fn(Label $kind = Label::Example) => $kind->name;
test('range and cleanup',function () use ($read) {
    try {
        expect($read())->toBe('Example');
        $problems = [];
        $type = Label::class;
        foreach (['broken','label'] as $method) {
            try { $type::$method(); } catch (Throwable $e) { $problems[] = $e->getMessage(); }
        }
        expect($problems)->toBe(['failure']);
        $ok = [];
        foreach (['broken','label'] as $method) {
            try {
                if ($method==='broken') { $type::$method(); } else { $type::$method(); }
            } catch (Throwable) { continue; }
            $ok[] = $method;
        }
        expect($ok)->toBe(['label']);
        for ($i=0; $i<=2; ++$i) {
            expect(['a','b','c'])->toContain('a','c');
            expect($i)->toBeLessThan(3, "iteration $i");
        }
    } finally {
        $this->cleanup();
    }
})->group('unit');
PHP
compile_suite loops
"$dest/loops/run" --nocapture > "$dest/log" 2>&1
grep -q 'case_0: 12 checks' "$dest/log"
sed 's/LessThan(3/LessThan(2/' "$dest/loops.php" > "$dest/wrong.php"
compile_suite wrong
if "$dest/wrong/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'iteration 2' "$dest/log"
test "$(grep -c '^done$' "$CLEANUP_LOG")" = 2
cat > "$dest/locals.php" <<'PHP'
<?php
test('list targets and callback names',function () {
    ['value'=>$this->number,'items'=>[$limit]] = ['items'=>[3],'value'=>5];
    $function = fn(int $args, int $callback = 1): int => $args + $callback;
    for ($i=0; $i<$limit; $i++) {
        expect($function(args: $i))->toBe($i+1);
    }
    expect($this->number)->toBe(5);
});
test('explicit throw reaches the catch',function () {
    try {
        throw new RuntimeException('example');
    } catch (RuntimeException $error) {
        expect($error->getMessage())->toBe('example');
    }
});
PHP
echo '<?php return new class { public int $number; };' > "$dest/locals-context.php"
export UNIT_BOOTSTRAP="$dest/locals-context.php"
compile_suite locals
"$dest/locals/run" --nocapture > "$dest/log" 2>&1
grep -q 'case_0: 4 checks' "$dest/log"
grep -q 'case_1: 1 checks' "$dest/log"
sed 's/for ($i=0; $i<$limit; $i++) {/for ($i=0; $i<$limit; $i++) { $limit = 2;/' "$dest/locals.php" > "$dest/mutating.php"
status=0
php migration/unit.php "$dest/mutating.php" "$dest/mutating" || status=$?
test "$status" = 2
grep -q 'unknown variable' "$dest/mutating/report.json"
cat > "$dest/throws.php" <<'PHP'
<?php
use App\Batch;
test('checks a parent class and message',function (string $message) {
    throw new InvalidArgumentException($message);
})->with(['bad input','bad value'])->throws(LogicException::class,'bad')->group('exceptions');
test('checks the class for each row',function (string $type) {
    $field = 'number';
    $this->number = 5;
    expect($this->$field)->toBe(5);
    expect($type)->toBe(Batch::class);
    throw new RuntimeException('example');
})->throws(RuntimeException::class)->with([Batch::class]);
PHP
compile_suite throws
"$dest/throws/run" --nocapture > "$dest/log" 2>&1
grep -q 'case_0_0: 2 checks' "$dest/log"
grep -q 'case_0_1: 2 checks' "$dest/log"
grep -q 'case_1_0: 3 checks' "$dest/log"
cat > "$dest/mismatch.php" <<'PHP'
<?php
test('missing',function () {})->throws(Exception::class);
test('class',function () { throw new RuntimeException('bad'); })->throws(LogicException::class);
test('message',function () { throw new RuntimeException('bad'); })->throws(Exception::class,'other');
PHP
compile_suite mismatch
if "$dest/mismatch/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'service did not throw' "$dest/log"
grep -q 'wrong exception type' "$dest/log"
grep -q 'wrong exception message' "$dest/log"
grep -q '0 passed; 3 failed' "$dest/log"
cat > "$dest/unsupported.php" <<'PHP'
<?php
test('skipped',function () {})->throws(Exception::class)->skip();
test('code',function () {})->throws(Exception::class,'bad',7);
test('two exceptions',function () {})->throws(Exception::class)->throws(LogicException::class);
PHP
status=0
php migration/unit.php "$dest/unsupported.php" "$dest/review" || status=$?
test "$status" = 2
test ! -f "$dest/review/tests.rs"
cat > "$dest/collections.php" <<'PHP'
<?php
test('countable objects keep their identity',function () {
    $values = new ArrayObject([3]);
    expect($values)->not->toBeEmpty()->toHaveCount(1)->toBe($values);
    expect(new ArrayObject([]))->toBeEmpty()->not->toHaveCount(1);
    expect([1,2])->toHaveCount(2)->not->toBeEmpty();
});
PHP
compile_suite collections
"$dest/collections/run" --nocapture > "$dest/log" 2>&1
grep -q 'case_0: 7 checks' "$dest/log"
sed 's/ArrayObject(\[3\])/ArrayObject([])/' "$dest/collections.php" > "$dest/empty.php"
compile_suite empty
if "$dest/empty/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'toBeEmpty at PHP line' "$dest/log"
cat > "$dest/setup.php" <<'PHP'
<?php
beforeEach(function () { throw new RuntimeException('setup failed'); });
test('cannot swallow a setup error',function () {})->throws(RuntimeException::class);
PHP
compile_suite setup
if "$dest/setup/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'Error: ServiceException' "$dest/log"
