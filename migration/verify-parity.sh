#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d "$PWD/baseline/UnitParityXXXXXX")
trap 'rm -rf -- "$dest"' EXIT
suite=$(basename "$dest")
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use PHPUnit\Framework\Assert as Verify;
function checkInvalidDocument(string $payload): void {
    try {
        json_decode($payload,true,512,JSON_THROW_ON_ERROR);
    } catch (JsonException $error) {
        Verify::assertCount(1,[$error]);
        Verify::assertSame(4,$error->getCode());
        return;
    }
    Verify::fail('expected malformed input');
}
test('helper validates a caught error before returning',function(){
    checkInvalidDocument('{');
});
test('nested sequence and conditional scopes',function(){
    expect([[1,2],[3,4]])->sequence(fn($row) => $row->when(true,
        fn($selected) => $selected->sequence(fn($cell) => $cell->toBeInt())));
});
test('inner bindings hide outer names',function(){
    expect([2,4])->when(true,fn($item) => $item->sequence(
        fn($item) => $item->toBe(2),fn($item) => $item->toBe(4)));
});
test('inner closure captures outer expectation',function(){
    expect(7)->when(true,fn($outer) => $outer->unless(false,
        function($inner) use ($outer) { $inner->toBe($outer->value); }));
});
test('shared values survive a sequence',function(){
    $total = 0;
    expect([1,2,3])->sequence(function($item) use (&$total){
        $total += $item->value;
        $item->toBeInt();
    });
    expect($total)->toBe(6);
});
test('shared values and snapshots differ',function(){
    $count = 0;
    expect([1,0,2,0])->sequence(
        function($entry) use (&$count) { ++$count; $entry->toBe($count); },
        fn($entry) => $entry->toBe($count)
    );
    expect($count)->toBe(2);
});
test('nested shared capture and skipped branch',function(){
    $seen = 0;
    expect(4)->when(true,function($outer) use (&$seen){
        $outer->match(1,[1=>function($inner) use (&$seen){
            $seen = $inner->value;
            $inner->toBe(4);
        }]);
    })->unless(true,function($x) use (&$seen){ ++$seen; $x->toBe(0); });
    expect($seen)->toBe(4);
});
test('negated sequence short circuits',function(){
    $seen = 0;
    expect([1,2,3])->not->sequence(function($entry) use (&$seen){
        ++$seen;
        $entry->toBe(1);
    })->toHaveCount(3);
    expect($seen)->toBe(2);
    expect([1,3])->not->sequence(1,2);
});
test('negated conditionals handle only failed assertions',function(){
    expect(5)->not->when(true,fn($v) => $v->toBeInt()->toBe(6))
        ->not->unless(false,fn($v) => $v->not->toBe(5))->toBe(5);
});
test('negated match arms',function(){
    expect('x')->not->match(1,[1=>'y'])->not->match(2,[2=>fn($v) => $v->toBeInt()]);
    expect(1)->not->match(8,[3=>1])->toBe(1);
});
test('sequence repeats mixed callbacks and values',function(){
    $threshold = 1;
    expect([1,'2',3,2])->sequence(fn($n) => $n->toBeGreaterThanOrEqual($threshold),2)->toHaveCount(4);
});
test('sequence preserves keys and values',function(){
    expect(['x'=>7,'y'=>8])->sequence(
        function (\Pest\Expectation $entry, $key): void {
            $key->toBe('x');
            $entry->toBe(7);
        },
        fn($entry,$key) => $entry->toBe(8)->and($key->value)->toBe('y'),
    );
});
test('sequence iterates traversable',function(){
    expect(new ArrayIterator([1,2,1]))->sequence(1,2);
});
test('conditional callbacks retain their subject',function(){
    $value = 7;
    expect(7)->when(true, function ($item) use ($value): void {
        $item->toBe($value)->toBeInt();
    })->unless(true, fn($item) => $item->toBe(9))->toBe(7);
});
test('lazy conditions skip unselected assertions',function(){
    $enabled = false;
    expect('word')->when(fn() => $enabled, fn($item) => $item->toBe(1))
        ->unless(fn() => $enabled, fn($item) => $item->toBeString())->toBe('word');
});
test('match dispatches callback and scalar arms',function(){
    expect(2)->match(fn() => '2',[1=>0,2=>fn($v) => $v->toBeInt()])->toBe(2);
    expect('3')->match('selected',['other'=>false,'selected'=>3]);
});
test('match visits loosely equal callback keys',function(){
    expect(7)->match(1,['01'=>fn($v) => $v->toBeInt(),1=>fn($v) => $v->toBe(7)]);
});
test('recursive key formats',function(){
    expect(['root_key'=>[['inner_key'=>1]]])->toHaveSnakeCaseKeys();
    expect(['outer-key'=>['inner-key'=>2]])->toHaveKebabCaseKeys();
    expect(['outerKey'=>['innerKey'=>3]])->toHaveCamelCaseKeys();
    expect(['OuterKey'=>['InnerKey'=>4]])->toHaveStudlyCaseKeys();
    expect(['outer_key'=>['innerKey'=>5]])->not->toHaveSnakeCaseKeys();
});
test('JSON conversion resets subject',function(){
    expect('{"outer":{"name":"two"},"size":2}')->json()->outer->name->toBe('two')->size->toBe(2);
    expect('null')->json()->toBeNull();
});
test('letter and number formats',function(){
    expect('ABC')->toBeUppercase()->toBeAlpha()->toBeAlphaNumeric();
    expect('a')->toBeLowercase()->not->toBeCamelCase();
    expect(120)->toBeDigits();
    expect('0aF')->toBeHexadecimal()->not->toBeDigits();
    expect('mañana_é')->toBeSnakeCase();
    expect('café-noir')->toBeKebabCase();
    expect('redSky')->toBeCamelCase();
    expect('RedSky')->toBeStudlyCase();
});
test('network and identifier formats',function(){
    expect('user@example.org')->toBeEmail();
    expect('https://example.org/a')->toBeUrl();
    expect('::1')->toBeIpAddress();
    expect('00:11:22:33:44:55')->toBeMacAddress();
    expect('localhost')->toBeHostname()->not->toBeDomain();
    expect('example.org')->toBeDomain();
    expect('dGVzdA==')->toBeBase64();
    expect('dGVzdA')->not->toBeBase64();
    expect('This can be slugged!')->toBeSlug();
    expect('01ARZ3NDEKTSV4RRFFQ69G5FAV')->toBeUlid();
    expect('00000000-0000-0000-0000-000000000000')->toBeUuid();
});
test('inclusive numeric intervals',function(){
    expect(5)->toBeBetween(5,6)->toBeBetween(4,5);
    expect(3)->not->toBeBetween(4,5);
    expect(6)->not->toBeBetween(4,5);
    expect(sqrt(-1))->toBeNan();
    expect(pow(10,400))->toBeInfinite();
});
test('length and list constraints',function(){
    expect('ñé')->toHaveLength(2);
    expect([1,2])->toHaveLength(2)->toHaveSameSize(['a','b'])->toBeList();
    expect(['x'=>1])->not->toBeList();
    expect(['1','2'])->toContainEqual(1,2)->not->toContainEqual(1,3);
    expect([new stdClass()])->toContainOnlyInstancesOf(stdClass::class);
});
test('object properties and subsets',function(){
    $item = (object)['size'=>2,'color'=>null];
    expect($item)->toHaveProperty('color',null)->toHaveProperty('size')
        ->toHaveProperties(['color','size'=>'2'])->toMatchObject(['size'=>2]);
    expect($item)->not->toHaveProperty('missing')->not->toHaveProperty('size',4);
});
test('callable JSON and resource types',function(){
    expect('strlen')->toBeCallable();
    expect('{"a":1}')->toBeJson();
    expect('{')->not->toBeJson();
    expect(1)->not->toBeResource();
    $stream = fopen('php://memory','w+');
    expect($stream)->toBeResource();
    fclose($stream);
    expect(2)->toMatchConstraint(new \PHPUnit\Framework\Constraint\IsIdentical(2));
});
dataset('quantities', ['one'=>[1],'two'=>[2]]);
test('resolve provider type from data',function() {
    $types = ['collection'=>ArrayObject::class,'contract'=>Countable::class];
    $object = new ArrayObject();
    $class = $types['collection'];
    $same = expect($object)->toBeInstanceOf($class)->value;
    expect($same)->toBe($object)->toBeInstanceOf($types['contract'],'contract');
    expect($object)->toBeInstanceOf($same::class)->not->toBeInstanceOf(stdClass::class);
});
test('runtime membership stays strict',function() {
    $values = [1,2,3];
    expect(2)->toBeIn($values,'member')->not->toBeIn(array_slice($values,2));
    expect('2')->not->toBeIn($values);
    expect(3)->toBeIn(new ArrayIterator($values));
});
test('local paths and missing entries',function() {
    $path = tempnam(sys_get_temp_dir(),'probe');
    expect($path)->toBeFile()->toBeReadableFile('source')->toBeWritableFile()->not->toBeDirectory();
    expect(dirname($path))->toBeDirectory()->toBeReadableDirectory()->toBeWritableDirectory();
    expect(unlink($path))->toBeTrue();
    expect($path)->not->toBeFile()->not->toBeReadableFile();
});
function parityTransforms(): array {
    return [
        'double'=>[3,fn(int $n): int => $n * 2,fn(int $n): int => $n - 1,5],
        'increment'=>[1,fn(int $n): int => $n + 1,fn(int $n): int => $n * 3,6],
    ];
}
function parityWords(): array {
    return ['first'=>['ab','AB'],'second'=>['cd','CD']];
}
test('local callable rows',function(int $initial, Closure $first, Closure $next, int $expected) {
    expect($next($first($initial)))->toBe($expected);
})->with(fn (): array => parityTransforms());
test('direct table',function(string $word,string $upper) {
    expect(strtoupper($word))->toBe($upper);
})->with(parityWords());
dataset('provided words',parityWords());
test('registered table',function(string $word,string $upper) {
    expect(strtolower($upper))->toBe($word);
})->with('provided words');
test('typed lazy product',function(string $word,string $upper,int $n) {
    expect(strtoupper($word))->toBe($upper);
    expect($n)->toBeGreaterThan(0);
})->with(function (): array { return parityWords(); })->with('quantities');
test('PHPUnit pattern checks',function () {
    $label = 'wait 15 minutes';
    $this->assertMatchesRegularExpression('/wait ([1-9]\d*) minutes/', $label, "invalid delay: {$label}");
    test()->assertDoesNotMatchRegularExpression('/^stop/', $label);
});
test('numeric types and numeric strings',function () {
    expect(1.25)->toBeFloat()->toBeNumeric()->toBeScalar();
    expect(1)->toBeNumeric()->not->toBeFloat();
    expect(" \t+.25e-2\n")->toBeNumeric()->toBeString();
    expect('NaN')->not->toBeNumeric();
    expect('1_000')->not->toBeNumeric();
    expect(false)->toBeScalar()->not->toBeNumeric();
});
test('PHP truth values',function () {
    expect('0')->toBeFalsy()->not->toBeFalse();
    expect('00')->toBeTruthy()->not->toBeTrue();
    expect([])->toBeFalsy()->toBeIterable()->not->toBeObject();
    expect(null)->toBeFalsy()->not->toBeScalar();
});
test('object and iterable handles',function () {
    expect(new stdClass())->toBeObject('object expected')->not->toBeIterable();
    expect([1])->toBeIterable()->not->toBeScalar();
});
test('combines rows',function (int $quantity,string $colour) {
    expect($quantity)->toBeGreaterThan(0);
    expect($colour)->toBeString();
})->with('quantities')->with(['red','blue']);
test('bound value',function (int $value) {
    expect($value)->toBe(5);
})->with(['sum'=>[fn(): int => 2+3]]);
test('closure stays callable',function (Closure $read) {
    expect($read())->toBe('item');
})->with(['read'=>[fn(): string => 'item']]);
test('checks every item',function () {
    expect(['a'=>1,'b'=>2])->each->toBeInt();
    expect([1,2,3])->each->not->toBe(0);
});
test('retains the asserted instance',function () {
    $source = new stdClass();
    $item = expect($source)->toBeInstanceOf(stdClass::class)->value;
    expect($item)->toBe($source);
});
test('paths restart at the original subject',function () {
    $data = ['record'=>(object)['key'=>'AB-123'], 'active'=>true];
    expect($data)->record->key->toMatch('/^AB-[0-9]+$/')
        ->active->toBeTrue()->absent->toBeNull();
    expect((object)['status'=>'ready'])->status->not->toMatch('/^closed$/');
});
test('evaluates a property subject once',function () {
    $calls = 0;
    $read = function () use (&$calls) {
        $calls++;
        return ['number'=>4,'label'=>'four'];
    };
    expect($read())->number->toBe(4)->label->toBe('four');
    expect($calls)->toBe(1);
});
function collectLabels(string $head, string ...$labels): array {
    return [$head,$labels];
}
function forwardLabels(string ...$labels): array {
    return collectLabels('head', ...($labels ?: ['fallback']));
}
test('forwards a variadic tail into a helper',function () {
    expect(forwardLabels())->toBe(['head',['fallback']]);
    expect(forwardLabels('one',last:'two'))->toBe(['head',[0=>'one','last'=>'two']]);
});
test('keeps captures across branches and sorts local arrays',function () {
    $values = [];
    if (preg_match('/id=(\d+)/','id=15',$match)) {
        $values[] = $match[1];
    }
    $count = preg_match_all('/[0-9]+/','32 and 8',$all);
    expect($count)->toBe(2);
    $items = array_merge($values,$all[0]);
    sort($items,SORT_NUMERIC);
    expect($items)->toBe(['8','15','32']);
    expect(isset($all[0][1]))->toBeTrue();
    expect(isset($all[2][4]))->toBeFalse();
    preg_match('/missing/','id=15',$match);
    expect($match)->toBe([]);
});
test('reads nested fields and foreign class names',function () {
    $object = (object)['items'=>['key'=>null]];
    expect(isset($object->items['key']))->toBeFalse();
    expect(External\Record::class)->toBe('External\\Record');
});
test('temporary files preserve bytes and unlink results',function () {
    $base = tempnam(sys_get_temp_dir(),'report');
    $path = $base.'.csv';
    expect(file_put_contents($path,"a\0b"))->toBe(3);
    expect(file_get_contents($path))->toBe("a\0b");
    expect(unlink($path))->toBeTrue();
    @unlink($base);
});
describe('computed fixtures',function () {
    $previous = 9 - 1;
    test('captures an expression', function () use ($previous) {
        expect($previous)->toBe(8);
        expect(bin2hex("a\u{202e}b"))->toBe('61e280ae62');
    });
});
test('keeps named callbacks', function (Closure $transform, string $input) {
    expect($transform($input))->toBe('AAA');
})->with([
    'arrow'=>[fn(string $s): string => strtoupper($s), str_repeat('a',3)],
    'closure'=>[function (string $s): string { return strtoupper($s); }, 'a'.'aa'],
]);
test('updates the limit and runs the step after continue',function () {
    $limit = (object)['size'=>5];
    $seen = [];
    for ($i=0; $i<$limit->size; $i++) {
        if ($i===1) continue;
        $seen[] = $i;
        $limit->size--;
    }
    expect($seen)->toBe([0,2]);
    expect($i)->toBe(3);
});
test('steps a calendar object',function () {
    $dates = [];
    for ($d=new DateTime('2025-02-27'); $d->format('m')==='02'; $d->modify('+1 day')) {
        $dates[] = $d->format('d');
    }
    expect($dates)->toBe(['27','28']);
});
test('calls a closure from a double',function () {
    $double = new class(fn(int $n): int => $n + 1) {
        public function __construct(private Closure $map) {}
        public function read(int $n): int { return ($this->map)($n); }
    };
    expect($double->read(6))->toBe(7);
});
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out" || { cat "$dest/out/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
export UNIT_BOOTSTRAP="$PWD/baseline/vendor/autoload.php" UNIT_REPORT_CHECKS=1
"$dest/out/run" --test-threads=1 --nocapture 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
(
    cd baseline
    php "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/ExampleTest.php" --colors=never --no-coverage --log-junit "$dest/original.xml"
)
cat > "$dest/compare.php" <<'PHP'
<?php
$dir = $argv[1];
$report = json_decode(file_get_contents("$dir/out/report.json"),true,flags:JSON_THROW_ON_ERROR);
preg_match_all('/(case_[0-9_]+): ([0-9]+) checks/',file_get_contents("$dir/checks"),$matches);
$counts = array_combine($matches[1],$matches[2]);
$actual = $original = [];
foreach ($report['cases'] as $case) $actual[] = [$case['name'],(int)$counts[$case['rust']]];
foreach (simplexml_load_file("$dir/original.xml")->xpath('//testcase') as $case) {
    if ($case->children()->count()) throw new RuntimeException('Unexpected non-passing case');
    $original[] = [(string)$case['name'],(int)$case['assertions']];
}
if (count($actual)!==62 || $original!==$actual) {
    echo json_encode(compact('original','actual'),JSON_PRETTY_PRINT),"\n";
    exit(1);
}
echo "Verified 62 Pest and Rust cases with matching names and assertion counts\n";
PHP
php "$dest/compare.php" "$dest"
cat > "$dest/Negative.php" <<'PHP'
<?php
test('wrong nested callback',function(){ expect([1])->when(true,fn($v) => $v->sequence(fn($x) => $x->toBe(3))); });
test('successful sequence cannot be negated',function(){ expect([1,2])->not->sequence(1,2); });
test('short sequence is an error under negation',function(){ expect([1])->not->sequence(1,2); });
test('skipped conditional cannot be negated',function(){ expect(2)->toBeInt()->not->when(false,fn($v) => $v->toBe(1)); });
test('successful unless cannot be negated',function(){ expect(2)->not->unless(false,fn($v) => $v->toBe(2)); });
test('matched callback cannot be negated',function(){ expect(1)->not->match(2,[2=>fn($v) => $v->toBe(1)]); });
test('nested exception must propagate',function(){ expect(1)->not->when(true,fn($v) => $v->toBe(json_decode('{',true,512,JSON_THROW_ON_ERROR))); });
test('short sequence',function(){ expect([1])->sequence(1,2); });
test('sequence cycle mismatch',function(){ expect([1,2,3])->sequence(1,2); });
test('sequence wrong key',function(){ expect([1])->sequence(fn($v,$key) => $key->toBe(1)); });
test('bad when',function(){ expect(false)->when(true,fn($v) => $v->toBeTrue()); });
test('bad unless',function(){ expect(false)->unless(false,fn($v) => $v->toBeTrue()); });
test('unhandled option',function(){ expect(3)->match('none',['other'=>3]); });
test('wrong scalar match',function(){ expect(3)->match(1,[1=>4]); });
test('wrong callback match',function(){ expect(3)->match(1,[1=>fn($v) => $v->toBe(4)]); });
test('nested invalid key',function(){ expect(['outer'=>[['badKey'=>1]]])->toHaveSnakeCaseKeys(); });
test('invalid JSON syntax',function(){ expect('{')->json()->toBeNull(); });
test('invalid JSON type',function(){ expect(2)->json()->toBe(2); });
test('invalid format type',function(){ expect(123)->not->toBeUuid(); });
test('wrong domain',function(){ expect('local')->toBeDomain('domain required'); });
test('negated valid JSON',function(){ expect('[]')->not->toBeJson(); });
test('missing property',function(){ expect(new stdClass())->toHaveProperty('x'); });
test('wrong range',function(){ expect(4)->toBeBetween(1,3); });
test('negated invalid length',function(){ expect(42)->not->toHaveLength(1); });
test('malformed number',function () { expect('1e+')->toBeNumeric('invalid exponent'); });
test('dynamic mismatch',function () {
    $type = Countable::class;
    expect(new stdClass())->toBeInstanceOf($type,'wrong runtime type');
});
test('unknown negated type',function () {
    $type = 'MissingExampleClass';
    expect(new stdClass())->not->toBeInstanceOf($type);
});
test('invalid choices',function () { expect('z')->not->toBeIn('abc'); });
test('missing member',function () { expect(7)->toBeIn(array_values([1,2]),'missing member'); });
test('invalid path',function () { expect(null)->not->toBeDirectory(); });
test('directory mismatch',function () { expect(__FILE__)->toBeDirectory('file is not directory'); });
test('pattern mismatch',function () { $this->assertMatchesRegularExpression('/^abc$/','xyz','unexpected label'); });
test('forbidden match',function () { test()->assertDoesNotMatchRegularExpression('/foo/','foo','forbidden label'); });
test('numeric zero',function () { expect('0')->toBeTruthy(); });
test('negated object',function () { expect(new stdClass())->not->toBeObject(); });
test('later item fails',function () { expect([1,2,3])->each->not->toBe(3); });
test('wrong sibling',function () {
    expect(['child'=>['key'=>1],'key'=>2])->child->key->toBe(1)->key->toBe(1);
});
test('invalid input cannot pass a negated pattern',function () {
    expect(7)->not->toMatch('/x/');
});
test('wrong type',function () {
    $item = expect(new stdClass())->toBeInstanceOf(DateTime::class)->value;
    expect($item)->not->toBeNull();
});
PHP
php migration/unit.php "$dest/Negative.php" "$dest/negative" || { cat "$dest/negative/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/negative/tests.rs" -o "$dest/negative/bad"
if "$dest/negative/bad" >"$dest/errors" 2>&1; then exit 1; fi
trap 'cat "$dest/errors" >&2' ERR
grep -q '0 passed; 39 failed' "$dest/errors"
for detail in 'wrong runtime type' 'Expected a known class or interface' 'expected iterable for toBeIn' 'missing member' 'Expected a local path string' 'file is not directory'; do
    grep -q "$detail" "$dest/errors"
done
grep -q 'unexpected label' "$dest/errors"
grep -q 'forbidden label' "$dest/errors"
grep -q 'invalid exponent' "$dest/errors"
trap - ERR
