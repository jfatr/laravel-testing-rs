#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export AUTOLOAD_PATH="${1:?Supply an absolute Composer autoload path with Laravel, PHPUnit and Mockery}"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
require getenv('AUTOLOAD_PATH');
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Foundation\Testing\TestCase;
use Illuminate\Container\Container;
class SampleSeeder extends \Illuminate\Database\Seeder {
    public function run(): int { return 73; }
}
$context = new class('testCommand') extends TestCase {
    public function seeder(): SampleSeeder { return new SampleSeeder(); }
    public function prepare(): void {
        $this->app = new Container();
        $kernel = Mockery::mock(Kernel::class);
        $kernel->shouldReceive('call')->once()->andReturnUsing(function ($command,$params,$output) {
            if ($command==='demo:missing') throw new \RuntimeException('missing record');
            $output->writeln('processed 4 records');
            return $command === 'demo:fail' ? 3 : 0;
        });
        $this->app->instance(Kernel::class,$kernel);
    }
};
$context->prepare();
return $context;
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use Symfony\Component\Console\Command\Command;
use Illuminate\Testing\PendingCommand as Pending;
function wrappedCommand($test): Pending { return $test->artisan('demo:fail'); }
test('helper with a typed pending command',function () {
    wrappedCommand($this)->assertFailed();
});
test('output with no status assertion',function () {
    $this->artisan('demo:ok')->expectsOutputToContain('4 records');
});
test('successful',function () {
    $this->artisan('demo:ok')->expectsOutputToContain('4 records')->assertSuccessful();
});
test('assertion returned by a closure',function () {
    $sweep = fn() => $this->artisan('demo:sweep')->assertSuccessful();
    $sweep();
    expect(1)->toBe(1);
});
test('explicit run returns the checked code without a second invocation',function () {
    $code = $this->artisan('demo:fail')->assertFailed()->run();
    expect($code)->toBe(3);
});
test('stored command with explicit run',function () {
    $cmd = $this->artisan('demo:ok');
    $cmd->assertSuccessful()->run();
});
test('discarded command throws within the assertion scope',function () {
    $this->expectException(RuntimeException::class);
    $this->artisan('demo:missing');
});
test('invoke a resolved Laravel seeder',function () {
    $this->artisan("demo:seed")->assertSuccessful();
    $seed = $this->seeder();
    expect($seed())->toBe(73);
});
test('explicit code',function () {
    $this->artisan('demo:fail')->assertExitCode(3);
});
test('wrapped command',function () {
    $run = fn() => $this->artisan('demo:fail');
    $run()->assertExitCode(3);
});
test('failed',function () {
    $this->artisan('demo:fail')->assertFailed();
});
test('unexpected code',function () {
    $this->artisan('demo:ok')->assertNotExitCode(Command::FAILURE);
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite example
"$dest/example/run"
sed -e 's/\$cmd->assertSuccessful/\$cmd->assertFailed/' -e 's/toBe(3)/toBe(4)/' -e 's/demo:sweep/demo:fail/' -e 's/4 records/5 records/' -e 's/assertExitCode(3)/assertExitCode(2)/' "$dest/example.php" > "$dest/bad.php"
compile_suite bad
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '5 passed; 7 failed' "$dest/log"
# Both status and output are wrong. Laravel must report the status first.
cat > "$dest/both.php" <<'PHP'
<?php
test('status comes first',function () {
    $this->artisan('demo:fail')
        ->expectsOutputToContain('missing')
        ->assertSuccessful();
});
PHP
compile_suite both
if "$dest/both/run" > "$dest/both.log" 2>&1; then exit 1; fi
grep -q 'Expected status code 0 but received 3' "$dest/both.log"
