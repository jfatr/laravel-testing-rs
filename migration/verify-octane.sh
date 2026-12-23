#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_LARAVEL_ROOT="$dest"
export UNIT_OCTANE_CONTEXT="$dest/context.php"
export UNIT_AUTOLOAD="${1:?Supply Composer autoload with Laravel and Octane}"
mkdir -p "$dest"/{bootstrap/cache,vendor,storage/logs,config}
echo '<?php require getenv("UNIT_AUTOLOAD");' > "$dest/vendor/autoload.php"
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/composer.json"
cat > "$dest/bootstrap/app.php" <<'PHP'
<?php
file_put_contents(__DIR__.'/boots',"boot\n",FILE_APPEND|LOCK_EX);
return Illuminate\Foundation\Application::configure(basePath:dirname(__DIR__))->create();
PHP
cat > "$dest/context.php" <<'PHP'
<?php
return static function ($app) {
    if (app() !== $app) throw new LogicException('Not the task application');
    return new class {
        public function touchState(): bool {
            $file = getenv('UNIT_LARAVEL_ROOT').'/workers';
            file_put_contents($file,getmypid()."\n",FILE_APPEND|LOCK_EX);
            $fresh = config('probe') === null && !\Carbon\Carbon::hasTestNow();
            config(['probe'=>42]);
            \Carbon\Carbon::setTestNow('2001-02-03');
            return $fresh;
        }
        public function next(): int { static $count=0; return ++$count; }
        public function apply(Closure $f): int { return $f(41); }
        public function halt(): void { exit(0); }
        public function failLate(): void { register_shutdown_function(static fn()=>exit(11)); }
    };
};
PHP
cat > "$dest/check.php" <<'PHP'
<?php
test('isolated task',function (int $row) {
    expect($this->next())->toBe(1);
    expect($this->next())->toBe(2);
    expect($this->apply(fn(int $n): int => $n+1))->toBe(42);
    expect(str_repeat('x',100000))->toBe(str_repeat('x',100000));
})->with([1,2,3,4,5,6]);
PHP
cat > "$dest/bad.php" <<'PHP'
<?php
test('unmet mock',function () {
    $counter = Mockery::mock();
    $counter->shouldReceive('next')->once();
    expect($this->next())->toBe(1);
});
test('failed callback',function () {
    $this->apply(function ($n) { expect($n)->toBe(0); return $n; });
    expect(true)->toBeTrue();
});
test('failed shutdown',function () {
    $this->failLate();
    expect(true)->toBeTrue();
});
test('clean next task',function () { expect($this->next())->toBe(1); });
PHP
# The minimal CI Laravel installation has no Mockery. Exercise an early
# exit there instead of relying on the process exit code for success.
mockery=1
if ! php -r 'require getenv("UNIT_AUTOLOAD");exit(class_exists("Mockery") ? 0 : 1);'; then
    mockery=0
    sed -e 's/    $counter = Mockery::mock();/    $this->halt();/' -e '/    $counter->shouldReceive/d' "$dest/bad.php" > "$dest/early.php"
    mv "$dest/early.php" "$dest/bad.php"
fi
for suite in check bad;do
    php migration/unit.php "$dest/$suite.php" "$dest/$suite"
    rustc --test --edition=2021 -D warnings "$dest/$suite/tests.rs" -o "$dest/$suite/run"
done
runner=(php migration/octane.php migration/unit/octane-bootstrap.php)
"${runner[@]}" 2 "$dest/check/run" "$dest/check/run" > "$dest/good.log" || { cat "$dest/good.log"; exit 1; }
test "$(grep -c '6 passed; 0 failed' "$dest/good.log")" = 2
test "$(wc -l < "$dest/bootstrap/boots")" -eq 2
if "${runner[@]}" 1 "$dest/bad/run" "$dest/check/run" 2>&1 | cat > "$dest/bad.log"; then exit 1; fi
if [[ $mockery == 1 ]]; then grep -q InvalidCountException "$dest/bad.log"; fi
grep -q '1 passed; 3 failed' "$dest/bad.log"
grep -q '6 passed; 0 failed' "$dest/bad.log"
echo "Verified Octane worker reuse, callback recovery and task isolation"

