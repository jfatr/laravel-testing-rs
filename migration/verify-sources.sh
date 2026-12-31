#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir "$dest/sources"
cat > "$dest/sources/context.php" <<'PHP'
<?php
namespace Tests\Samples;
use PHPUnit\Framework\AssertionFailedError;
trait AllValues { public static function values(): array { return array_column(self::cases(), 'value'); } }
enum Mode {case Home;case Work;}
enum Kind:string { use AllValues; case Remote='remote'; case Office='office';
    public function mode(): Mode { return match($this){self::Remote=>Mode::Home,default=>Mode::Work}; }
    public static function offices(): array {
        return array_values(array_filter(self::cases(),static fn(self $k): bool=>$k->mode()===Mode::Work));
    }
    public function onsite(): bool { return $this===self::Office; }
    public function days(): int { return match($this){self::Remote=>0,default=>5}; }
}
final class Counter {
    private int $n = 0;
    public function shouldFailWith(int $n): self { $this->n = $n; return $this; }
    public function assertCalls(int $expected = 0): void {
        expect($this->n)->toBe($expected);
    }
    public function assertAtLeast(int $amount): void {
        if ($this->n < $amount) {
            throw new AssertionFailedError('Not enough calls');
        }
    }
    public function assertEmptyCounter(): void { $this->assertCalls(0); }
}
trait RecordChecks {
    protected function recordAssertValue(int $n, \Closure $verify): void {
        expect($this->readValue($n))->toBe(5);
        $verify($n);
    }
    protected function recordAssertForward(int $n, \Closure $verify): void {
        expect($n)->toBeGreaterThan(0);
        $this->forwardValue($n,$verify);
    }
    private function forwardValue(int $n, \Closure $verify): void {
        $verify($n);
    }
    private function readValue(int $n): int { return $n+1; }
}
final class Sample {
    private const SIZE = 2;
    public static function assertAllowed(array $flags): void {
        if (in_array('blocked',$flags,true)) { throw new \RuntimeException('blocked flag'); }
    }
    public static function assertSize(array $items): void {
        expect($items)->toHaveCount(self::SIZE);
    }
}
class Export {
    public static function make(): object {
        $path = tempnam(sys_get_temp_dir(),'export');
        file_put_contents($path,'output');
        return (object)['tempFilePath'=>$path];
    }
}
if (!getenv('UNIT_BOOTSTRAP')) throw new \LogicException('executed during discovery');
return new class { use RecordChecks; };
PHP
cat > "$dest/source.php" <<'PHP'
<?php
use Tests\Samples\{Kind,Counter,Export};
const DAY = 420;
function shares(): array { return ['exact'=>[intdiv(30 * DAY,100),true],'below'=>[intdiv(30 * DAY,100)-1,false]]; }
test('shares',function(int $units,bool $expected) {
    expect($units >= 126)->toBe($expected);
})->with(shares());
test('enum',function(Kind $kind) {
    expect(['office','remote'])->toContain($kind->value);
})->with(Kind::cases());
test('indexed backed enum',function(Kind $kind) {
    expect(constant(Kind::class.'::'.$kind->name))->toBe($kind);
    expect(['office','remote'])->toContain($kind->value);
})->with(fn()=>collect(Kind::cases())->mapWithKeys(fn(Kind $kind):array=>[$kind->value=>[$kind]])->all());
test('indexed range',function(array $map) {
    expect($map)->toBe(['x1'=>1,'x2'=>2]);
})->with(['sample'=>[collect(range(1,2))->mapWithKeys(fn(int $n):array=>["x{$n}"=>$n])->all()]]);
test('fake',function() {
    $counter = new Counter();
    $counter->assertEmptyCounter();
    $counter->shouldFailWith(3);
    $counter->assertCalls(3);
    $counter->assertAtLeast(2);
});
test('filter enum before projection',function(string $label) {
    expect($label)->toBe('office');
})->with(array_map(fn(Kind $kind)=>[$kind->value],array_filter(Kind::cases(),fn(Kind $kind)=>$kind!==Kind::Remote)));
test('first row',function() {
    $found = null;
    foreach ([3,4] as $n) { $found = $n; break; }
    expect($found)->toBe(3);
});
test('service export',function() {
    $result = Export::make();
    expect(file_get_contents($result->tempFilePath))->toBe('output');
    @unlink($result->tempFilePath);
    expect(file_exists($result->tempFilePath))->toBeFalse();
    $path = Export::make()->tempFilePath;
    @unlink($path);
    expect(file_exists($path))->toBeFalse();
    $entry = ['path'=>Export::make()->tempFilePath];
    @unlink($entry['path']);
    expect(file_exists($entry['path']))->toBeFalse();
});
test('spread',function(){
    $needles = [2,3];
    expect([1,2,3])->toContain(...$needles);
    expect([2])->not->toContain(...$needles);
    expect('día')->toHaveLength(3);
});
function tupleWithCheck(string $label): array {
    return match ($label) {
        'sample'=>['ok',fn(int $number)=>expect($number)->toBe(4)],
        default=>['other',fn(int $number)=>expect($number)->toBe(5)],
    };
}
function choices(): array {
    return ['row'=>['key',fn(int $number)=>expect($number)->toBe(4)]];
}
function byKey(string $key): array {
    return collect(choices())->firstOrFail(fn(array $row):bool=>$row[0]===$key);
}
test('guard blocks',function(){
    Tests\Samples\Sample::assertAllowed(['blocked']);
})->throws(RuntimeException::class,'blocked flag');
test('guard allows',function(){
    Tests\Samples\Sample::assertAllowed(['ok']);
})->throwsNoExceptions();
test('filtered enum',function(Kind $kind){
    expect($kind)->toBe(Kind::Office);
})->with(fn():array=>array_values(array_filter(Kind::cases(),
    fn(Kind $k):bool=>$k->days()===5 && $k!==Kind::Remote)));
