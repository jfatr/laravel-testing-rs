#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
namespace Spatie\LaravelData\Contracts;
interface IncludeableData {}
namespace App;
class Grid { public const SIZE = 3; }
class PartialDto implements \Spatie\LaravelData\Contracts\IncludeableData {
    private string $selection = '';
    public function include(string $key): static { $this->selection = '+'.$key; return $this; }
    public function exclude(string $key): static { $this->selection = '-'.$key; return $this; }
}
interface Reader { public function read(): int; }
class TelescopeUpdate {
    public function __construct(public string $uuid) {}
    public static function make(string $uuid): self { return new self($uuid); }
}
class_alias(TelescopeUpdate::class,'Laravel\\Telescope\\EntryUpdate');
class RecordedProcess {
    public string $line;
    public function __construct(array $command, string $folder) { $this->line = $folder.': '.implode(' ',$command); }
}
class_alias(RecordedProcess::class,'Symfony\\Component\\Process\\Process');
return new class {
    private string $actor;
    public function seed(): void { $this->actor = 'seed:'; }
    public function actingAs(string $name): void { $this->actor .= $name; }
    public function getJson(string $path): string { return $this->actor.$path; }
    public function postJson(string $path, array $data): int { return $data['v']; }
    public function travelTo(int $day): void { $this->actor = "day $day:"; }
    public function partialMock(string $class): string { return 'partial '.$class; }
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

cat > "$dest/forwarded.php" <<'PHP'
<?php
use App\PartialDto;
use Laravel\Telescope\EntryUpdate;
use function Pest\Laravel\{getJson, partialMock, travelTo};
final class Parcel { public function __construct(public string $name, private ?string $note = null) {}
    public function note(): ?string { return $this->note; } }
function tagged(string $name, array $tags = ['none'], string $end = '.'): string { return $name.':'.implode(',',$tags).$end; }
test('forwards to the test case',function(){
    travelTo(4);
    expect(getJson('/a'))->toBe('day 4:/a');
    expect(partialMock(PartialDto::class))->toBe('partial App\PartialDto');
});
test('a helper keeps its defaults as a callable',function(){
    [$first,$second] = array_map(tagged(...),['one','two']);
    expect($first.$second)->toBe('one:none.two:none.');
    expect(array_map(tagged(...),['one'],[['a','b']]))->toBe(['one:a,b.']);
});
test('reads a payload it edited',function(){
    $current = serialize(new Parcel('box'));
    $before = str_replace([serialize("\0Parcel\0note").'N;',':2:{'],['',':1:{'],$current);
    $read = unserialize($before);
    expect($before)->not->toBe($current);
    expect($read->name)->toBe('box');
});
test('calls Telescope',function(){
    expect(EntryUpdate::make('id-1')->uuid)->toBe('id-1');
});
PHP
compile_suite forwarded
"$dest/forwarded/run"
sed -e "s/'day 4:/'day 5:/" -e "s/'one:none/'one:/" -e "s/toBe('box')/toBe('bag')/" -e "s/toBe('id-1')/toBe('id-2')/" \
    "$dest/forwarded.php" > "$dest/forwarded-mutant.php"
compile_suite forwarded-mutant
if "$dest/forwarded-mutant/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 4 failed' "$dest/errors"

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
if php -r 'exit(extension_loaded("gd") ? 0 : 1);'; then
    cat > "$dest/column.php" <<'PHP'
<?php
test('a pure grid scan preserves both coordinates, order and loop counters',function(){
    $image=imagecreatetruecolor(3,3);
    $light=imagecolorallocate($image,255,255,255);
    $dark=imagecolorallocate($image,16,128,255);
    imagefill($image,0,0,$light);
    imagesetpixel($image,2,0,$dark);
    imagesetpixel($image,1,1,$dark);
    $select=fn(int $x,int $y):bool=>(imagecolorsforindex($image,imagecolorat($image,$x,$y))['red'] ?? 255)<100;
    $xs=[];
    $ys=[];
    for ($y=0; $y<\App\Grid::SIZE; $y++) {
        for ($x=0; $x<\App\Grid::SIZE; $x++) {
            if ($select($x,$y)) {
                $xs[]=$x;
                $ys[]=$y;
            }
        }
    }
    expect($xs)->toBe([2,1]);
    expect($ys)->toBe([0,1]);
    expect($x)->toBe(3);
    expect($y)->toBe(3);
});
test('a dark pixel can change the next one before the guard reads it',function(){
    $image=imagecreatetruecolor(1,5);
    $x=0;
    $light=imagecolorallocate($image,255,255,255);
    $dark=imagecolorallocate($image,0,0,0);
    imagefill($image,0,0,$light);
    imagesetpixel($image,0,2,$dark);
    $hits=[];
    for ($y=0; $y<5; ++$y) {
        if ((imagecolorat($image,$x,$y) & 255)>128) continue;
        $hits[]=$y;
        imagesetpixel($image,0,3,$dark);
    }
    expect($hits)->toBe([2,3]);
});
PHP
    compile_suite column
    # Each scan runs in PHP: as a pixel helper, or as the whole loop in one call.
    grep -qE 'pixelCoordinates|for \(\$y = 0; \$y < \\App\\Grid::SIZE' "$dest/column/bindings.php"
    grep -qE 'nextMatchingPixel|for \(\$y = 0; \$y < 5; \+\+\$y\)' "$dest/column/bindings.php"
    "$dest/column/run"
fi
cat > "$dest/tokens.php" <<'PHP'
<?php
test('stripping comments keeps whitespace and string literals',function(){
    $source='<?php /** x */ echo "/* real */";';
    $body='prefix:';
    foreach (token_get_all($source) as $token) {
        if (is_array($token) && in_array($token[0],[T_COMMENT,T_DOC_COMMENT],true)) continue;
        $body.=is_array($token)?$token[1]:$token;
    }
    expect($body)->toBe('prefix:<?php  echo "/* real */";');
});
test('a bound arrow sees private properties on the partial data object',function(){
    $data = new \App\PartialDto();
    foreach (['include'=>'+id','exclude'=>'-id'] as $method=>$expected) {
        $selected = $data->{$method}('id');
        $visible = (fn (): array => get_object_vars($this))->call($selected);
        expect($visible['selection'])->toBe($expected);
    }
});
test('nested loops preserve the outer array and its aliases',function(){
    $values = ['a'=>['b'=>['c'=>0]]];
    $before = $values;
    foreach (['a','d'] as $x) {
        foreach (['b','e'] as $y) {
            $values[$x][$y]['c'] = 1;
        }
    }
    expect($before)->toBe(['a'=>['b'=>['c'=>0]]]);
    expect($values['d']['e']['c'])->toBe(1);
    expect($values['a']['b']['c'])->toBe(1);
});
test('byte delimiters preserve empty values and sparse keys are renumbered',function(){
    expect(array_values([2=>'a',7=>'b']))->toBe(['a','b']);
    expect(array_values(['x'=>7,'other'=>1]))->toBe([7,1]);
    expect(count(['x'=>1,3=>2]))->toBe(2);
    $catalog = [];
    $catalog['name'] = 'old';
    $snapshot = $catalog;
    $catalog['name'] = 'new';
    $catalog['1'] = true;
    expect($catalog)->toBe(['name'=>'new',1=>true]);
    expect($snapshot)->toBe(['name'=>'old']);
    expect(strlen('ñ'))->toBe(2);
    expect(str_starts_with('ñab','ñ'))->toBeTrue();
    expect(str_ends_with('ñab',''))->toBeTrue();
    expect(str_ends_with('ñab','A'))->toBeFalse();
    expect(is_string(false))->toBeFalse();
    expect(strpos('ñ|in:x','|in:'))->toBe(2);
    expect(strpos('hello','hello'))->toBe(0);
    expect(strpos('hello','missing'))->toBeFalse();
    expect(strpos('hello',''))->toBe(0);
    expect(substr('ñ|in:x',2))->toBe('|in:x');
    expect(substr('x',3))->toBe('');
    expect(substr('x',-1))->toBe('x');
    expect(explode('/', '/a//'))->toBe(['','a','','']);
    expect(explode('::', 'a::b'))->toBe(['a','b']);
    expect((9 & 5) > 0)->toBeTrue();
    expect((9 & 5) <= 1)->toBeTrue();
});
PHP
compile_suite tokens
grep -qE 'uncommentedTokens|token_get_all\(\$source\)' "$dest/tokens/bindings.php"
"$dest/tokens/run"
cat > "$dest/rows.php" <<'PHP'
<?php
test('indexing a guarded product keeps missing keys absent and updates matching rows',function(){
    $rows = [];
    $context = 'category';
    $tag = 'visible';
    foreach (range(1,30) as $id) {
        $rows[$context]['A'.$id] ??= [];
    }
    $original = $rows;
    foreach (['run'] as $pass) {
        foreach (['A','B'] as $left) {
            foreach ([1,30,31] as $right) {
                $key = $left.$right;
                if (isset($rows[$context][$key])) {
                    $rows[$context][$key][$tag] = true;
                }
            }
        }
    }
    expect($original[$context]['A1'])->toBe([]);
    expect($rows[$context]['A1'])->toBe(['visible'=>true]);
    expect($rows[$context]['A30'])->toBe(['visible'=>true]);
    expect($rows[$context]['A2'])->toBe([]);
    expect(count($rows[$context]))->toBe(30);
});
test('a different destination may insert new keys during the loop',function(){
    $rows = ['items'=>['a'=>[]]];
    $context = 'items';
    $tag = 'visible';
    foreach (['run'] as $pass) {
        foreach (['a','b'] as $left) {
            foreach ([''] as $right) {
                $key = $left.$right;
                if (isset($rows[$context][$key])) {
                    $rows[$context]['b'][$tag] = true;
                }
            }
        }
    }
    expect($rows['items']['b'])->toBe(['visible'=>true]);
});
PHP
compile_suite rows
test "$(grep -c 'fn row_index(' "$dest/rows/tests.rs")" = 1
"$dest/rows/run"
mkdir -p "$dest/tree/ignored" "$dest/tree/nested"
touch "$dest/tree/ignored/a.php" "$dest/tree/nested/b.php" "$dest/tree/nested/note.txt"
cat > "$dest/scan-context.php" <<'PHP'
<?php
function base_path(): string { return __DIR__.'/tree'; }
PHP
cat > "$dest/scan.php" <<'PHP'
<?php
function projectFiles(): array {
    $paths = [];
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator(base_path())) as $entry) {
        if (!$entry->isFile() || $entry->getExtension() !== 'php') continue;
        $name = $entry->getPathname();
        if (str_contains($name,'/ignored/') || str_contains($name,'/cache/')) continue;
        $paths[] = $name;
    }
    return $paths;
}
test('listing filters preserve nested paths',function(){
    expect(projectFiles())->toBe([base_path().'/nested/b.php']);
});
PHP
compile_suite scan
grep -qE 'phpSourcePaths|RecursiveDirectoryIterator' "$dest/scan/bindings.php"
UNIT_BOOTSTRAP="$dest/scan-context.php" "$dest/scan/run"
cat > "$dest/contents-context.php" <<'PHP'
<?php
namespace App;
class SampleReader {
    public int $calls = 0;
    public function getContents(): string { ++$this->calls; return 'a12 b34'; }
}
PHP
cat > "$dest/contents.php" <<'PHP'
<?php
test('read once and preserve every regex capture',function(){
    $file = new App\SampleReader();
    preg_match_all('~([0-9]+)~', $file->getContents(), $matches);
    expect($matches[1])->toBe(['12','34']);
    preg_match('~(b[0-9]+)~', $file->getContents(), $one, PREG_OFFSET_CAPTURE);
    expect($one[1])->toBe(['b34',4]);
    expect($file->calls)->toBe(2);
});
PHP
compile_suite contents
grep -q 'getContents(),' "$dest/contents/bindings.php"
UNIT_BOOTSTRAP="$dest/contents-context.php" "$dest/contents/run"
cat > "$dest/projection-context.php" <<'PHP'
<?php
namespace App;
class Paths {
    public function items(): iterable {
        yield 'ignored' => 42;
        yield 'ignored' => new class {
            public function __toString(): string { return 'tail'; }
        };
    }
}
PHP
cat > "$dest/projection.php" <<'PHP'
<?php
test('string projection preserves existing sparse keys and append order',function(){
    $paths = new App\Paths();
    $values = [2=>'head'];
    foreach ($paths->items() as $item) {
        $values[] = (string) $item;
    }
    expect($values)->toBe([2=>'head',3=>'42',4=>'tail']);
});
PHP
compile_suite projection
# One call for the whole projection: the dedicated helper or the loop itself.
grep -qE 'iterable \$source, \$items|foreach \(\$paths->items\(\) as \$item\)' "$dest/projection/bindings.php"
UNIT_BOOTSTRAP="$dest/projection-context.php" "$dest/projection/run"
echo 'hit one' > "$dest/tree/nested/b.php"
echo 'hit two' > "$dest/tree/ignored/a.php"
echo 'nope' > "$dest/tree/c.php"
cat >> "$dest/scan.php" <<'PHP'
test('filter source text once and retain original path',function(){
    $hits=[];
    foreach (projectFiles() as $path) {
        $contents=file_get_contents($path);
        if (!str_contains($contents,'other') && !str_contains($contents,'hit')) continue;
        $hits[]=$path;
    }
    expect($hits)->toBe([base_path().'/nested/b.php']);
});
test('extension filter skips directories and non-PHP files',function(){
    $files=[];
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator(base_path())) as $file) {
        if ($file->isDir() || $file->getExtension() !== 'php') continue;
        $files[]=$file->getPathname();
    }
    expect(count($files))->toBe(3);
});
PHP
# Adding c.php changes the listing in the original fixture.
sed 's/expect(projectFiles())->toBe(.*);/expect(count(projectFiles()))->toBe(2);/' "$dest/scan.php" > "$dest/filters.php"
compile_suite filters
grep -qE 'matchingSources|native_projectFiles' "$dest/filters/bindings.php"
grep -qE 'filesWithExtension|RecursiveDirectoryIterator' "$dest/filters/bindings.php"
UNIT_BOOTSTRAP="$dest/scan-context.php" "$dest/filters/run"
cat > "$dest/columns.php" <<'PHP'
<?php
test('project regex matches without losing duplicates or raw capture values',function(){
    $matches=[];
    $items=[];
    foreach (['x-1 x-1','','y-3'] as $line) {
        preg_match_all('~([xy]-[0-9])~',$line,$matches);
        foreach ($matches[1] as $raw) {
            $number=(string)preg_replace('~^[xy]-~','',$raw);
            $items[]=$number;
        }
    }
    expect($items)->toBe(['1','1','3']);
    expect($matches[1])->toBe(['y-3']);
});
test('keep scalar replacement when the body also needs raw values',function(){
    $items=[];
    foreach (['x-1'] as $line) {
        preg_match_all('~([xy]-[0-9])~',$line,$matches);
        foreach ($matches[1] as $raw) {
            $number=(string)preg_replace('~^[xy]-~','',$raw);
            $items[]=$raw.$number;
        }
    }
    expect($items)->toBe(['x-11']);
});
PHP
compile_suite columns
grep -qE 'foreach \(\$values as \$k=>|foreach \(\$matches\[1\] as \$raw\)' "$dest/columns/bindings.php"
grep -Fq 'preg_replace($args[0]' "$dest/columns/bindings.php" ||
    grep -Fq "preg_replace('~^[xy]-~'" "$dest/columns/bindings.php"
