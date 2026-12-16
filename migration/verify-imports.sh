#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
namespace App;
interface Reader { public function read(): int; }
return new class {
    private string $actor;
    public function seed(): void { $this->actor = 'seed:'; }
    public function actingAs(string $name): void { $this->actor .= $name; }
    public function getJson(string $path): string { return $this->actor.$path; }
    public function postJson(string $path, array $data): int { return $data['v']; }
};
PHP
cat > "$dest/input.php" <<'PHP'
<?php
use function Pest\Laravel\{getJson as fetchJson, actingAs, postJson, seed};
use App\Reader;
final class LocalReader implements Reader {
    public bool $done = false;
    public function clean(): void { $this->done = true; }
    public function read(): int { return 7; }
}
const LIMIT = 3;
function plusOne(int $n): int { return $n+1; }
test('helper callback',function(){
    expect(array_map(plusOne(...),[2,3]))->toBe([3,4]);
});
test('typed datasets',function(?Reader $reader, int|string $number){
    expect($reader)->toBeNull();
    expect((int)$number)->toBe(5);
})->with([[null,5],[null,'5']]);
test('arrow inspector',function(){
    expect(fn()=>throw new DomainException('sample'))
        ->toThrow(fn(DomainException $caught)=>expect($caught->getMessage())->toBe('sample'));
});
test('regex capture inside a guard',function(){
    $name = 'label:one';
    $value = is_string($name) && preg_match('/:(.+)/',$name,$groups) === 1 ? $groups[1] : '';
    expect($value)->toBe('one');
    foreach (['bad','code:two'] as $entry) {
        if (!preg_match('/:(.+)/',$entry,$parts)) continue;
        expect($parts[1])->toBe('two');
    }
});
test('nested double',function(){
    $factory = new class {
        public function make(): Reader {
            return new class implements Reader {
                public function read(): int { return 12; }
            };
        }
    };
    expect($factory->make()->read())->toBe(12);
});
test('round trip a CSV row',function(){
    $handle = fopen('php://temp','r+');
    fputcsv($handle,['x,y','z'],',','"','\\');
    rewind($handle);
    $row = fgetcsv($handle,0,',','"','\\');
    fclose($handle);
    expect($row)->toBe(['x,y','z']);
});
test('binary stream',function(){
    $handle = fopen('php://memory','w+');
    fwrite($handle,"a\x00b");
    rewind($handle);
    expect(stream_get_contents($handle))->toBe("a\x00b");
    fclose($handle);
});
const CODES = ['AA'=>1,'BB'=>2];
function labelFor(string $name, string $unit = ''): string {
    $suffix = $unit === '' ? '' : " ($unit)";
    return "{$name}{$suffix}";
}
test('keys',function(string $code){
    expect(strlen($code))->toBe(2);
})->with(array_keys(CODES));
test('builder',function(string $label){
    expect($label)->toBe('length (cm)');
})->with(['sample'=>[labelFor('length','cm')]]);
test('inspect the thrown exception',function(){
    expect(fn()=>throw new DomainException('rejected'))->toThrow(function (DomainException $error): void {
        expect($error->getMessage())->toBe('rejected');
    });
});
test('binary literal',function(){
    expect(strlen("\xff\xfe"))->toBe(2);
});
$flag = true;
describe('outer', function () use ($flag) {
    test('branches',function () use ($flag) {
        $state = new LocalReader;
        match ($flag) {
            true => $state->clean(),
            default => null,
        };
        $flag ? expect($state->done)->toBeTrue() : expect(false)->toBeTrue();
    });
});
function reason($work): string {
    try {
        $work();
    } catch (DomainException $error) {
        return $error->getMessage();
    }
    throw new RuntimeException('missing exception');
}
test('return from catch',function(){
    expect(reason(fn()=>throw new DomainException('bad')))->toBe('bad');
});
function withCleanup($state) {
    try {
        return $state->read();
    } finally {
        $state->clean();
    }
}
test('cleanup',function(){
    $state = new LocalReader;
    expect(withCleanup($state))->toBe(7);
    expect($state->done)->toBeTrue();
});
test('while '.LIMIT,function(){
    $n = 0;
    while ($n < LIMIT) {
        $n++;
    }
    expect($n)->toBe(3);
});
function nextIndex(): int {
    static $index = 0;
    $index++;
    return $index;
}
test('isolated counters',function($n){
    expect(nextIndex())->toBe(1);
    expect(nextIndex())->toBe(2);
    expect($n)->toBeGreaterThan(0);
})->with(fn()=>[1,2]);
test('multiple guards',function(){
    $total = 0;
    foreach ([1,2,3] as $n) {
        if ($n === 1) continue;
        $total += $n;
        if ($n === 2) continue;
        $total += $n;
    }
    expect($total)->toBe(8);
});
test('uses context',function(){
    \Pest\Laravel\seed();
    expect(\Pest\Laravel\getJson('/b'))->toBe('seed:/b');
    seed();
    actingAs('alice');
    expect(fetchJson('/a'))->toBe('seed:alice/a');
    expect(postJson('/p',['v'=>9]))->toBe(9);
});
test('double',function(){
    $reader = new LocalReader;
    $call = $reader->read(...);
    expect($call())->toBe(7);
    expect($reader)->toBeInstanceOf(LocalReader::class);
});
test('variadic',function(){
    expect('foo')->not->toContain('foo','bar')->toBe('foo');
});
test('buffers',function(){
    ob_start();
    ob_start();
    expect(ob_get_clean())->toBe('');
    expect(ob_get_clean())->toBe('');
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite input
"$dest/input/run"
sed \
    -e 's/toBe(\[3,4\])/toBe([3,5])/' -e 's/toBe(5)/toBe(6)/' \
    -e "s/toBe('sample')/toBe('unexpected')/" \
    -e "s/toBe('two')/toBe('other')/" -e 's/toBe(12)/toBe(13)/' \
    -e "s/toBe(\['x,y','z'\])/toBe(['other'])/" \
    -e 's/fwrite($handle,"a/fwrite($handle,"c/' \
    -e 's/length (cm)/length (m)/' \
    -e 's/strlen($code))->toBe(2)/strlen($code))->toBe(1)/' \
    -e "s/toBe('rejected')/toBe('other')/" \
    -e 's/"))->toBe(2)/"))->toBe(3)/' \
    -e 's/true => $state->clean()/true => null/' \
    -e "s/toBe('bad')/toBe('other')/" \
    -e 's/n)->toBe(3)/n)->toBe(4)/' \
    -e 's/Index())->toBe(2)/Index())->toBe(3)/' \
    -e 's/total)->toBe(8)/total)->toBe(9)/' \
    -e 's/seed:alice/seed:bob/' \
    -e 's/toBe(7)/toBe(8)/' \
    -e "s/'bar'/'oo'/" \
    -e "s/toBe('')/toBe('x')/" "$dest/input.php" > "$dest/mutant.php"
compile_suite mutant
if "$dest/mutant/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 24 failed' "$dest/errors"

if php -r 'exit(extension_loaded("gd") ? 0 : 1);'; then
    cat > "$dest/gd.php" <<'PHP'
<?php
test('buffered png',function(){
    $image = imagecreatetruecolor(2, 1);
    ob_start();
    imagepng($image);
    $bytes = ob_get_clean();
    expect(strlen($bytes))->toBeGreaterThan(8);
    expect(substr($bytes,1,3))->toBe('PNG');
    $path = tempnam(sys_get_temp_dir(),'png');
    expect(imagepng($image,$path,6))->toBeTrue();
    expect(substr(file_get_contents($path),1,3))->toBe('PNG');
});
PHP
    compile_suite gd
    "$dest/gd/run"
fi
