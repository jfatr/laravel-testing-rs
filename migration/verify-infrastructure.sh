#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/context.php"
mkdir -p "$dest/tests/Support/Sample"
cat > "$dest/context.php" <<'PHP'
<?php
function base_path(string $path=''): string { return __DIR__.($path ? '/'.$path : ''); }
function app(): object { return new class {
    public function environment(string $value): bool { return $value==='testing'; }
}; }
PHP
cat > "$dest/tests/Support/Sample/concurrency_probe.php" <<'PHP'
<?php
if (getenv('CACHE_STORE')!=='redis' || getenv('APP_ENV')!=='testing') exit(2);
file_put_contents($argv[2],$argv[1].'-'.$argv[3]);
echo 'finished';
PHP
cat > "$dest/ProcessTest.php" <<'PHP'
<?php
test('local probe',function(){
    $path=base_path('tests/Support/Sample/concurrency_probe.php');
    $log=tempnam(sys_get_temp_dir(),'probe_log_');
    $id=5;
    $ms=20;
    $files=[];
    $files[0]=tempnam(sys_get_temp_dir(),'probe_out_');
    $proc=proc_open([PHP_BINARY,$path,(string)$id,$log,(string)$ms],
        [1=>['file',$files[0],'a'],2=>['file',$files[0],'a']],$pipes,null,[...getenv(),'CACHE_STORE'=>'redis']);
    expect(proc_close($proc))->toBe(0);
    expect(file_get_contents($log))->toBe('5-20');
    expect(file_get_contents($files[0]))->toBe('finished');
});
test('shared stream probe',function(){
    $path=base_path('tests/Support/Sample/concurrency_probe.php');
    $log=tempnam(sys_get_temp_dir(),'probe_log_');
    $id=5;
    $ms=20;
    $files=[];
    $files[0]=tempnam(sys_get_temp_dir(),'probe_out_');
    $handles=[];
    $handles[0]=fopen($files[0],'a');
    $proc=proc_open([PHP_BINARY,$path,(string)$id,$log,(string)$ms],
        [1=>$handles[0],2=>$handles[0]],$pipes,null,[...getenv(),'CACHE_STORE'=>'redis']);
    fclose($handles[0]);
    expect(proc_close($proc))->toBe(0);
    expect(file_get_contents($log))->toBe('5-20');
    expect(file_get_contents($files[0]))->toBe('finished');
});
PHP
compile_spec() {
    php migration/unit.php "$dest/$1.php" "$dest/$1" --preserve-inactive --sources="$dest/tests/Support" ||
        { cat "$dest/$1/report.json"; exit 1; }
    rustc --test --edition 2021 -Dwarnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_spec ProcessTest
"$dest/ProcessTest/run"
echo '// edited after compilation' >> "$dest/tests/Support/Sample/concurrency_probe.php"
if "$dest/ProcessTest/run" > "$dest/changed" 2>&1; then exit 1; fi
grep -q 'changed concurrency probe' "$dest/changed"

cat > "$dest/tests/Support/Sample/Registry.php" <<'PHP'
<?php
namespace App\Sample;
enum System {
    case One;
    case Two;
    public function enabled(): bool { return match($this){self::One=>true,self::Two=>false}; }
}
abstract class ParentDefinition { public function getIntegrationSystem(): System { return System::One; } }
final class First extends ParentDefinition {
    public const KIND='first';
    public function getKind(): string {return self::KIND;}
}
final class Other {
    public function getKind(): string {return 'second';}
    public function getIntegrationSystem(): System {return System::Two;}
}
final class Registry {
    public static function kinds(): array {return array_keys(self::all());}
    public static function all(): array {return self::load();}
    public static function get(string $kind): object { $definitions=self::all(); return $definitions[$kind]; }
    private static function load(): array {
        $candidates=[First::class,Other::class];
        $collected=[];
        foreach ($candidates as $class) {
            $instance=new $class;
            $collected[$instance->getKind()]=$instance;
        }
        return $collected;
    }
}
PHP
cat > "$dest/RegistryTest.php" <<'PHP'
<?php
use App\Sample\Registry;
dataset('active',function(): array {
    $rows=[];
    foreach (Registry::kinds() as $key) {
        if (Registry::get($key)->getIntegrationSystem()->enabled()) {
            $rows[$key]=[$key];
        }
    }
    return $rows;
});
test('only enabled',function(string $key){expect($key)->toBe('first');})->with('active');
PHP
compile_spec RegistryTest
"$dest/RegistryTest/run" | tee "$dest/result"
grep -q '1 passed' "$dest/result"

# Force a down endpoint in the generated test copy. Never touch port 9000.
cat > "$dest/LocalTest.php" <<'PHP'
<?php
$offline=function(): bool {
    $connection=@fsockopen('127.0.0.1',9000,$errno,$errstr,1);
    if ($connection===false) {return true;}
    stream_set_timeout($connection,2);
    @fwrite($connection,"GET /minio/health/live HTTP/1.0\r\nHost: 127.0.0.1:9000\r\n\r\n");
    $statusLine=@fgets($connection,128);
    fclose($connection);
    return !is_string($statusLine) || !str_starts_with($statusLine,'HTTP/');
};
beforeEach(function(){
    config(['filesystems.disks.sample'=>[
        'driver'=>'s3','bucket'=>'sample-test','endpoint'=>'http://127.0.0.1:9000',
        'key'=>env('SAMPLE_MINIO_KEY','example'),'secret'=>env('SAMPLE_MINIO_SECRET','example'),
        'use_path_style_endpoint'=>true,
    ]]);
});
afterEach(function() use ($offline){
    if ($offline()) {return;}
    config(['sample'=>true]);
});
test('conditional',function(){expect(false)->toBeTrue();})->skip($offline,'offline sample');
PHP
compile_spec LocalTest
sed 's/fn local_store_unavailable() -> bool {/fn local_store_unavailable() -> bool { true } fn unused_health_check() -> bool {/' \
    "$dest/LocalTest/tests.rs" > "$dest/LocalTest/offline.rs"
rustc --test --edition 2021 -Dwarnings "$dest/LocalTest/offline.rs" -o "$dest/LocalTest/check"
if "$dest/LocalTest/check" > "$dest/reason" 2>&1; then exit 1; fi
grep -q 'offline sample' "$dest/reason"
sed 's@127.0.0.1@192.0.2.1@g' "$dest/LocalTest.php" > "$dest/OtherTest.php"
status=0
php migration/unit.php "$dest/OtherTest.php" "$dest/rejected" --preserve-inactive || status=$?
test "$status" = 2
test ! -f "$dest/rejected/tests.rs"