"$dest/columns/run"
cat > "$dest/eligibility.php" <<'PHP'
<?php
test('configuration',function(){ expect(config('app.name'))->toBe('Example'); });
test('service',function(){ expect(strtoupper('abc'))->toBe('ABC'); });
test('container',function(){ expect(app()->environment())->toBe('testing'); });
PHP
compile_suite eligibility
php -r '
$report=json_decode(file_get_contents($argv[1]),true,512,JSON_THROW_ON_ERROR);
if (array_column($report["cases"],"octaneSandbox")!==[false,true,false]) exit(1);
' "$dest/eligibility/report.json"

cat > "$dest/arr-context.php" <<'PHP'
<?php
namespace Illuminate\Support;
class Arr {
    public static function set(&$array,$key,$value) { $array[$key]=$value; return $array; }
    public static function forget(&$array,$key): void { unset($array[$key]); }
    public static function pull(&$array,$key,$default=null) {
        $value=$array[$key] ?? $default;
        unset($array[$key]);
        return $value;
    }
}
PHP
cat > "$dest/arr.php" <<'PHP'
<?php
use Illuminate\Support\Arr;
test('preserves Arr return values and writes', function () {
    $payload = ['drop'=>1];
    $original = $payload;
    Arr::forget($payload,'drop');
    $result = Arr::set($payload,'keep',2);
    expect($payload)->toBe(['keep'=>2]);
    $value = Arr::pull($payload,'keep');
    expect($value)->toBe(2);
    expect($payload)->toBe([]);
    expect($result)->toBe(['keep'=>2]);
    expect($original)->toBe(['drop'=>1]);
    expect(Arr::pull($payload,'missing',3))->toBe(3);
});
PHP
compile_suite arr
UNIT_BOOTSTRAP="$dest/arr-context.php" "$dest/arr/run"

