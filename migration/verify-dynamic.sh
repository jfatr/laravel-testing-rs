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
"$dest/case/run" --nocapture 2> "$dest/log" || { head -c680 "$dest/log"; exit 1; }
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
    public function code(): ?string { return null; }
    public function title(): string { return 'sample'; }
    public function enabled(): bool { return true; }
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
"$dest/loops/run" --nocapture 2> "$dest/log"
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
"$dest/locals/run" --nocapture 2> "$dest/log"
grep -q 'case_0: 4 checks' "$dest/log"
grep -q 'case_1: 1 checks' "$dest/log"
sed 's/for ($i=0; $i<$limit; $i++) {/for ($i=0; $i<$limit; $i++) { $limit = 2;/' "$dest/locals.php" > "$dest/mutating.php"
# The loop ends at the limit that its body gives: two turns and not three.
compile_suite mutating
"$dest/mutating/run" --nocapture 2> "$dest/log"
grep -q 'case_0: 3 checks' "$dest/log"
sed 's/toBe($i+1)/toBe($i+1+(int)($limit===2))/' "$dest/mutating.php" > "$dest/mutated.php"
compile_suite mutated
if "$dest/mutated/run" --exact case_0 > "$dest/log" 2>&1; then exit 1; fi
grep -q 'toBe at PHP line' "$dest/log"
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
"$dest/throws/run" --nocapture 2> "$dest/log"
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
"$dest/collections/run" --nocapture 2> "$dest/log"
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

cat > "$dest/enum-cases.php" <<'PHP'
<?php
use App\Kind;
test('catalogue methods preserve their return type', function () {
    $case = Kind::Example;
    foreach (['code'=>null, 'title'=>'sample', 'enabled'=>true] as $method=>$value) {
        expect($case->$method())->toBe($value);
    }
});
PHP
compile_suite enum-cases
UNIT_BOOTSTRAP="$dest/context.php" "$dest/enum-cases/run" --nocapture 2> "$dest/log"
grep -q 'case_0: 3 checks' "$dest/log"
cat > "$dest/nested.php" <<'PHP'
<?php
test('nested string keys, nulls and numeric offsets keep PHP behaviour', function () {
    $rows = [];
    foreach (['brand', '42', 'other'] as $brand) {
        $rows['list'][$brand] ??= [];
        $rows['list'][$brand]['item'] = 'kept';
        $rows['list'][$brand] ??= [];
        expect($rows['list'][$brand]['item'])->toBe('kept');
        expect(isset($rows['list'][$brand]))->toBeTrue();
    }
    $rows['list']['brand'] = null;
    expect(isset($rows['list']['brand']))->toBeFalse();
    $rows['list']['brand'] ??= [];
    expect($rows['list']['brand'])->toBe([]);
    expect($rows['list'][42]['item'])->toBe('kept');
});
PHP
compile_suite nested
"$dest/nested/run" --nocapture 2> "$dest/log" || { head -c500 "$dest/log"; exit 1; }
grep -q 'case_0: 9 checks' "$dest/log"
cat > "$dest/guarded.php" <<'PHP'
<?php
test('a guarded nested update keeps unrelated entries and skips missing rows', function () {
    $rows = ['002-01' => ['a'=>[], 'b'=>null]];
    $before = $rows;
    $group = '002-01';
    foreach (['a','b','missing'] as $name) {
        if (isset($rows[$group][$name])) {
            $rows[$group][$name]['checked'] = true;
        }
    }
    expect($rows)->toBe(['002-01'=>['a'=>['checked'=>true],'b'=>null]]);
    expect($before)->toBe(['002-01'=>['a'=>[],'b'=>null]]);
});
PHP
compile_suite guarded
grep -q 'nested_isset' "$dest/guarded/tests.rs"
"$dest/guarded/run" --nocapture 2> "$dest/log" || { head -c500 "$dest/log"; exit 1; }
grep -q 'case_0: 2 checks' "$dest/log"
cat > "$dest/constructor-context.php" <<'PHP'
<?php
namespace Tests\Support;
final class ExampleCompiler {
    public function __construct(public int $value) {}
}
final class OtherCompiler {}
namespace Outside;
final class OtherCompiler { public int $value = 42; }
namespace Tests\Elsewhere;
final class OtherCompiler { public int $value = 42; }
PHP
export UNIT_BOOTSTRAP="$dest/constructor-context.php"
cat > "$dest/constructor.php" <<'PHP'
<?php
use Tests\Support\ExampleCompiler;
test('an imported helper can be selected at runtime', function () {
    $class = ExampleCompiler::class;
    $compiler = new $class(42);
    expect($compiler->value)->toBe(42);
});
PHP
compile_suite constructor
"$dest/constructor/run" --nocapture 2> "$dest/log" || { head -c500 "$dest/log"; exit 1; }
grep -q 'case_0: 1 checks' "$dest/log"
# A class of the project that the file does not name is its own object. One of another namespace is refused.
sed 's/= ExampleCompiler::class/= \\Tests\\Support\\OtherCompiler::class/' "$dest/constructor.php" > "$dest/unnamed.php"
compile_suite unnamed
if "$dest/unnamed/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'toBe at PHP line' "$dest/log"
sed 's/= ExampleCompiler::class/= \\Outside\\OtherCompiler::class/' "$dest/constructor.php" > "$dest/unlisted.php"
sed 's/= ExampleCompiler::class/= \\Tests\\Elsewhere\\OtherCompiler::class/' "$dest/constructor.php" > "$dest/elsewhere.php"
for name in unlisted elsewhere; do
    compile_suite "$name"
    if "$dest/$name/run" > "$dest/log" 2>&1; then exit 1; fi
    grep -q 'Unlisted constructor' "$dest/log"