# Two files with identical PHP helper names, different dispatch targets
# and opposite strictness must retain their original behavior.
cat > "$dest/first.php" <<'PHP'
<?php
declare(strict_types=1);
function localNumber() { return 41; }
test('shared slot',function (int $row) {
    expect($this->touchState())->toBeTrue();
    expect($this->apply(fn(int $n): int => $n+1))->toBe(localNumber()+1);
    $path = tempnam(sys_get_temp_dir(),'reuse');
    expect(file_put_contents($path,'x'))->toBe(1);
})->with([1,2,3,4]);
PHP
cat > "$dest/second.php" <<'PHP'
<?php
function localNumber() { return 99; }
test('shared slot',function () {
    expect($this->touchState())->toBeTrue();
    expect(localNumber())->toBe(99);
});
PHP
php migration/unit-batch.php "$dest/packed" "$dest/first.php" "$dest/second.php"
rustc --test --edition=2021 -D warnings "$dest/packed/tests.rs" -o "$dest/packed/run"
mkdir "$dest/tmp"
TMPDIR="$dest/tmp" "${runner[@]}" 1 --reuse "$dest/packed/run" > "$dest/packed.log"
grep -q '5 passed; 0 failed' "$dest/packed.log"
test "$(wc -l < "$dest/workers")" -eq 5
test "$(sort -u "$dest/workers" | wc -l)" -eq 1
test -z "$(find "$dest/tmp" -mindepth 1 -print)"
# The first failure discards the reusable child. Later cases still run
# under ordinary isolation, including the shutdown-failure fixture.
if "${runner[@]}" 1 --reuse "$dest/bad/run" 2>&1 | cat > "$dest/recovery.log"; then exit 1; fi
grep -q '1 passed; 3 failed' "$dest/recovery.log"
echo "Verified packed suites, same-process reuse and recovery"

# Verify cache hits, input invalidation and normal failure propagation.
mkdir -p "$dest/sources/nested"
build_batch() {
    php migration/unit-build.php "$dest/cache" "--sources=$dest/sources" "$dest/first.php" "$dest/second.php"
}
binary=$(build_batch)
test "$binary" = "$(build_batch)"
echo '<?php namespace Tests; enum Level { case A; }' > "$dest/sources/nested/Level.php"
with_source=$(build_batch)
test "$binary" != "$with_source"
echo '// edited' >> "$dest/sources/nested/Level.php"
test "$with_source" != "$(build_batch)"
rm "$dest/sources/nested/Level.php"
test "$binary" = "$(build_batch)"
"${runner[@]}" 2 --reuse "$binary" > "$dest/fast.log"
grep -q '5 passed; 0 failed' "$dest/fast.log"
# The supervisor receives no data until the reusable process shuts down.
# Exceed its normal socket read timeout while the generated suite is alive.
cat > "$dest/packed/slow" <<'SH'
#!/usr/bin/env bash
sleep 2
exec "$(dirname "$0")/run" "$@"
SH
chmod +x "$dest/packed/slow"
php -d default_socket_timeout=1 migration/octane.php migration/unit/octane-bootstrap.php 1 --reuse "$dest/packed/slow" > "$dest/slow.log"
grep -q '5 passed; 0 failed' "$dest/slow.log"
sed 's/toBe(99)/toBe(100)/' "$dest/second.php" > "$dest/changed.php"
mv "$dest/changed.php" "$dest/second.php"
changed=$(build_batch)
test "$changed" != "$binary"
if "${runner[@]}" 1 --reuse "$changed" 2>&1 | cat > "$dest/changed.log"; then exit 1; fi
grep -q '4 passed; 1 failed' "$dest/changed.log"
grep -q 'case_f1_0' "$dest/changed.log"
echo '// edited' >> "$(dirname "$changed")/bindings.php"
if build_batch > "$dest/tamper.log" 2>&1; then exit 1; fi
grep -q 'Incomplete or modified batch' "$dest/tamper.log"
echo "Verified incremental builds and worker threads"

