#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/service.php" <<'PHP'
<?php
namespace App;
final class Processor {
    public array $seen = [];
    public function getAttributes(): array { return ['id'=>7]; }
    public static function collection(): \ArrayObject {
        trigger_error('diagnostic outside the protocol', E_USER_NOTICE);
        return new \ArrayObject(['left'=>['id'=>42]]);
    }
    public function next(int $value): ?self { return $value ? $this : null; }
    public function values(): array { return ['id'=>7]; }
    public function remember(string $key, int $n): void { $this->seen[$key] = $n; }
    public static function apply(array $values, callable $fn): array { return array_map($fn,$values); }
    public static function entries(): \Generator {
        $item = new self;
        yield 'same' => $item;
        if ($item->seen !== ['step'=>1]) throw new \LogicException('advanced too early');
        yield 'same' => null;
    }
    public static int $calls = 0;
    public static function once(): int { return ++self::$calls; }
    public static function twice(int $n): int { return 2*$n; }
    public function raiseError(): int { throw new \LogicException('unexpected branch'); }
    public static function fail(): int { throw new \LogicException('unexpected branch'); }
}
final class Vault {
    protected function secret(int $n): int { return 40+$n; }
}
PHP
mkdir -p "$dest/sample/app" "$dest/sample/tests/Unit"
cat > "$dest/sample/app/Ledger.php" <<'PHP'
<?php
namespace App;
final class Ledger {
    public static array $log = [];
    public static function take(): array { $log = self::$log; self::$log = []; return $log; }
    public function fill(int $n, ?array &$found = null, ?string &$label = null): int { $found[] = $n; $label = 'n'.$n; return $n; }
    public static function rows(): \Generator { try { yield 1; yield 2; } finally { self::$log[] = 'closed'; } }
}
PHP
cat > "$dest/sample/app/Restore.php" <<'PHP'
<?php
namespace App;
final class Restore {
    public function __destruct() { Ledger::$log[] = 'restored'; }
}
PHP
cat > "$dest/sample/app/Holder.php" <<'PHP'
<?php
namespace App;
final class Holder {
    private array $held;
    public function __construct() { $this->held = [new Restore]; }
    public function size(): int { return count($this->held); }
}
PHP
cat "$dest/sample/app/Ledger.php" <(tail -n +3 "$dest/sample/app/Restore.php") <(tail -n +3 "$dest/sample/app/Holder.php") > "$dest/ledger.php"
cat > "$dest/sample/tests/Unit/LedgerTest.php" <<'PHP'
<?php
use App\Holder;
use App\Ledger;
use App\Restore;
function fillLedger(Ledger $ledger): array {
    $found=[];
    $total=$ledger->fill(3,$found)+$ledger->fill(4,$found);
    return [$total,$found];
}
test('application methods write to local arguments',function(){
    $ledger=new Ledger;
    $label=null;
    $ledger->fill(5,label: $label);
    expect($label)->toBe('n5')->and(fillLedger($ledger))->toBe([7,[3,4]]);
});
test('an exception leaves and closes a generator',function(){
    try {
        foreach (Ledger::rows() as $row) {
            throw new RuntimeException('stop');
        }
    } catch (RuntimeException $error) {
        expect($error->getMessage())->toBe('stop');
    }
    expect(Ledger::take())->toBe(['closed']);
});
test('unset runs a fixture destructor',function(){
    $restore=new Restore;
    unset($restore);
    expect(Ledger::take())->toBe(['restored']);
    $holder=new Holder;
    unset($holder);
    expect(Ledger::take())->toBe(['restored']);
});
test('unset leaves an object that something else of the test has',function(){
    $holder=new Holder;
    $other=$holder;
    unset($holder);
    expect(Ledger::take())->toBe([])->and($other->size())->toBe(1);
    $listed=new Holder;
    $list=['in'=>[$listed]];
    unset($listed);
    expect(Ledger::take())->toBe([])->and($list['in'][0]->size())->toBe(1);
    $captured=new Holder;
    $size=function() use ($captured) { expect($captured->size())->toBe(1); };
    unset($captured);
    expect(Ledger::take())->toBe([]);
    $size();
    $captured=new Holder;
    unset($captured);
    expect(Ledger::take())->toBe(['restored']);
});
test('unset ends an object that only a closure that is gone had',function(){
    $holder=new Holder;
    array_map(function($size) use ($holder) { expect($holder->size())->toBe($size); },[1]);
    unset($holder);
    expect(Ledger::take())->toBe(['restored']);
});
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use App\Processor;
function labelledItems(string $prefix='id'): iterable {
    foreach ((new Processor())->values() as $row) {
        yield $prefix.$row => $row + 1;
    }
}
const INITIAL = ['nested'=>[true,null,-1], '02'=>'keep'];
describe('optional calls', function () {
    function choose(Processor|string $choice): Processor|string { return $choice; }
    test('skips the rest of the chain on null', function () {
        $p = new Processor();
        $absent = null;
        expect($absent?->next(Processor::fail())->values()[Processor::fail()])->toBeNull();
        expect($p->next(0)?->next(Processor::fail())?->seen)->toBeNull();
        expect(choose($p)?->next(1)->values()['id'])->toBe(7);
        expect(choose('ok'))->toBe('ok');
        expect($p instanceof Processor)->toBeTrue();
        expect(parse_url('https://example.org/a', PHP_URL_PATH))->toBe('/a');
    });
});
test('literal dotted keys, nested offsets and mixed numeric comparisons', function () {
    $data = ['errors.0.name'=>null,'items'=>[['value'=>1]]];
    expect($data)->toHaveKeys(['errors.0.name','items.0.value'])->not->toHaveKey('items.00.value');
    expect(5.0)->toBeLessThanOrEqual(10)->toBeGreaterThan(4)->toBeGreaterThanOrEqual(5);
    expect(2)->toBeLessThan(2.5);
});
test('keyed filters and nested list targets',function () {
    $out = new Processor();
    $values = array_filter(['a'=>1,'b'=>2,'c'=>3],fn(int $v,string $k)=>$v > 1 && $k !== 'c',ARRAY_FILTER_USE_BOTH);
    expect($values)->toBe(['b'=>2]);
    foreach ([['a',[2,3]],['b',[4,5]]] as [$name,[$n,$factor]]) {
        $out->remember($name,$n * $factor);
    }
    expect($out->seen)->toBe(['a'=>6,'b'=>20]);
});
test('nested writes and offsets', function () {
    $values = ['before'=>['remove'=>'x']];
    $values['before']['keep'][] = 'a';
    unset($values['before']['remove']);
    $amount = null;
    $field = 'key';
    $map = [];
    $map[$field] ??= 3;
    $map[$field] ??= Processor::fail();
    expect($map)->toBe(['key'=>3]);
    $amount ??= 4;
    $amount ??= Processor::fail();
    $amount += 2;
    $amount -= 1;
    $label = 'a';
    $label .= 'b';
    expect($values)->toBe(['before'=>['keep'=>['a']]]);
    expect($amount)->toBe(5)->and($label)->toBe('ab');
    expect(Processor::collection()['left']['id'])->toBe(42);
});
test('array keys and copies', function () {
    $values = INITIAL;
    $original = $values;
    $key = '2';
    $values[$key] = 'first';
    $values[] = 'next';
    $values['02'] = 'updated';
    expect($original['02'])->toBe('keep');
    expect($values[$key])->toBe('first');
    expect($values)->toBe(['nested'=>[true,null,-1],'02'=>'updated',2=>'first',3=>'next']);
    expect([$key=>'a',2=>'b','c'])->toBe([2=>'b',3=>'c']);
    $build = fn(array $options = ['x'=>-2]) => $options['x'];
    expect($build())->toBe(-2);
    expect(parse_url('https://example.org/path')['path'])->toBe('/path');
});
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
test('destructuring and keyed iteration', function () {
    $out = new Processor();
    [$a,,$b] = [2,3,4];
    ['n'=>$c] = ['n'=>7];
    foreach (['x'=>$a,'y'=>$b,'z'=>$c] as $key=>$value) {
        $double = Processor::twice($value);
        $out->remember($key,$double);
    }
    expect($out->seen)->toBe(['x'=>4,'y'=>8,'z'=>14]);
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
test('shorthand ternary evaluates the input once',function () {
    expect(Processor::once() ?: Processor::fail())->toBe(1);
    expect(Processor::once())->toBe(2);
    expect('0' ?: 'fallback')->toBe('fallback');
    $number = '12';
    expect(-$number)->toBe(-12);
});
test('break does not run the for step',function() {
    $n = 0;
    $history = [];
    while ($n < 5) {
        if ($n === 0) { $history[] = 0; }
        elseif ($n > 1) {
            if ($n === 3) { $history[] = 3; break; }
        }
        $n++;
    }
    expect($history)->toBe([0,3])->and($n)->toBe(3);
    $accepted = [];
    foreach ([0,1] as $entry) {
        try { $item = $entry ? 7 : Processor::fail(); }
        catch (LogicException) { continue; }
        $accepted[] = $item;
    }
    expect($accepted)->toBe([7]);
    $stopped = 0;
    for ($index=0; $index<3; $index++) {
        try {
            Processor::twice($index);
            break;
        } catch (LogicException) { $stopped = 2; }
    }
    expect($index)->toBe(0);
    $sequence = [];
    foreach ([1,2,3,4] as $entry) {
        if ($entry<3) {
            if ($entry===1) { $sequence[] = 9; continue; }
            $sequence[] = 8;
            continue;
        }
        if ($entry===4) { $sequence[] = 7; }
        elseif ($entry===3) { $sequence[] = 6; continue; }
        $sequence[] = 0;
    }
    expect($sequence)->toBe([9,8,6,7,0]);
    $collected = [];
    foreach (labelledItems() as $key=>$value) {
        $collected[$key] = $value;
    }
    expect($collected)->toBe(['id7'=>8]);
    $items = [0,1,2,3];
    $seen = [];
    for ($n = 0; $n < count($items); $n++) {
        if ($n === 0) {
            continue; // leading item
        }
        $seen[] = $n;
        if ($n === 2) break;
    }
    expect($seen)->toBe([1,2])->and($n)->toBe(2);
    $sum = 0;
    for ($i = 1, $limit = count($items) - $i; $i < $limit; $i++) {
        $sum += $i;
    }
    expect($sum)->toBe(3)->and($limit)->toBe(3);
    for ($index=0; $index<5; $index++) {
        if ($index===3) break;
    }
    expect($index)->toBe(3);
    for ($pass=0; $pass<2; $pass++) {
        $one = $pass+1;
        $two = $one+1;
    }
    expect($two)->toBe(3);
    do {
        $latest = $two + 1;
    } while ($latest < 4);
    expect($latest)->toBe(4);
    dump("count $latest");
    expect(new Processor())->getAttributes()->id->toBe(7)->seen->toBe([]);
    $trace = [];
    for ($cursor = 8; $cursor > 0; $cursor = intdiv($cursor,2)) {
        $trace[] = $cursor;
    }
    expect($trace)->toBe([8,4,2,1]);
});
function throwingFactory(): Closure { return fn()=>Processor::fail(); }
test('exception from closure factory',function() {
    expect(throwingFactory())->toThrow(LogicException::class,'unexpected branch');
    $processor = new Processor();
    expect(fn()=>$processor?->raiseError())->toThrow(LogicException::class);
});
test('return after verifying a caught service exception',function() {
    try { Processor::fail(); }
    catch (LogicException $error) {
        expect($error->getMessage())->toBe('unexpected branch');
        return;
    }
    throw new LogicException('missing exception');
});
test('binary values survive PHP round trips',function () {
    $data = random_bytes(24);
    expect(strlen($data))->toBe(24);
    expect(base64_decode(base64_encode($data),true))->toBe($data);
    expect(hash('sha256','abc'))->toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(hash_equals(hash_hmac('sha256','example',$data),hash_hmac('sha256','example',$data)))->toBeTrue();
});
PHP
php migration/unit.php "$dest/example.php" "$dest/out"
export UNIT_BOOTSTRAP="$dest/service.php"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
cat > "$dest/conditional.php" <<'PHP'
<?php
test('do not catch the failure after a successful call',function() {
    try { App\Processor::once(); }
    catch (LogicException $error) {
        expect($error->getMessage())->toBe('missing exception');
        return;
    }
    throw new LogicException('missing exception');
});
test('conditional unset must not use a stale value', function () {
    $data = ['key'=>1];
    if (true) { unset($data['key']); }
    expect($data['key'])->toBe(1);
});
test('loop carried state must not use a stale value', function () {
    $sum = 0;
    foreach ([1,2] as $value) { $sum = $sum + $value; }
    expect($sum)->toBe(0);
});
test('conditional list assignment must not use a stale value', function () {
    $initial = 1;
    if (true) { [$initial] = [2]; }
    expect($initial)->toBe(1);
});
test('mutation in a branch must not use a stale value', function () {
    $values = ['before'];
    if (true) { $values[0] = 'after'; }
    expect($values)->toBe(['before']);
});
PHP
php migration/unit.php "$dest/conditional.php" "$dest/wrong"
rustc --edition 2021 --test -D warnings "$dest/wrong/tests.rs" -o "$dest/wrong/run"
if "$dest/wrong/run" > "$dest/negative.log" 2>&1; then exit 1; fi
grep -q '0 passed; 5 failed' "$dest/negative.log"
cat > "$dest/state.php" <<'PHP'
<?php
use App\Processor;
test('pulls duplicate keys and null values in order', function () {
    $keys = [];
    foreach (Processor::entries() as $key=>$item) {
        $keys[] = $key;
        if ($item !== null) { $item->remember('step',1); }
        else { expect($item)->toBeNull(); }
    }
    expect($keys)->toBe(['same','same']);
});
test('merges all paths and keeps the original on fallthrough', function () {
    $items = [];
    $total = 0;
    $seen = 0;
    foreach ([0,1,2,3] as $n) {
        $seen += 1;
        if ($n === 1) { continue; }
        if ($n === 0) { $label = 'first'; }
        elseif ($n === 2) { $label = 'second'; }
        else { $label = 'third'; }
        $items[] = $label;
        if ($n > 0) { $total += $n; }
    }
    expect($items)->toBe(['first','second','third']);
    expect($total)->toBe(5);
    expect($seen)->toBe(4);
});
test('nested loops preserve the last target and skip empty input', function () {
    $last = 10;
    $sum = 0;
    for ($i=0; $i<2; $i++) {
        foreach ([[1],[2]] as [$last]) { $sum += $last; }
    }
    foreach ([] as $last) { $sum = 0; }
    expect($sum)->toBe(6);
    expect($last)->toBe(2);
});
test('callback returns before the fallback', function () {
    $read = function (int $n): int {
        if ($n === 1) { $n = 9; return $n; }
        return $n + 2;
    };
    expect($read(1))->toBe(9);
    expect($read(2))->toBe(4);
});
PHP
php migration/unit.php "$dest/state.php" "$dest/state"
rustc --edition 2021 --test -D warnings "$dest/state/tests.rs" -o "$dest/state/run"
"$dest/state/run"
cat > "$dest/rejected.php" <<'PHP'
<?php
test('partial initialization',function () {
    if (false) { $a = 1; }
    expect($a)->toBe(1);
});
test('empty loop cannot initialize a variable',function () {
    foreach ([] as $v) { $a = $v; }
    expect($a)->toBe(1);
});
test('conditional unset',function () {
    $a = 1;
    if (true) { unset($a); }
    expect($a)->toBe(1);
});
test('modified counter',function () {
    for ($i=0; $i<2; $i++) { $i = 4; }
    expect(true)->toBeTrue();
});
PHP
status=0
php migration/unit.php "$dest/rejected.php" "$dest/review" || status=$?
test "$status" = 2
test ! -f "$dest/review/tests.rs"
cat > "$dest/arrays.php" <<'PHP'
<?php
use App\Processor;
test('closures and builtins preserve array keys',function () {
    $suffix = '!';
    $map = function (string $name) use ($suffix): string { return $name.$suffix; };
    $names = array_filter(['a'=>'red','b'=>3,'c'=>'blue'],is_string(...));
    expect(array_map($map,$names))->toBe(['a'=>'red!','c'=>'blue!']);
    expect(array_map('strval',[1,2]))->toBe(['1','2']);
    $keep = fn(int $value): bool => $value > 1;
    expect($keep instanceof Closure)->toBeTrue();
    expect(array_filter([1,2],$keep))->toBe([1=>2]);
    expect(array_map(function ($x,$y) { return $x+$y; },[1,2],[3,4]))->toBe([4,6]);
});
test('match without a default is lazy',function () {
    $choice = 2;
    expect(match ($choice) { 1=>Processor::fail(), 2=>7 })->toBe(7);
    expect(fn(): int => Processor::fail())->toThrow(LogicException::class,'unexpected');
    expect(fn() => throw new RuntimeException('example'))->toThrow(RuntimeException::class);
});
PHP
php migration/unit.php "$dest/arrays.php" "$dest/arrays"
rustc --edition 2021 --test -D warnings "$dest/arrays/tests.rs" -o "$dest/arrays/run"
"$dest/arrays/run"
sed -e 's/$choice = 2;/$choice = 3;/' -e 's/$map = function .*;/$map = "strval";/' "$dest/arrays.php" > "$dest/invalid.php"
php migration/unit.php "$dest/invalid.php" "$dest/invalid"
rustc --edition 2021 --test -D warnings "$dest/invalid/tests.rs" -o "$dest/invalid/run"
if "$dest/invalid/run" > "$dest/invalid.log" 2>&1; then exit 1; fi
grep -q 'UnhandledMatchError' "$dest/invalid.log"
grep -q 'asClosure' "$dest/invalid.log"
grep -q '0 passed; 2 failed' "$dest/invalid.log"
mkdir "$dest/operations"
export UNIT_BOOTSTRAP="$dest/paths.php"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
function database_path(string $path): string { return __DIR__.'/'.$path; }
function base_path(string $path): string { return database_path(substr($path,9)); }
function app(): object { return new class {
    public function environment(string $name): bool { return $name==='testing'; }
}; }
function config(string $key): mixed { return $key==='app.env' ? 'testing' : null; }
PHP
echo '<?php return 42;' > "$dest/operations/example.php"
printf 'sample' > "$dest/input.txt"
cat > "$dest/paths-test.php" <<'PHP'
<?php
uses()->group('fixtures');
test('reads local fixtures at runtime', function () {
    $value = require database_path('operations/example.php');
    assert($value === 42);
    $viaBase = require base_path('database/operations/example.php');
    expect($viaBase)->toBe(42);
    expect($value)->toBe(42);
    expect(file_get_contents(database_path('input.txt')))->toBe('sample');
});
PHP
php migration/unit.php "$dest/paths-test.php" "$dest/paths"
rustc --edition 2021 --test -D warnings "$dest/paths/tests.rs" -o "$dest/paths/run"
"$dest/paths/run"
sed 's@operations/example.php@../example.php@' "$dest/paths-test.php" > "$dest/outside.php"
status=0
php migration/unit.php "$dest/outside.php" "$dest/outside" || status=$?
test "$status" = 2
test ! -f "$dest/outside/tests.rs"
sed "s@database_path('input.txt')@'php://memory'@" "$dest/paths-test.php" > "$dest/stream.php"
php migration/unit.php "$dest/stream.php" "$dest/stream"
rustc --edition 2021 --test -D warnings "$dest/stream/tests.rs" -o "$dest/stream/run"
if "$dest/stream/run" > "$dest/stream.log" 2>&1; then exit 1; fi
grep -q 'Expected a local file' "$dest/stream.log"

mkdir "$dest/tmp"
printf 'unchanged' > "$dest/keep"
cat > "$dest/files.php" <<'PHP'
<?php
test('reject directory traversal',function(){
    mkdir(sys_get_temp_dir().'/../outside');
    expect(true)->toBeTrue();
});
test('propagate an unexpected exception',function(){
    strlen('ok');
    throw new DomainException('failure');
})->throwsNoExceptions();
test('reject unrelated streams',function(){
    $root = sys_get_temp_dir();
    $file = fopen(database_path('keep'),'w');
    expect(true)->toBeTrue();
});
test('cleanup after failure', function () {
    $path = tempnam(sys_get_temp_dir(),'test');
    file_put_contents($path.'.txt','payload');
    expect(@unlink($path.".missing"))->toBeFalse();
    expect(false)->toBeTrue();
});
test('reject unrelated writes', function () {
    $path = tempnam(sys_get_temp_dir(),'test');
    file_put_contents(database_path('keep'),'changed');
    expect(true)->toBeTrue();
});
test('reject unrelated deletes even with suppression', function () {
    $path = tempnam(sys_get_temp_dir(),'test');
    @unlink(database_path('keep'));
    expect(true)->toBeTrue();
});
PHP
php migration/unit.php "$dest/files.php" "$dest/files"
rustc --edition 2021 --test -D warnings "$dest/files/tests.rs" -o "$dest/files/run"
if TMPDIR="$dest/tmp" "$dest/files/run" --nocapture > "$dest/files.log" 2>&1; then exit 1; fi
{ grep -q '0 passed; 6 failed' "$dest/files.log" &&
  grep -q 'Expected a case-local directory' "$dest/files.log" &&
  grep -q 'failure' "$dest/files.log" &&
  test "$(grep -c 'Expected a case-local temporary file' "$dest/files.log")" -ge 3 &&
  test "$(cat "$dest/keep")" = unchanged &&
  test -z "$(find "$dest/tmp" -mindepth 1 -print)"; } || { cat "$dest/files.log"; find "$dest/tmp" -mindepth 1; exit 1; }

# In storage/app a test may delete what the application made in this process, and nothing older.
mkdir -p "$dest/storage/app"
printf 'unchanged' > "$dest/storage/app/older.txt"
cat > "$dest/stored-boot.php" <<'PHP'
<?php
namespace {
    function storage_path(string $path = ''): string { return __DIR__.'/storage/'.$path; }
}
namespace App {
    final class Report {
        public static function write(string $name): string {
            $path = \storage_path('app/'.$name);
            file_put_contents($path,'report');
            return $path;
        }
    }
}
PHP
cat > "$dest/stored.php" <<'PHP'
<?php
test('deletes the file that the application made',function(){
    $path = \App\Report::write('new.txt');
    @unlink($path);
    expect(file_exists($path))->toBeFalse();
});
PHP
sed 's/new.txt/older.txt/' "$dest/stored.php" > "$dest/stored-older.php"
for name in stored stored-older; do
    php migration/unit.php "$dest/$name.php" "$dest/$name"
    rustc --edition 2021 --test -D warnings "$dest/$name/tests.rs" -o "$dest/$name/run"
done
# The age of a file counts in seconds.
sleep 1
UNIT_BOOTSTRAP="$dest/stored-boot.php" "$dest/stored/run"
if UNIT_BOOTSTRAP="$dest/stored-boot.php" "$dest/stored-older/run" > "$dest/stored.log" 2>&1; then exit 1; fi
grep -q 'Expected a case-local temporary file' "$dest/stored.log"
test -f "$dest/storage/app/older.txt"

cat > "$dest/private-stream.php" <<'PHP'
<?php
const ERROR_TEXT = 'example';
test('match constant message',function(){
    expect(fn()=>throw new DomainException('example'))->toThrow(DomainException::class,ERROR_TEXT);
});
test('explicitly expect a normal return',function(){
    try { strlen('ok'); }
    catch (Throwable $e) { $this->fail($e->getMessage()); }
})->throwsNoExceptions();
test('named dataset expression',function(string $label){
    expect($label)->toBe('AAA!');
})->with(['sample'=>[str_replace('B','A',str_repeat('B',3)).'!']]);
test('create nested temporary files',function(){
    $path = sys_get_temp_dir().'/one/two';
    mkdir($path,0700,true);
    file_put_contents($path.'/file','ok');
    expect(unlink($path.'/file'))->toBeTrue();
    expect(rmdir($path))->toBeTrue();
});
test('break after writing loop state', function () {
    $seen = [];
    foreach ([1,2,3] as $entry) {
        if ($entry === 1) continue;
        $seen[] = $entry;
        break;
    }
    expect($seen)->toBe([2]);
    $found = null;
    $sum = 0;
    foreach ([1,2,3,4] as $n) {
        if ($n === 1) {
            $sum += 1;
            continue;
        }
        if ($n === 3) {
            $found = $n;
            break;
        }
        $sum += $n;
    }
    expect($found)->toBe(3);
    expect($sum)->toBe(3);
});
test('continue the outer loop after committing both states', function () {
    $count = 0;
    $kept = 0;
    foreach ([[1,2,3],[],[3]] as $row) {
        foreach ($row as $item) {
            $count++;
            if ($item === 2) continue 2;
        }
        $kept++;
    }
    expect($count)->toBe(3);
    expect($kept)->toBe(2);
});
test('break only the nested loop', function () {
    $total = 0;
    foreach ([1,2] as $index) {
        foreach ([1,2,3] as $n) {
            if ($n > $index) break;
            $total += $n;
        }
    }
    expect($total)->toBe(4);
});
function firstValue(array $groups,string $path): array {
    try {
        foreach ($groups as $group) {
            foreach ($group as $row) {
                return $row;
            }
        }
        return [];
    } finally { file_put_contents($path,'closed'); }
}
test('complementary guards within a loop',function(){
    $results = [];
    foreach (['item_id',null,'id'] as $entry) {
        if ($entry===null) { $expected = 'missing'; }
        else { $label = strtoupper($entry); $expected = $label; }
        $alternate = $entry!==null && str_ends_with($label,'_ID') ? $label : null;
        $results[] = [$expected,$alternate];
    }
    expect($results)->toBe([['ITEM_ID','ITEM_ID'],['missing',null],['ID',null]]);
});
test('first nested value still closes the fixture',function(){
    $path = sys_get_temp_dir().'/first.txt';
    expect(firstValue([[],[[1],[2]]],$path))->toBe([1]);
    expect(file_get_contents($path))->toBe('closed');
    unlink($path);
    expect(firstValue([],$path))->toBe([]);
    expect(file_get_contents($path))->toBe('closed');
});
test('write and read a private file', function () {
    $path = sys_get_temp_dir().'/example.csv';
    $stream = fopen($path,'w');
    fwrite($stream,'one,two');
    fclose($stream);
    expect(file_get_contents($path))->toBe('one,two');
    expect(unlink($path))->toBeTrue();
    file_put_contents($path,'again');
    expect(array_map('unlink',[$path]))->toBe([true]);
    file_put_contents(sys_get_temp_dir().'/leftover.txt','cleanup');
});
PHP
php migration/unit.php "$dest/private-stream.php" "$dest/private-stream"
rustc --edition 2021 --test -D warnings "$dest/private-stream/tests.rs" -o "$dest/private-stream/run"
TMPDIR="$dest/tmp" "$dest/private-stream/run"
test -z "$(find "$dest/tmp" -mindepth 1 -print)"

cat > "$dest/loops.php" <<'PHP'
<?php
test('comparison assignment is available on both paths',function(){
    $rows=['one'];
    if (($first=array_shift($rows))!==null) {
        expect($first)->toBe('one');
    }
    if (($next=array_shift($rows))===null) {
        expect($next)->toBeNull();
    }
    expect($first)->toBe('one')->and($next)->toBeNull();
});
test('nested break publishes writes',function(){
    $found=false;
    for ($i=0;$i<5;$i++) {
        if ($i>0) {
            $value=$i*2;
            if ($value===4) {
                $found=true;
                break;
            }
        }
    }
    expect($found)->toBeTrue()->and($i)->toBe(2);
});
test('increment inside a lazy condition',function(){
    $guard=0;
    $left=3;
    while ($left>0 && $guard++<10) {
        $left--;
    }
    expect($guard)->toBe(3);
});
test('array union keeps the left value',function(){
    $left=['a'=>1,'b'=>null];
    $union=$left+['b'=>2,'c'=>3];
    expect($union)->toBe(['a'=>1,'b'=>null,'c'=>3]);
});
test('functions that write their first argument keep it across iterations',function(){
    $batches=[[1,2],[],[3]];
    $items=[];
    foreach ($batches as $batch) {
        array_push($items,...$batch);
    }
    expect($items)->toBe([1,2,3]);
    $queue=['a','b','c'];
    $seen=[];
    foreach ([1,2] as $turn) {
        $seen[]=array_shift($queue);
    }
    expect($seen)->toBe(['a','b'])->and($queue)->toBe(['c']);
});
test('last reference stays attached to an object',function(){
    $box=(object)['letters'=>['a','b']];
    foreach ($box->letters as &$letter) {}
    $letter='c';
    unset($letter);
    expect($box->letters)->toBe(['a','c']);
});
function doubledRow(int $n): array { return ['n'=>$n,'twice'=>App\Processor::twice($n)]; }
test('closures and helpers without checks run in PHP',function(){
    $offset=10;
    $rows=array_map(fn(int $n): array=>doubledRow($n+$offset),[1,2]);
    $offset=20;
    expect($rows)->toBe([['n'=>11,'twice'=>22],['n'=>12,'twice'=>24]]);
    $seen=[];
    App\Processor::apply([1,2],function(int $n) use (&$seen): int {
        expect($n)->toBeGreaterThan(0);
        $seen[]=$n;
        return $n;
    });
    expect($seen)->toBe([1,2]);
});
test('joined calls keep the order of their operands',function(){
    $processor=new App\Processor;
    $before=App\Processor::once();
    $pair=[App\Processor::once(),$processor->next(App\Processor::once())->values()['id'],App\Processor::once()];
    expect($pair)->toBe([$before+1,7,$before+3]);
});
test('a bound closure reaches protected members',function(){
    $vault=new App\Vault;
    $extra=2;
    $value=(fn()=>$this->secret($extra))->call($vault);
    expect($value)->toBe(42);
});
test('memory measured around a step stays in PHP',function(){
    foreach (['small'=>10,'large'=>2000] as $shape=>$size) {
        $before=memory_get_usage();
        $kept=array_fill(0,$size,'value');
        $retained=memory_get_usage()-$before;
        expect($retained)->toBeGreaterThan($size*8,$shape);
        unset($kept);
    }
});
test('a loop with value checks runs in PHP and counts them',function(){
    $seen=0;
    foreach ([1,2,3] as $n) {
        $twice=App\Processor::twice($n);
        $label=str_repeat('x',$n);
        if ($n>1) {
            expect($twice)->toBe($n*2,json_encode(['n'=>$n]))
                ->and(strlen($label))->toBeGreaterThan(1);
        }
        expect([$n,$twice])->toContain($n*2)->toHaveCount(2)
            ->and(['a'=>['b'=>$n]])->toHaveKey('a.b')->not->toHaveKey('a.c')
            ->and(new ArrayIterator([$n,'x']))->toContain('x')->not->toContain('y')
            ->and($label)->not->toBeEmpty()->toStartWith('x');
        $seen++;
    }
    expect($seen)->toBe(3);
});
test('a loop without checks runs in PHP and keeps its writes',function(){
    $rows=[];
    $total=0;
    $untouched='same';
    for ($i=0;$i<3;$i++) {
        $rows[$i]['twice']=array_map(fn($n)=>App\Processor::twice($n)+$total-$total,[$i])[0]+intval('0')*abs(0);
        $total+=$i;
    }
    expect($rows)->toBe([['twice'=>0],['twice'=>2],['twice'=>4]])
        ->and($total)->toBe(3)
        ->and($untouched)->toBe('same');
});
test('reads of a local array follow PHP keys',function(){
    $data=['7'=>'seven','a'=>['b'=>null,'c'=>3],'x'=>null];
    $key='7';
    $found=[];
    foreach (['7','a','x','y'] as $name) {
        $found[]=isset($data[$name]);
    }
    expect($found)->toBe([true,true,false,false])
        ->and($data[$key])->toBe('seven')
        ->and($data['a']['b'] ?? 'default')->toBe('default')
        ->and($data['a']['c'] ?? 'default')->toBe(3)
        ->and($data['y']['z'] ?? 'default')->toBe('default')
        ->and(count($data))->toBe(3);
});
PHP
php migration/unit.php "$dest/loops.php" "$dest/loops" || { cat "$dest/loops/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/loops/tests.rs" -o "$dest/loops/run"
grep -q "function native_doubledRow_" "$dest/loops/bindings.php" || grep -q "function native_doubledRow_" "$dest/loops/strict.php"
grep -q 'for (\$i = 0; \$i < 3; \$i++)' "$dest/loops/bindings.php" "$dest/loops/strict.php"
UNIT_BOOTSTRAP="$dest/service.php" "$dest/loops/run"
grep -q 'native_check($__checks, .toContain.' "$dest/loops/bindings.php" "$dest/loops/strict.php"
cat > "$dest/checkfail.php" <<'PHP'
<?php
test('a failing check inside a PHP loop fails the test with its line',function(){
    foreach ([1,2,3] as $n) {
        $twice=App\Processor::twice($n);
        $label=str_repeat('x',$n);
        expect($twice)->toBe(2,'only one');
    }
});
PHP
php migration/unit.php "$dest/checkfail.php" "$dest/checkfail" || { cat "$dest/checkfail/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/checkfail/tests.rs" -o "$dest/checkfail/run"
grep -q 'native_check(' "$dest/checkfail/bindings.php" "$dest/checkfail/strict.php"
if UNIT_BOOTSTRAP="$dest/service.php" "$dest/checkfail/run" > "$dest/checkfail.out" 2>&1; then
    echo "a failing native check passed"; exit 1
fi
grep -q 'toBe at PHP line 6 - only one' "$dest/checkfail.out"
cat > "$dest/lowered.php" <<'PHP'
<?php
declare(strict_types=1);
function widthValue(?string $width): float
{
    return (float) rtrim((string) $width, '%');
}
function widthSum(array $widths): float
{
    return array_sum(array_map('widthValue', array_filter($widths, fn ($width) => $width !== null)));
}
function namedPaths(): array
{
    $folders = ['a', 'c'];
    $found = [];
    // scandir() keeps the outer loop in Rust, so only the inner one can run in PHP.
    foreach ([scandir(__DIR__) ? "x '../a/b' '/c/d' 'e'" : ''] as $source) {
        preg_match_all("~'([^'\\n]+)'~", $source, $literals);
        foreach ($literals[1] as $literal) {
            $named = (string) preg_replace('~^(?:/?\.\./)*/?~', '', $literal);
            $parts = array_values(array_filter(explode('/', $named), fn (string $part): bool => $part !== ''));
            if (count($parts) >= 2 && in_array($parts[0], $folders, true)) {
                $found[] = $named;
            }
        }
    }
    return $found;
}
test('a helper named in a string keeps its callable',function(){
    expect(widthSum(['45%','20.5%',null,'34.5%']))->toBe(100.0);
});
test('a projected capture keeps its replacement',function(){
    expect(namedPaths())->toBe(['a/b','c/d']);
});
PHP
php migration/unit.php "$dest/lowered.php" "$dest/lowered" || { cat "$dest/lowered/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/lowered/tests.rs" -o "$dest/lowered/run"
UNIT_BOOTSTRAP="$dest/service.php" "$dest/lowered/run"
! grep -q "array_map('widthValue'" "$dest/lowered/strict.php"
cat > "$dest/plain-context.php" <<'PHP'
<?php
// Laravel turns warnings into exceptions. A plain object is a valid test context.
set_error_handler(static function (int $level, string $message): never { throw new ErrorException($message, 0, $level); });
return new stdClass;
PHP
cat > "$dest/bound.php" <<'PHP'
<?php
beforeEach(function () {
    $this->limit = 2;
    $this->failures = function (array $values): array {
        $failures = [];
        foreach ($values as $value) {
            if ($value > $this->limit) $failures[] = "$value is over $this->limit";
        }
        return $failures;
    };
});
test('a closure reading the context runs against a plain object',function(){
    expect(($this->failures)([1,2,3]))->toBe(['3 is over 2']);
});
PHP
php migration/unit.php "$dest/bound.php" "$dest/bound" || { cat "$dest/bound/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/bound/tests.rs" -o "$dest/bound/run"
grep -q 'bindContext(' "$dest/bound/bindings.php"
UNIT_BOOTSTRAP="$dest/plain-context.php" "$dest/bound/run"
php migration/unit.php "$dest/sample/tests/Unit/LedgerTest.php" "$dest/ledger" || { cat "$dest/ledger/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/ledger/tests.rs" -o "$dest/ledger/run"
UNIT_BOOTSTRAP="$dest/ledger.php" "$dest/ledger/run"
# PHP leaves in the counter the value that ended the loop.
cat > "$dest/counter.php" <<'PHP'
<?php
function runSteps(array $steps,int $limit): array {
    for ($run=0; $run<$limit; $run++) {
        $next=$steps[$run] ?? null;
        if ($next===null) return ['run'=>$run,'failure'=>null];
        expect($next)->toBeCallable();
        try {
            $next();
        } catch (Throwable $failure) {
            return ['run'=>$run+1,'failure'=>$failure->getMessage()];
        }
    }
    return ['run'=>$run,'failure'=>null];
}
function lastStep(int $limit): int {
    for ($run=1; $run<=$limit; $run++) expect($run)->toBeLessThan(5);
    return $run;
}
test('the counter outlives its loop',function(){
    $ok=fn()=>1;
    expect(runSteps([$ok],3))->toBe(['run'=>1,'failure'=>null]);
    expect(runSteps([$ok,fn()=>throw new RuntimeException('no')],3))->toBe(['run'=>2,'failure'=>'no']);
    expect(runSteps([$ok,$ok],2))->toBe(['run'=>2,'failure'=>null]);
    expect(runSteps([],0))->toBe(['run'=>0,'failure'=>null]);
    expect(lastStep(3))->toBe(4)->and(lastStep(0))->toBe(1);
    for ($i=0; $i<2; $i++) expect($i)->toBeLessThan(2);
    expect($i)->toBe(2);
});
PHP
php migration/unit.php "$dest/counter.php" "$dest/counter" || { cat "$dest/counter/report.json"; exit 1; }
grep -q 'max(0i64)' "$dest/counter/tests.rs"
rustc --edition 2021 --test -D warnings "$dest/counter/tests.rs" -o "$dest/counter/run"
UNIT_BOOTSTRAP="$dest/plain-context.php" "$dest/counter/run"