done
cat > "$dest/enum-context.php" <<'PHP'
<?php
namespace App;
enum Choice: string {
    case Yes = 'y';
    public static function requireList(array $items): int { return count($items); }
}
PHP
export UNIT_BOOTSTRAP="$dest/enum-context.php"
cat > "$dest/invalid.php" <<'PHP'
<?php
use App\Choice;
test('application type errors keep their class and message', function () {
    expect(fn () => Choice::requireList('x'))->toThrow(TypeError::class,'must be of type array');
});
test('invalid backing value is reported to Rust', function () {
    expect(fn () => Choice::from('x'))->toThrow(ValueError::class);
});
PHP
compile_suite invalid
"$dest/invalid/run" --nocapture 2> "$dest/log" || { head -c500 "$dest/log"; exit 1; }
grep -q 'case_0: 2 checks' "$dest/log"
grep -q 'case_1: 1 checks' "$dest/log"
sed 's/ValueError::class/DomainException::class/' "$dest/invalid.php" > "$dest/invalid_class.php"
compile_suite invalid_class
if "$dest/invalid_class/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '1 failed' "$dest/log"
mkdir "$dest/services"
cat > "$dest/services/Decision.php" <<'PHP'
<?php
namespace App;
class Decision {
    public function apply(int $price, bool &$changed, array &$row): int {
        $changed = false;
        $row['price'] = $price;
        return $price + 1;
    }
}
PHP
cat > "$dest/service-context.php" <<'PHP'
<?php
require __DIR__.'/services/Decision.php';
function app(string $class) { return new $class; }
return new stdClass;
PHP
cat > "$dest/decision.php" <<'PHP'
<?php
use App\Decision;
test('service writes back both reference arguments and returns a value', function () {
    $changed = true;
    $row = [];
    $result = app(Decision::class)->apply(17, $changed, $row);
    expect($changed)->toBeFalse();
    expect($row)->toBe(['price'=>17]);
    expect($result)->toBe(18);
});
test('a fixture field writes back named reference arguments', function () {
    $this->decision = new Decision;
    $changed = true;
    $row = [];
    $result = $this->decision->apply(19, changed: $changed, row: $row);
    expect($changed)->toBeFalse();
    expect($row)->toBe(['price'=>19]);
    expect($result)->toBe(20);
});
PHP
export UNIT_BOOTSTRAP="$dest/service-context.php"
php migration/unit.php "$dest/decision.php" "$dest/decision" --sources="$dest/services"
rustc --edition 2021 --test -D warnings "$dest/decision/tests.rs" -o "$dest/decision/run"
"$dest/decision/run" --nocapture 2> "$dest/log" || { head -c500 "$dest/log"; exit 1; }
grep -q 'case_0: 3 checks' "$dest/log"
grep -q 'case_1: 3 checks' "$dest/log"
cat > "$dest/predicate-context.php" <<'PHP'
<?php
namespace App;
class Rejection {
    public function shouldRetry(): bool { return false; }
}
enum Status {
    case Later;
    public function shouldRetry(): bool { return true; }
}
PHP
export UNIT_BOOTSTRAP="$dest/predicate-context.php"
cat > "$dest/predicate.php" <<'PHP'
<?php
use App\Rejection;
use App\Status;
test('both application objects and enums have retry decisions', function () {
    expect((new Rejection)->shouldRetry())->toBeFalse();
    expect(Status::Later->shouldRetry())->toBeTrue();
});
test('filtering exploded strings retains keys and zero', function () {
    $parts = array_filter(explode('/', '/a//0'), fn (string $part): bool => $part !== '');
    expect($parts)->toBe([1=>'a', 3=>'0']);
    expect(array_filter(explode('/', '/a//0'), fn ($part) => $part === ''))->toBe([0=>'', 2=>'']);
});
test('coalescing server flags preserves integers', function () {
    $_SERVER['UNIT_EXAMPLE_FLAG'] = 1;
    expect($_SERVER['UNIT_EXAMPLE_FLAG'] ?? null)->toBe(1);
    $flag = 'UNIT_EXAMPLE_FLAG';
    $_ENV[$flag] = 1;
    unset($_SERVER[$flag], $_ENV[$flag]);
    expect($_SERVER['UNIT_EXAMPLE_FLAG'] ?? 5)->toBe(5);
});
PHP
compile_suite predicate
grep -q '\.retain(' "$dest/predicate/tests.rs"
"$dest/predicate/run" --nocapture > "$dest/log" || { head -c640 "$dest/log"; exit 1; }
grep -q '3 passed' "$dest/log"