# A fresh process still runs the named case under Octane with the slot's environment.
cat > "$dest/named.php" <<'PHP'
<?php
[$worker] = require getenv('OCTANE_TEST_BOOT');
$context = static function ($app,string $case,string $directory) {
    if (!is_file($directory.'/report.json') || !str_starts_with($case,'case_f') ||
        !getenv('UNIT_OCTANE_SLOT') || $app!==app()) throw new LogicException('Missing case metadata');
    $factory = require getenv('UNIT_OCTANE_CONTEXT');
    return new PestRustUnit\OctaneCase($factory($app),static function () use ($case) {
        file_put_contents(getenv('UNIT_LARAVEL_ROOT').'/closed',$case."\n",FILE_APPEND|LOCK_EX);
    });
};
return [$worker,$context,static fn(string $case) => str_starts_with($case,'case_f1_')];
PHP
export OCTANE_TEST_BOOT="$PWD/migration/unit/octane-bootstrap.php"
UNIT_PROFILE_CASES=1 UNIT_REPORT_CASES=1 php migration/octane.php "$dest/named.php" 2 "$binary" > "$dest/named.log" 2>&1
test "$(grep -c '^PASS case_f' "$dest/named.log")" -eq 5
test "$(grep -c '^PROFILE case_f' "$dest/named.log")" -eq 5
test "$(sort -u "$dest/closed" | wc -l)" -eq 5
echo "Verified per-case teardown and fresh Octane process"

# A generated binary can lease one process across cases, never across binaries.
cat > "$dest/batches.php" <<'PHP'
<?php
[$worker,$context] = require getenv('OCTANE_TEST_BOOT');
if (getenv('LATE_FAILURE')) {
    $make = $context;
    $context = static function ($app) use ($make) {
        register_shutdown_function(static fn()=>exit(11));
        return $make($app);
    };
}
return [$worker,$context,null,static fn(string $dir) => $dir!==realpath(getenv('ISOLATED_SUITE') ?: __DIR__)];
PHP
batches=(php migration/octane.php "$dest/batches.php" 1 --batch-reuse)
: > "$dest/workers"
ISOLATED_SUITE="$dest/packed" "${batches[@]}" "$binary" "$dest/packed/run" "$binary" > "$dest/batches.log"
test "$(grep -c '5 passed; 0 failed' "$dest/batches.log")" -eq 3
test "$(wc -l < "$dest/workers")" -eq 15
test "$(sort -u "$dest/workers" | wc -l)" -eq 7
if ISOLATED_SUITE="$dest/bad" "${batches[@]}" "$dest/bad/run" "$binary" > "$dest/resume.log" 2>&1; then exit 1; fi
grep -q '5 passed; 0 failed' "$dest/resume.log"
if LATE_FAILURE=1 "${batches[@]}" "$binary" > "$dest/late.log" 2>&1; then exit 1; fi
grep -q '5 passed; 0 failed' "$dest/late.log"
echo "Verified leased batches, isolated fallback and recovery"

# Exercise the single-controller transport with generated, named cases.
cat > "$dest/sockets.php" <<'PHP'
<?php
require 'migration/unit/octane-task.php';
require 'migration/runner/suite.php';
require 'migration/runner/dispatch.php';
$dir = $argv[1];
file_put_contents("$dir/suite.json",json_encode(['root'=>$dir,'database'=>'probe_testing','databases'=>['probe_testing'],'workers'=>2,'pools'=>1,
    'memory'=>'512M','ini'=>[],'reuse_postgres'=>false,'parallel_prepare'=>false,'cached_boot'=>false,'fresh'=>[],'limits'=>[],'shared'=>[],'unprepared'=>false,'isolated'=>'process','template'=>null]));
mkdir("$dir/t");
putenv("UNIT_SUITE=$dir/suite.json");
putenv("UNIT_SUITE_TEMP=$dir/t");
foreach ([0,1] as $i) touch("$dir/$i.lock");
putenv("UNIT_OCTANE_DIR=$dir");
putenv('UNIT_OCTANE_WORKERS=2');
putenv('UNIT_OCTANE_NAMED=1');
putenv('UNIT_OCTANE_SOCKETS=1');
function batchProbe(string $dir,string $binary,string $boot,int $id,bool $reuse): bool {
    $batches = [['index'=>$id,'binary'=>$binary,'bindings'=>dirname($binary).'/bindings.php','reuse'=>$reuse],false];
    return PestRustUnit\runPoolBatches($dir,2,static function () use (&$batches) { return array_shift($batches); },$dir.'/'.$boot);
}
if (!batchProbe($dir,$argv[2],'named.php',0,false)) exit(2);
if (!batchProbe($dir,$argv[2],'batches.php',1,true)) exit(3);
putenv('LATE_FAILURE=1');
if (batchProbe($dir,$argv[2],'batches.php',2,true)) exit(4);
putenv('LATE_FAILURE');
if (!batchProbe($dir,$argv[2],'batches.php',3,true)) exit(5);
if (glob("$dir/*/*.sock")) exit(6);
PHP
APP_ENV=testing php "$dest/sockets.php" "$dest" "$binary" > "$dest/sockets.log" 2>&1 || { cat "$dest/sockets.log"; exit 1; }
test "$(grep -c '5 passed; 0 failed' "$dest/sockets.log")" -eq 4
echo "Verified socket isolation, fresh exec, shutdown failure and recovery"

