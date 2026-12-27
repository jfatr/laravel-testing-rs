#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
const SAMPLE_ITEMS = ['first'=>'x','second'=>'y'];
test('map constant',function(string $key,string $value) {
    expect(SAMPLE_ITEMS[$key])->toBe($value);
})->with(fn()=>array_map(fn(string $key,string $value):array=>[$key,$value],array_keys(SAMPLE_ITEMS),SAMPLE_ITEMS));
function sampleRows(): array { return ['normal'=>['aa']]; }
test('numeric label and spread',function(string $word) {
    expect($word)->toHaveLength(2);
})->with([...sampleRows(),'429'=>['bb']]);
test('named generator',function(string $word) {
    expect($word)->toHaveLength(2);
})->with(function(){
    yield 'one'=>['ab'];
    yield 'two'=>['cd'];
});
test('finite repeated strings',function(string $value) {
    expect($value)->toHaveLength(50);
})->with([str_repeat('ab',25)]);
test('indexed literal',function(array $arg) {
    expect($arg)->toBe(['x'=>2]);
})->with(['first'=>[[['x'=>2]][0]]]);
test('map rows',function(string $key,array $fields) {
    expect($fields[$key])->toBe('xx');
})->with([
    ...collect(['title'=>1,'body'=>1])->mapWithKeys(fn(int $limit,string $field):array=>[
        "long {$field}"=>[$field,['title'=>'old',$field=>str_repeat('x',$limit+1)]],
    ])->all(),
]);
test('range rows',function(array $rows) {
    expect($rows)->toBe(['name'=>'base','r1'=>true,'r2'=>true]);
})->with(['reviewers'=>[['name'=>'base',...array_fill_keys(array_map(fn(int $n):string=>"r{$n}",range(1,2)),true)]]]);
test('spread inside a named input',function(array $items) {
    expect($items)->toBe(['x','x','y']);
})->with(['row'=>[[...array_fill(0,2,'x'),'y']]]);
test('static counter',function() {
    $counter = function(): int { static $i=10; return $i++; };
    expect($counter())->toBe(10)->and($counter())->toBe(11);
});
test('bound parameter',function(callable $fn,int $n) {
    expect($fn($n))->toBe(6);
})->with(['two'=>[fn(int $x):int=>$x*2,3]]);
test('resolve a closure',function(string $x) {
    expect($x)->toBe('yes');
})->with(['ok'=>[function():string { return 'yes'; }]]);
test('reuse a wider named dataset',function(string $key) {
    expect($key)->toBe('visible');
})->with(['sample'=>['visible',null,fn(string $s)=>$s]]);
test('indexed isset',function() {
    $values = [42=>'yes'];
    $captures = ['match','42'];
    expect(isset($values[(int)$captures[1]]))->toBeTrue();
    $offset = 41;
    $kind = (object)['value'=>42];
    expect(isset($values[$offset + 1]))->toBeTrue();
    expect(isset($values[$kind->value]))->toBeTrue();
});
PHP
echo '<?php return new stdClass();' > "$dest/boot.php"
php migration/unit.php "$dest/ExampleTest.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/out/run" | tee "$dest/results"
grep -q '17 passed; 0 failed' "$dest/results"
cat > "$dest/UnsupportedTest.php" <<'PHP'
<?php
test('never run callback at discovery',function(string $name) {
    expect($name)->toBe('x');
})->with(['row'=>[array_map(fn(int $n)=>file_put_contents('marker','ran'),range(1,2))]]);
PHP
status=0
(cd "$dest"; php "$OLDPWD/migration/unit.php" UnsupportedTest.php unsupported) || status=$?
test "$status" = 2
test ! -e "$dest/marker"
cat > "$dest/GroupsTest.php" <<'PHP'
<?php
$rows = ['first'=>['a',1],'second'=>['b',2]];
foreach ($rows as $name=>[$key,$n]) {
    describe("resource {$name}",function() use ($key,$n){
        test('tuple',function() use ($key,$n){
            expect(['a'=>1,'b'=>2])->toHaveKeys(['a','b'],"missing {$key}");
            expect(['a'=>1,'b'=>2][$key])->toBe($n);
        });
    });
}
test('default',function(string $key,int $n = 2){
    expect(strlen($key))->toBe($n);
})->with(['default'=>['bb'],'explicit'=>['a',1]]);
test('local slice',function(){
    $file = tempnam(sys_get_temp_dir(),'read');
    file_put_contents($file,'abcd');
    expect(md5_file($file))->toBe(md5('abcd'));
    expect(file_get_contents($file,length:2))->toBe('ab');
    expect(file_get_contents($file,false,null,1,2))->toBe('bc');
});
PHP
php migration/unit.php "$dest/GroupsTest.php" "$dest/groups" || { cat "$dest/groups/report.json"; exit 1; }
grep -q 'resource first' "$dest/groups/report.json"
grep -q 'resource second' "$dest/groups/report.json"
rustc --edition 2021 --test -Dwarnings "$dest/groups/tests.rs" -o "$dest/groups/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/groups/run" | tee "$dest/groups.log"
grep -q '5 passed; 0 failed' "$dest/groups.log"
cat > "$dest/enum-boot.php" <<'PHP'
<?php
namespace App;
enum Mode: string {
    case On='on';
    public static function values(): array { return ['on']; }
    public static function default(): self { return self::On; }
}
return new class {
    public function jsonApi(): self { return $this; }
    public function withData(array $data): self { return $this; }
    public function patch(string $url): string { return $url; }
    public function patchJson(string $url,array $data): array { return $data; }
};
PHP
cat > "$dest/EnumTest.php" <<'PHP'
<?php
use App\Mode;
function classNames(): array { return [Mode::class]; }
dataset('catalogue',function(){
    foreach (classNames() as $enum) {
        yield class_basename($enum) => [$enum];
    }
});
test('catalogue',function(string $enum){
    expect($enum::values())->toBe(['on']);
    expect(['mode'=>Mode::On,'ok'=>true])->mode->value->toBe('on')->ok->toBeTrue();
    expect($enum::default())->toBe($enum::tryFrom('on'));
    $data = ['a'=>true,'b'=>null];
    expect(isset($data['a'],$data['b']))->toBeFalse();
    expect(isset($data['a'],$data['missing']))->toBeFalse();
})->with('catalogue');
function sendPatch(object $context,string $method): array {
    return $context->{$method.'Json'}('/sample',['name'=>'sample']);
}
test('computed verbs',function(){
    $verb = 'PATCH';
    expect($this->jsonApi()->withData([])->{strtolower($verb)}('/sample'))->toBe('/sample');
    expect(sendPatch($this,'patch'))->toBe(['name'=>'sample']);
});
PHP
php migration/unit.php "$dest/EnumTest.php" "$dest/enums" || { cat "$dest/enums/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/enums/tests.rs" -o "$dest/enums/run"
UNIT_BOOTSTRAP="$dest/enum-boot.php" "$dest/enums/run"
cat > "$dest/RegistrationTest.php" <<'PHP'
<?php
function routes(): array {return ['one'=>[1,2],'two'=>[2,3]];}
function actions(): array {return ['add'=>fn(int $n): int=>$n+1,'other'=>function(int $n): int{return 1+$n;}];}
foreach(routes() as $name=>[$value,$expected]){
    foreach(actions() as $title=>$action){
        test("{$name} {$title}",function() use ($value,$expected,$action){
            expect($action($value))->toBe($expected);
        });
    }
}
test('seed',function(int $seed){
    mt_srand($seed);
    $first=mt_rand(1,1000);
    mt_srand($seed);
    expect(mt_rand(1,1000))->toBe($first);
    expect($seed)->toBeGreaterThan(3);
})->with(range(max(1,(int)env('SPEC_FIRST_SEED',1)),
    max(1,(int)env('SPEC_FIRST_SEED',1))+max(1,(int)env('SPEC_SEEDS',2))-1));
PHP
SPEC_FIRST_SEED=4 SPEC_SEEDS=3 php migration/unit.php "$dest/RegistrationTest.php" "$dest/registration" || {
    cat "$dest/registration/report.json"; exit 1;
}
rustc --edition 2021 --test -Dwarnings "$dest/registration/tests.rs" -o "$dest/registration/run"
echo '<?php return new stdClass;' > "$dest/plain.php"
UNIT_BOOTSTRAP="$dest/plain.php" "$dest/registration/run" | tee "$dest/registration.log"
grep -q '7 passed' "$dest/registration.log"
cat > "$dest/GeneratorTest.php" <<'PHP'
<?php
test('rows of nested loops',function(string $locale,int $year,int $weeks) {
    expect("$locale$year$weeks")->toBeIn(['en202552','en202653','es202552','es202653']);
})->with(function () {
    foreach (['en','es'] as $locale) {
        foreach ([2025=>52,2026=>53] as $year=>$weeks) {
            yield "{$locale} {$year}"=>[$locale,$year,$weeks];
        }
    }
});
test('two rows in each step',function(string $locale,int $index) {
    expect($locale)->toBe(['en','es'][$index]);
})->with(function () {
    foreach (['en','es'] as $index=>$locale) {
        yield "{$locale}: first"=>[$locale,$index];
        yield "{$locale}: second"=>[$locale,$index];
    }
});
PHP
php migration/unit.php "$dest/GeneratorTest.php" "$dest/generator" || { cat "$dest/generator/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/generator/tests.rs" -o "$dest/generator/run"
UNIT_BOOTSTRAP="$dest/plain.php" "$dest/generator/run" | tee "$dest/generator.log"
grep -q '8 passed' "$dest/generator.log"
grep -q 'en 2026' "$dest/generator/report.json"
