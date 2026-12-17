#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="${1:?Supply an absolute Composer autoload path with Mockery installed}"
cat > "$dest/example.php" <<'PHP'
<?php
use Mockery as M;
test('checks calls when the case ends', function () {
    $counter = M::mock();
    $counter->shouldReceive('next')->once()->with(M::type('int'))->andReturn(42);
    $counter->shouldNotReceive('reset');
    expect($counter->next(1))->toBe(42);
});
PHP
php migration/unit.php "$dest/example.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
UNIT_REPORT_MOCKERY=1 "$dest/out/run" 2>"$dest/count"
grep -qx "Mockery expectations: 2" "$dest/count"
# The Rust assertion still passes but the unfulfilled expectation must fail.
sed 's/once()/twice()/' "$dest/example.php" > "$dest/mutant.php"
php migration/unit.php "$dest/mutant.php" "$dest/bad"
rustc --edition 2021 --test -D warnings "$dest/bad/tests.rs" -o "$dest/bad/run"
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'InvalidCountException' "$dest/log"
grep -q '1 failed' "$dest/log"
cat > "$dest/spy.php" <<'PHP'
<?php
use Mockery as M;
test('spy receives the expected arguments', function () {
    $counter = M::spy();
    $counter->next(3);
    $counter->shouldHaveReceived('next')->once()->with(3);
    $counter->shouldNotHaveReceived('reset');
});
PHP
php migration/unit.php "$dest/spy.php" "$dest/spy"
rustc --edition 2021 --test -D warnings "$dest/spy/tests.rs" -o "$dest/spy/run"
"$dest/spy/run"
sed "s/with(3)/with(8)/" "$dest/spy.php" > "$dest/mismatch.php"
php migration/unit.php "$dest/mismatch.php" "$dest/mismatch"
rustc --edition 2021 --test -D warnings "$dest/mismatch/tests.rs" -o "$dest/mismatch/run"
if "$dest/mismatch/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '1 failed' "$dest/log"
cat > "$dest/boot.php" <<'PHP'
<?php
namespace App;
require getenv('AUTOLOAD_PATH');
interface SampleOutputs {
    public function quote(int $id,array &$totals,array &$keys): int;
}
PHP
export AUTOLOAD_PATH="$UNIT_BOOTSTRAP" UNIT_BOOTSTRAP="$dest/boot.php"
cat > "$dest/outputs.php" <<'PHP'
<?php
use App\SampleOutputs;
test('output parameters',function(){
    $mock=Mockery::mock(SampleOutputs::class);
    $net=5;
    $mock->shouldReceive('quote')->once()->andReturnUsing(function(int $id,array &$totals,array &$keys) use ($net){
        $totals['net']=$net;
        $keys=[$id];
        return $id+1;
    });
    $driver=new class {
        public function run(SampleOutputs $mock): array {
            $totals=['old'=>7];
            $keys=[];
            $result=$mock->quote(9,$totals,$keys);
            return [$result,$totals,$keys];
        }
    };
    expect($driver->run($mock))->toBe([10,['old'=>7,'net'=>5],[9]]);
});
PHP
php migration/unit.php "$dest/outputs.php" "$dest/outputs" || { cat "$dest/outputs/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/outputs/tests.rs" -o "$dest/outputs/run"
"$dest/outputs/run"
# Mockery uses LegacyMockInterface when the mocked type already defines allows().
cat > "$dest/legacy-boot.php" <<'PHP'
<?php
namespace App;
require getenv('MOCK_AUTOLOAD');
class ColumnPolicy {
    public function allows(string $column): bool { return false; }
}
PHP
cat > "$dest/legacy.php" <<'PHP'
<?php
use App\ColumnPolicy;
use Mockery as M;
test('a policy has its own allows method', function () {
    $policy = M::mock(ColumnPolicy::class);
    $policy->shouldReceive('allows')->once()->with('price')->andReturnTrue();
    expect($policy->allows('price'))->toBeTrue();
});
PHP
php migration/unit.php "$dest/legacy.php" "$dest/legacy"
rustc --edition 2021 --test -D warnings "$dest/legacy/tests.rs" -o "$dest/legacy/run"
MOCK_AUTOLOAD="$1" UNIT_BOOTSTRAP="$dest/legacy-boot.php" "$dest/legacy/run"