# The teardown runs after the test body. The application can still call a closure of the test there,
# and an error in one must fail the case, as in Pest. These closures write to a variable of the test,
# read its object or assert, so that Rust runs them.
cat > "$dest/late-context.php" <<'PHP'
<?php
return static function ($app) {
    $test = new class { public array $seen = []; public ?Closure $late = null; };
    return new PestRustUnit\OctaneCase($test,static function () use ($app,$test) {
        $app->bind('teardown',static fn() => new stdClass);
        $app->make('teardown');
        $result = $test->late ? ($test->late)(20) : null;
        $line = json_encode([$test->seen,$result])."\n";
        file_put_contents(getenv('UNIT_LARAVEL_ROOT').'/late',$line,FILE_APPEND|LOCK_EX);
    });
};
PHP
cat > "$dest/late.php" <<'PHP'
<?php
test('resolving callback',function () {
    $resolved = [];
    app()->beforeResolving(function (string $abstract) use (&$resolved): void { $resolved[] = $abstract; });
    app()->bind('body',fn() => new stdClass);
    app()->make('body');
    expect($resolved)->toBe(['body']);
});
test('test object and captured handle',function () {
    $extra = new ArrayObject([22]);
    $calls = [];
    $this->late = function (int $n) use (&$calls,$extra): int { $calls[] = $n; return $n + $extra[0]; };
    app()->beforeResolving('teardown',function (string $abstract) use (&$calls) {
        $calls[] = $abstract;
        $this->seen[] = $abstract;
    });
    expect($calls)->toBe([]);
});
PHP
cat > "$dest/late-bad.php" <<'PHP'
<?php
test('exception in the teardown',function () {
    $calls = 0;
    app()->beforeResolving('teardown',function () use (&$calls) { ++$calls; throw new DomainException('late exception'); });
    expect($calls)->toBe(0);
});
test('assertion in the teardown',function () {
    app()->beforeResolving('teardown',function (string $abstract) { expect($abstract)->toBe('other'); });
    expect(true)->toBeTrue();
});
test('assertion in the body',function () {
    app()->beforeResolving('body',function (string $abstract) { expect($abstract)->toBe('other'); });
    app()->bind('body',fn() => new stdClass);
    app()->make('body');
    expect(true)->toBeTrue();
});
test('clean next task',function () { expect($this->seen)->toBe([]); });
PHP
for suite in late late-bad; do
    php migration/unit-batch.php "$dest/built-$suite" "$dest/$suite.php"
    rustc --test --edition=2021 -D warnings "$dest/built-$suite/tests.rs" -o "$dest/built-$suite/run" &
done
wait
export UNIT_OCTANE_CONTEXT="$dest/late-context.php"
for mode in isolated reuse batch; do
    case $mode in
        isolated) run=("${runner[@]}" 1);;
        reuse) run=("${runner[@]}" 1 --reuse);;
        batch) run=("${batches[@]}");;
    esac
    : > "$dest/late"
    "${run[@]}" "$dest/built-late/run" > "$dest/late.log" 2>&1 || { cat "$dest/late.log"; exit 1; }
    grep -q '2 passed; 0 failed' "$dest/late.log"
    grep -qxF '[["teardown"],42]' "$dest/late"
    if "${run[@]}" "$dest/built-late-bad/run" > "$dest/late-bad.log" 2>&1; then exit 1; fi
    grep -q '1 passed; 3 failed' "$dest/late-bad.log"
    grep -q 'late exception' "$dest/late-bad.log"
    grep -q 'toBe at PHP line 8' "$dest/late-bad.log"
    grep -q 'toBe at PHP line 12' "$dest/late-bad.log"
done
echo "Verified closures of a test called by its teardown"