cat > "$dest/names.json" <<'JSON'
{"source_inspector": ["Tests\\Support\\Arch\\SourceInspector", "filesUnder", "nextToken", "relative", "closing"]}
JSON
export LARAVEL_TEST_PROJECT_NAMES="$dest/names.json"
cat > "$dest/trees-context.php" <<'PHP'
<?php
namespace Tests\Support\Arch {
    class SourceInspector {
        public static function filesUnder(string $dir): iterable {
            yield $dir.'/one.php'=>'<?php echo 1;';
            yield $dir.'/two.php'=>'<?php echo 2;';
        }
    }
}
namespace {
    function base_path(string $root=''): string { return __DIR__.'/tree'.($root===''?'':'/'.$root); }
}
PHP
cat > "$dest/trees.php" <<'PHP'
<?php
use Tests\Support\Arch\SourceInspector;
const ROOTS = ['nested','ignored','nested'];
function sourceMap(): array {
    $sources=[];
    foreach (ROOTS as $root) {
        $files=new RecursiveIteratorIterator(new RecursiveDirectoryIterator(base_path($root),FilesystemIterator::SKIP_DOTS));
        foreach ($files as $file) {
            if ($file->getExtension()==='php') {
                $sources[str_replace(base_path().'/', '', $file->getPathname())]=(string)file_get_contents($file->getPathname());
            }
        }
    }
    return $sources;
}
function selectedSources(string $pattern,?string $underPrefix=null): array {
    $matches=[];
    foreach (sourceMap() as $path=>$contents) {
        if (($underPrefix===null || str_starts_with($path,$underPrefix)) && preg_match($pattern,$contents)===1) {
            $matches[]=$path;
        }
    }
    sort($matches);
    return $matches;
}
test('source projection deduplicates overlapping roots and honors filters',function(){
    expect(selectedSources('/hit/'))->toBe(['ignored/a.php','nested/b.php']);
    expect(selectedSources('/hit/','nested/'))->toBe(['nested/b.php']);
    expect(selectedSources('/missing/'))->toBe([]);
});
test('token projection preserves input and output order',function(){
    $hits=['first'];
    $wanted='2';
    foreach (SourceInspector::filesUnder(base_path()) as $path=>$source) {
        $tokens=token_get_all($source);
        for ($i=0;$i<count($tokens);$i++) {
            if (!is_array($tokens[$i]) || $tokens[$i][1]!==$wanted) continue;
            $hits[]=$path;
        }
    }
    expect($hits)->toBe(['first',base_path().'/two.php']);
});
PHP
compile_suite trees
grep -qE 'matchingPhpPaths|native_sourceMap' "$dest/trees/bindings.php"
grep -qE 'foreach \(\$__files as|SourceInspector::filesUnder' "$dest/trees/bindings.php"
UNIT_BOOTSTRAP="$dest/trees-context.php" "$dest/trees/run"
unset LARAVEL_TEST_PROJECT_NAMES