test('rejected enum',function(?Kind $kind){
    expect($kind)->not->toBe(Kind::Office);
})->with(fn():array=>collect(Kind::cases())->reject(fn(Kind $k):bool=>$k->onsite())
    ->mapWithKeys(fn(Kind $k):array=>[$k->value=>[$k]])->put('none',[null])->all());
function combinations(): array {
    $groups = [[Kind::class,'kind',Kind::cases()]];
    $cases = [];
    foreach ($groups as [$type,$column,$members]) {
        foreach ($members as $member) {
            $cases[class_basename($type).' '.$column.' '.$member->value] = [$type,$column,$member];
        }
    }
    return $cases;
}
test('tuple and enum',function(string $type,string $column,Kind $member){
    expect($type)->toBe(Kind::class);
    expect($column)->toBe('kind');
    expect($member)->toBeInstanceOf(Kind::class);
})->with(combinations());
const LABELS = ['x'=>1,'y'=>2];
dataset('product',function(): array {
    $rows = [];
    foreach (['a','b'] as $left) {
        foreach (array_keys(LABELS) as $right) {
            $rows["{$left} - {$right}"] = [$left,$right];
        }
    }
    return $rows;
});
test('cartesian rows',function(string $left,string $right){
    expect(['a','b'])->toContain($left);
    expect(['x','y'])->toContain($right);
})->with('product');
test('combined enum keys',function(Kind $kind) {
    expect(Kind::values())->toContain($kind->value);
})->with(fn():array=>array_combine(Kind::values(),array_map(fn(Kind $kind):array=>[$kind],Kind::cases())));
test('tuple assertion callback',function(){
    [, $verify] = byKey('key');
    $this->recordAssertValue(4,fn(int $n)=>$verify($n));
    [$value,$check] = tupleWithCheck('sample');
    expect($value)->toBe('ok');
    $this->recordAssertValue(4,$check);
});
test('direct dataset callback',function(Closure $check){
    expect(4)->toBe(4);
    $check(4);
})->with(['sample'=>[fn(int $n)=>expect($n)->toBe(4)]]);
test('traits',function(){
    $this->recordAssertValue(4,fn(int $n)=>expect($n)->toBe(4));
});
test('static',function(){
    Tests\Samples\Sample::assertSize([1,2]);
    $counts = ['one'=>0];
    $counts['one']++;
    $expected = [1,2];
    expect([1,2])->not->toBeEmpty()->each->toBeInt()->toBeGreaterThan(0)
        ->and([1])->each->toBeIn($expected)
        ->and([['one'=>1]])->each->toMatchArray(['one'=>1])
        ->and($counts['one'])->toBe(1);
});
test('guard',function(){
    if (true) { expect(7)->toBe(7); return; }
    expect(1)->toBe(2);
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1" --sources="$dest/sources" || { cat "$dest/$1/report.json"; exit 1; }
    rustc --test --edition=2021 -Dwarnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite source
php -r '
$r=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
if (count($r["cases"])!==30 || !str_contains($r["cases"][2]["name"],"Kind Enum (Remote, ".chr(39)."remote".chr(39).")")) exit(1);
' "$dest/source/report.json"
cat > "$dest/boot.php" <<'PHP'
<?php
function collect(array $items) {
    return new class($items) {
        public function __construct(private array $items) {}
        public function firstOrFail(callable $fn) {
            foreach ($this->items as $item) if ($fn($item)) return $item;
            throw new LogicException('no matching row');
        }
    };
}
function class_uses_recursive($object) { return class_uses($object); }
return require __DIR__.'/sources/context.php';
PHP
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/source/run"
cat > "$dest/negative.php" <<'PHP'
<?php
test('wrong count',function(){ (new Tests\Samples\Counter())->assertCalls(1); });
PHP
compile_suite negative
cat > "$dest/guard-negative.php" <<'PHP'
<?php
test('below minimum',function(){ (new Tests\Samples\Counter())->assertAtLeast(1); });
PHP
compile_suite guard-negative
cat > "$dest/failure-boot.php" <<'PHP'
<?php
namespace PHPUnit\Framework;
class AssertionFailedError extends \Exception {}
return require __DIR__.'/sources/context.php';
PHP
if UNIT_BOOTSTRAP="$dest/failure-boot.php" "$dest/guard-negative/run" > "$dest/failure" 2>&1; then exit 1; fi
grep -q 'Not enough calls' "$dest/failure"
grep -q '1 failed' "$dest/failure"
export UNIT_BOOTSTRAP="$dest/sources/context.php"
if "$dest/negative/run" > "$dest/error" 2>&1; then exit 1; fi
grep -q '1 failed' "$dest/error"
echo '// changed' >> "$dest/sources/context.php"
if "$dest/source/run" --exact case_4 > "$dest/stale" 2>&1; then exit 1; fi
grep -q '1 failed' "$dest/stale"

cat > "$dest/functions.php" <<'PHP'
<?php
if (!getenv('UNIT_BOOTSTRAP')) throw new LogicException('executed during discovery');
if (!function_exists('caseUpper')) {
    function caseUpper(string $input): string { return strtoupper($input); }
}
function caseAdd(int $a, int $b = 3): int { return $a+$b; }
PHP
cat > "$dest/sources/builders.php" <<'PHP'
<?php
namespace App;
final class SampleGenerator {
    public static function validWord(): string { return 'word'; }
}
namespace Database\Factories;
final class SampleFactory {
    public static function row(string $word): array { return ['word'=>$word]; }
}
PHP
cat > "$dest/app.php" <<'PHP'
<?php
namespace App;
require __DIR__.'/functions.php';
require __DIR__.'/sources/builders.php';
require __DIR__.'/sources/context.php';
class Policy {
    public function assertUsable(): void { throw new \LogicException(); }
    public function assertSizeWithinLimit(int $size): void {
        if ($size>5) throw new \LengthException('too long');
    }
}
PHP
cat > "$dest/more.php" <<'PHP'
<?php
use Tests\Samples\Kind;
test('global functions', function () {
    expect(caseUpper('ready'))->toBe('READY');
    expect(caseAdd(b:4,a:2))->toBe(6);
    usleep(1);
});
function basis(string $text): array { return ['word'=>$text]; }
function fullRow(): array { $other = ['other']; return [basis('word'),$other]; }
$fixed = [Kind::Office];
test('builder input',function(string $sample,array $data,array $local,array $fixture) {
    expect($sample)->toBe('word')->and($data)->toBe($local[0])->and($fixture)->toBe([Kind::Office]);
})->with(['builders'=>[App\SampleGenerator::validWord(), Database\Factories\SampleFactory::row(word:'word'), fullRow(), $fixed]]);
test('dynamic unset', function () {
    $rows = [['a'=>1,'b'=>2]];
    $key = 'a';
    unset($rows[0][$key]);
    expect($rows)->toBe([['b'=>2]]);
});
test('case catalog',function (Kind $kind) {
    expect($kind->value)->toBe('office');
})->with(collect(Kind::offices())->mapWithKeys(fn(Kind $k):array=>[$k->value=>[$k]])->all());
test('selected enum cases',function (Kind $kind) {
    expect($kind->value)->toBe('office');
})->with([Kind::Office]);
test('application precondition',function () {
    $policy = new App\Policy();
    $policy->assertSizeWithinLimit(3);
    expect(fn()=>$policy->assertUsable())->toThrow(LogicException::class);
    expect(fn()=>$policy->assertSizeWithinLimit(6))->toThrow(LengthException::class);
});
PHP
export UNIT_BOOTSTRAP="$dest/app.php"
php migration/unit.php "$dest/more.php" "$dest/more" --sources="$dest/sources" --sources="$dest/functions.php"
rustc --test --edition=2021 -Dwarnings "$dest/more/tests.rs" -o "$dest/more/run"
"$dest/more/run"
echo '// changed' >> "$dest/functions.php"
if "$dest/more/run" --exact case_0 > "$dest/changed" 2>&1; then exit 1; fi
grep -q '1 failed' "$dest/changed"

cat > "$dest/disk.php" <<'PHP'
<?php
use Illuminate\Support\Facades\Storage;
test('protected disk', function () {
    Storage::fake('local');
    expect(true)->toBeTrue();
});
test('independent', function () { expect(true)->toBeTrue(); });
PHP
compile_suite disk
# The runtime defines the guard, and only the case with the disk takes it.
test "$(grep -c '= fake_disk_guard();$' "$dest/disk/tests.rs")" -eq 1
grep -A1 '^fn case_0()' "$dest/disk/tests.rs" | grep -q '= fake_disk_guard();$'
cat > "$dest/forward.php" <<'PHP'
<?php
function visitNumber(int $n,Closure $verify): void {
    $verify($n);
}
test('through dataset',function(Closure $verify){
    $this->recordAssertForward(4,$verify);
})->with(['first'=>[fn(int $n)=>expect($n)->toBe(4)]]);
test('through function',function(){
    visitNumber(4,fn(int $n)=>expect($n)->toBe(4));
});
test('converted message',function(){
    $code = 1234;
    expect(fn()=>throw new RuntimeException('code 1234'))->toThrow(RuntimeException::class,(string)$code);
});
PHP
compile_suite forward
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/forward/run"
sed -e 's/toBe(4)/toBe(5)/g' -e 's/code = 1234/code = 1235/' "$dest/forward.php" > "$dest/wrong.php"
compile_suite wrong
if UNIT_BOOTSTRAP="$dest/boot.php" "$dest/wrong/run" > "$dest/wrong.log" 2>&1; then exit 1; fi
grep -q '3 failed' "$dest/wrong.log"
mkdir "$dest/maps"
cat > "$dest/maps/Values.php" <<'PHP'
<?php
namespace App;
final class Price {
    public static function twice(int $n): int { return $n * 2; }
}
namespace Tests\Support\Payloads;
final class Values {
    public const int LIMIT = 2;
    public static function input(array $args): array {
        return array_merge(['default'=>true], $args);
    }
    public static function names(string $prefix, int $count): array {
        return array_map(fn(int $i):string=>"{$prefix}{$i}",range(1,$count));
    }
    public static function combinations(): array {
        $count = self::LIMIT;
        return ['small'=>[self::names('a',$count),'a2'],'large'=>[self::names('b',$count),'b2']];
    }
    public static function labels(): array { return ['small','large']; }
}
if (!getenv('MAPPING_BOOT')) throw new \RuntimeException('Loaded dataset code during discovery');
PHP
cat > "$dest/Bounded.php" <<'PHP'
<?php
use Tests\Support\Payloads\Values;
test('named payload provider',function(array $names,string $last) {
    expect($names[1])->toBe($last);
})->with(Values::combinations());
function formatted(string ...$names): string {
    return implode(',',array_map(static fn(string $name): string=>'#'.$name,$names));
}
test('named builders',function(int $price,string $names) {
    expect($price)->toBe(10)->and($names)->toBe('#a,#b');
})->with(['sample'=>[App\Price::twice(5),formatted('a','b')]]);
test('list from source',function(string $label) {
    expect(['small','large'])->toContain($label);
})->with(Values::labels());
test('bounded input map',function(array $items) {
    expect($items)->toHaveCount(3);
    expect($items[2])->toBe(['default'=>true,'position'=>3]);
})->with(['row'=>[array_map(fn(int $n):array=>Values::input(['position'=>$n]),range(1,Values::LIMIT+1))]]);
PHP
php migration/unit.php "$dest/Bounded.php" "$dest/bounded" --sources="$dest/maps"
rustc --test --edition=2021 -Dwarnings "$dest/bounded/tests.rs" -o "$dest/bounded/run"
MAPPING_BOOT=1 UNIT_BOOTSTRAP="$dest/maps/Values.php" "$dest/bounded/run" | tee "$dest/maps-log"
grep -q '6 passed; 0 failed' "$dest/maps-log"
echo '// source revision changed' >> "$dest/maps/Values.php"
if MAPPING_BOOT=1 UNIT_BOOTSTRAP="$dest/maps/Values.php" "$dest/bounded/run" > "$dest/changed" 2>&1; then exit 1; fi
grep -q '2 failed' "$dest/changed"
grep -q 'Fixture provider changed' "$dest/changed"