cat > "$dest/forms.php" <<'PHP'
<?php
use Symfony\Component\Process\Process;
test('finds a key and quotes an argument',function(){
    expect(array_find_key(['a'=>1,'b'=>2],fn(int $n)=>$n===2))->toBe('b');
    expect(escapeshellarg("it's"))->toBe("'it'\\''s'");
    expect(constant('App\Grid::SIZE'))->toBe(3);
});
test('a ternary can throw',function(){
    expect(fn()=>\App\Grid::SIZE===3 ? throw new DomainException('three') : null)->toThrow(DomainException::class,'three');
});
test('a dataset names the file of a class',function(string $file){
    expect(is_file($file))->toBeTrue();
})->with(['context'=>[(new ReflectionClass(\App\Grid::class))->getFileName()]]);
test('an error names the file that threw it',function(string $file){
    $caught = null;
    try { throw new DomainException('here'); } catch (DomainException $error) { $caught = $error; }
    expect($caught->getFile())->toBe($file);
})->with(['this test'=>[__FILE__]]);
test('asks git which files it ignores',function(){
    $process = new Process(['git','check-ignore','kept.txt'],'/work');
    expect($process->line)->toBe('/work: git check-ignore kept.txt');
});
PHP
compile_suite forms
"$dest/forms/run"
sed -e "s/toBe('b')/toBe('a')/" -e "s/'three')/'four')/" -e 's/toBeTrue()/toBeFalse()/' -e "s/toBe('\/work/toBe('\/other/" \
    -e "s/'this test'=>\[__FILE__\]/'this test'=>['other.php']/" "$dest/forms.php" > "$dest/forms-mutant.php"
compile_suite forms-mutant
if "$dest/forms-mutant/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 5 failed' "$dest/errors"
