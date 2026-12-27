#!/usr/bin/env bash
# Compare the real Pest runner with the translated batch, including setup and shutdown.
# Usage: bash migration/verify-conditions.sh [4.7.5|5.0.0|^5]
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --bin cargo-laravel-test
bin=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
version=${1:-^5}
composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
cd app
composer remove --dev phpunit/phpunit --no-interaction --quiet
composer config allow-plugins.pestphp/pest-plugin true
composer require laravel/octane:^2 --no-interaction --quiet
composer require --dev "pestphp/pest:$version" pestphp/pest-plugin-laravel -W --no-interaction --quiet
rm -f tests/Feature/ExampleTest.php tests/Unit/ExampleTest.php
mkdir -p translated tests/Feature
touch local_testing local_testing_test_1
cat >laravel-testing.toml <<EOF
root = "."
tests = "translated"
contexts = "translated/contexts.php"
database = "$PWD/local_testing"
workers = 1
codegen = "llvm"
[env]
DB_CONNECTION = "sqlite"
EOF
cat >tests/Pest.php <<'PHP'
<?php
use PHPUnit\Framework\Attributes\{Before,PreCondition,PostCondition,After};
use Illuminate\Foundation\Testing\RefreshDatabase;

// The contexts loader runs in the same process as these application helpers.
function answers() {}
function typeName() {}
function mode() { return trim(file_get_contents(__DIR__.'/mode')); }
function traceStep($s) { file_put_contents(__DIR__.'/trace',"$s ",FILE_APPEND); }
PHP
cat >app/BodyGuard.php <<'PHP'
<?php
namespace App;
use Countable;
use Illuminate\Support\Facades\DB;
class BodyGuard {
    public static function checkFrame(string $marker) {
        foreach (debug_backtrace() as $frame) {
            if ($frame['function']==='PestRustUnit\\invokeService' && !($frame['args'][1] instanceof \SensitiveParameterValue))
                throw new \RuntimeException('Service argument in trace');
            if ($frame['function']==='PestRustUnit\\dispatch' && is_string($frame['args'][0] ?? null)
                && str_contains($frame['args'][0],$marker)) throw new \RuntimeException('Protocol argument in trace');
        }
    }
    public static function wrapped() { return (object)['guard'=>new self]; }
    public function touch() { traceStep('touch'); }
    public function __destruct() { if (mode()==='guard') config(['probe.guard'=>true]); traceStep('destruct'); }
    public static function bodyMock() {
        $mock = test()->createMock(Countable::class);
        $mock->expects(test()->once())->method('count');
        return $mock;
    }
    public static function abortProbe() {
        if (mode()==='mockedDb') { DB::shouldReceive('table'); return; }
        DB::beginTransaction(); // RefreshDatabase excludes its outer transaction from callbacks.
        DB::afterRollBack(function () {
            traceStep('rollback');
            throw new \RuntimeException('rollback callback ran');
        });
    }
    public static function bufferProbe() {
        if (mode()==='closedBuffer') while (ob_get_level()>0) ob_end_flush();
        if (mode()==='openBuffer') ob_start();
        if (mode()==='printed') echo "body-output-marker\n";
    }
}
PHP
cat >>tests/Pest.php <<'PHP'
abstract class CustomCase extends Tests\TestCase {
    protected function callBeforeApplicationDestroyedCallbacks():void {
        traceStep('destroy');
        parent::callBeforeApplicationDestroyedCallbacks();
    }
}
pest()->extend(CustomCase::class)->in('Custom');
abstract class PlainCase extends Tests\TestCase {
    protected string $closed = 'ticket';
    public function open():string { return $this->closed; }
    public function close():void {}
}
trait ZT { #[Before] public function z():void { traceStep('Z'); } }
trait AT { #[Before] public function a():void { traceStep('A'); } }
abstract class FixtureCase extends Tests\TestCase {
    #[Before(20)] protected function setUp():void {
        traceStep('setup');
        parent::setUp();
        if (in_array(mode(),['setupSkip','setupCleanup'],true)) $this->markTestSkipped('setup');
        if (mode()==='resumeFail') $this->markTestSkipped('setup');
        if (mode()==='pendingIncomplete') $this->markTestIncomplete('setup');
        if (mode()==='balanced') ob_start();
        if (mode()==='double') throw new Exception('original error');
        if (mode()==='exception') $this->expectException(RuntimeException::class);
        if (mode()==='deprecation') $this->expectUserDeprecationMessage('missing');
        if (mode()==='log') $this->expectErrorLog();
        if (mode()==='output') $this->expectOutputString('missing');
        if (mode()==='mock') $this->createMock(Countable::class)->expects($this->once())->method('count');
    }
    #[Before] public function maybeSkip():void {
        if (in_array(mode(),['beforeSkip','pendingIncomplete'],true)) $this->markTestSkipped('before');
    }
    #[Before(-1)] public function resumeProbe():void {
        if (mode()==='fileBeforeFail') traceStep('resumed');
        if (in_array(mode(),['resumeFail','fileBeforeSkip','fileBeforeSkipCleanup'],true)) $this->fail('late before');
    }
    #[PreCondition(10)] public function checkSetup():void {
        traceStep('attribute-pre');
        if (mode()==='preIncomplete') $this->markTestIncomplete('pre');
        if (mode()==='preSkip') $this->markTestSkipped('pre');
    }
    protected function assertPreConditions():void {
        traceStep('pre');
        if (mode()==='pre') $this->assertSame('ready',$this->state ?? null);
    }
    protected function assertPostConditions():void {
        traceStep('post');
        if (mode()==='closedFailure') $this->assertSame(false,$this->closed);
        if (mode()==='empty') $this->assertDatabaseCount('failed_jobs',0);
        if (in_array(mode(),['row','plain','pure'],true)) $this->assertDatabaseHas('failed_jobs',['uuid'=>'probe']);
        if (mode()==='dirty') $this->assertSame('clean',$this->state);
        if (in_array(mode(),['postSkip','incomplete','incompleteCleanup','incompleteAssertion','incompleteNative','incompleteGlobal'],true)) $this->markTestIncomplete('post');
        if (mode()==='skip') $this->assertSame('body',$this->state);
    }
    #[PostCondition] public function checkBody():void {
        traceStep('attribute-post');
        if (mode()==='attribute') $this->assertSame('clean',$this->state);
    }
    #[After(10)] public function beforeCleanup():void {
        traceStep('after');
        if (in_array(mode(),['mockedDb','throwingRollback'],true)) $this->markTestSkipped('aborted hook');
    }
    #[After(20)] protected function tearDown():void {
        traceStep('down');
        if (mode()==='incompleteNative') throw new AssertionError('leftover rows');
        if (mode()==='incompleteAssertion') $this->fail('leftover rows');
        if (mode()==='balanced') ob_end_clean();
        if (in_array(mode(),['incompleteCleanup','preIncomplete'],true)) throw new Exception('secondary');
        parent::tearDown();
        if (mode()==='globalIncomplete') $this->fail('teardown failed');
        if (in_array(mode(),['afterSkip','postSkip'],true)) $this->markTestSkipped('teardown');
        if (mode()==='double') throw new Exception('cleanup error');
    }
}
pest()->extend(FixtureCase::class,RefreshDatabase::class,ZT::class,AT::class)->afterEach(function(){
    traceStep('global');
    if (mode()==='globalIncomplete') $this->markTestIncomplete('global');
    if (mode()==='pendingIncomplete') $this->fail('pending failed');
    if (mode()==='incompleteGlobal') $this->fail('leftover rows');
    if (mode()==='skipFailure' || mode()==='global') $this->assertSame('body',$this->state);
})->in('Feature');
pest()->extend(Tests\TestCase::class)->in('Unit');
pest()->extend(PlainCase::class)->in('Plain');
PHP
cat >tests/Feature/LifecycleTest.php <<'PHP'
<?php
beforeEach(function(){ $this->state='ready'; });
afterEach(function(){ $this->state='clean'; });
test('lifecycle',function(){
    if (trim(file_get_contents(__DIR__.'/../mode'))==='skipFailure') $this->markTestSkipped('cleanup fails');
    if (trim(file_get_contents(__DIR__.'/../mode'))==='skip') $this->markTestSkipped('body');
    $this->state='body';
    Illuminate\Support\Facades\DB::table('failed_jobs')->insert([
        'uuid'=>'probe','connection'=>'local','queue'=>'local','payload'=>'x','exception'=>'x'
    ]);
    expect($this->state)->toBe(trim(file_get_contents(__DIR__.'/../expected')));
});
PHP
# Exercise teardown without a translated afterEach as well.
sed '/^afterEach/d' tests/Feature/LifecycleTest.php >tests/Feature/PlainTest.php
cat >tests/Feature/PureTest.php <<'PHP'
<?php
test('lifecycle',function(){ expect(true)->toBeTrue(); });
PHP
cat >tests/Unit/BareTest.php <<'PHP'
<?php
beforeEach(function(){ $this->state='ready'; });
afterEach(function(){ $this->state='done'; });
test('lifecycle',function(){ expect($this->state)->toBe('ready'); });
PHP
cat >tests/Feature/SetupTest.php <<'PHP'
<?php
afterEach(function(){ expect($this->state ?? 'missing')->toBe('body'); });
test('lifecycle',function(){ $this->state='body'; expect($this->state)->toBe('body'); });
PHP
mkdir -p tests/Plain
cat >tests/Plain/ClassTest.php <<'PHP'
<?php
test('lifecycle',function(){ expect($this->open())->toBe('ticket'); });
PHP
cp tests/Feature/PureTest.php tests/Unit/PureTest.php
cat >tests/Feature/GuardTest.php <<'PHP'
<?php
test('lifecycle',function(){ $guard = new App\BodyGuard(); expect($guard)->toBeInstanceOf(App\BodyGuard::class); });
PHP
cat >tests/Feature/WrappedTest.php <<'PHP'
<?php
test('lifecycle',function(){ $wrapper = App\BodyGuard::wrapped(); expect($wrapper)->toBeInstanceOf(stdClass::class); });
PHP
cat >tests/Feature/HeldTest.php <<'PHP'
<?php
afterEach(function(){ $this->guard->touch(); $this->guard=null; });
test('lifecycle',function(){ $this->guard = new App\BodyGuard(); expect($this->guard)->toBeInstanceOf(App\BodyGuard::class); });
PHP
cat >tests/Feature/BufferTest.php <<'PHP'
<?php
test('lifecycle',function(){ App\BodyGuard::bufferProbe(); expect(true)->toBeTrue(); });
PHP
cat >tests/Feature/FrameTest.php <<'PHP'
<?php
test('lifecycle',function(){ App\BodyGuard::checkFrame('trace-marker'); expect(true)->toBeTrue(); });
PHP
cat >tests/Feature/OpenTest.php <<'PHP'
<?php
test('lifecycle',function(){ ob_start(); expect(true)->toBeTrue(); });
PHP
cat >tests/Feature/ClosedFailureTest.php <<'PHP'
<?php
beforeEach(function(){ $this->closed=true; });
test('lifecycle',function(){ expect($this->closed)->toBeTrue(); });
PHP
cat >tests/Feature/ClosedTest.php <<'PHP'
<?php
beforeEach(function(){ $this->closed=true; $this->pendingSkip='ticket'; $this->afterStarted=true; });
test('lifecycle',function(){ expect($this->closed)->toBeTrue(); });
PHP
cat >tests/Unit/MockTest.php <<'PHP'
<?php
afterEach(function(){ $this->counter->count(); });
test('lifecycle',function(){ $this->counter=App\BodyGuard::bodyMock(); expect(true)->toBeTrue(); });
PHP
mkdir -p tests/Custom
cp tests/Feature/PureTest.php tests/Custom/PureTest.php
cat >app/Meter.php <<'PHP'
<?php
namespace App;
class Meter {
    public function __construct(private string $name) {}
    public function name():string { return $this->name; }
    public function stop():void { traceStep('stop-'.$this->name); }
    public function __destruct() {}
}
PHP
cat >tests/Unit/MeterTest.php <<'PHP'
<?php
use App\Meter;
$meters = [];
$make = function (string $name) use (&$meters): Meter {
    $m = new Meter($name);
    $meters[] = $m;
    return $m;
};
afterEach(function () use (&$meters) {
    foreach ($meters as $m) { $m->stop(); }
});
test('lifecycle', function () use ($make) { expect($make('a')->name())->toBe('a'); });
PHP
sed '/__destruct/d;s/Meter/PlainMeter/g' app/Meter.php >app/PlainMeter.php
sed 's/Meter/PlainMeter/g' tests/Unit/MeterTest.php >tests/Unit/PlainMeterTest.php
cat >tests/Feature/FileBeforeSkipTest.php <<'PHP'
<?php
beforeEach(fn() => $this->markTestSkipped());
test('lifecycle', fn() => expect(true)->toBeTrue());
PHP
cat >tests/Feature/AbortTest.php <<'PHP'
<?php
test('lifecycle', function(){ App\BodyGuard::abortProbe(); expect(true)->toBeTrue(); });
PHP
cat >tests/Feature/SetupFailureTest.php <<'PHP'
<?php
beforeEach(fn() => expect(true)->toBeFalse());
afterEach(function(){ $this->clean=true; });
test('lifecycle', fn() => expect(true)->toBeTrue());
PHP
sed 's/expect(true)->toBeFalse()/$this->markTestSkipped()/' tests/Feature/SetupFailureTest.php >tests/Feature/SetupSkipTest.php
cat >tests/Unit/FileSkipTest.php <<'PHP'
<?php
afterEach(fn() => $this->markTestSkipped());
test('lifecycle', fn() => expect(true)->toBeTrue());
PHP
sed '/^contexts =/d' laravel-testing.toml >unmapped.toml
failed=0
for mode in mockedDb throwingRollback fileBeforeFail fileBeforeSkipCleanup fileBeforeSkip unmapped postSkip fileSkip globalIncomplete resumeFail pendingIncomplete incompleteAssertion incompleteNative incompleteGlobal meter plainMeter custom frame directBuffer preIncomplete closedFailure wrapped held guard closedBuffer openBuffer balanced printed incompleteCleanup bodyMock closed class rustOnly row empty pre dirty skip beforeSkip setupSkip incomplete double fail global skipFailure mock exception deprecation log output plain pure bare attribute preSkip afterSkip setupCleanup; do
    file=tests/Feature/LifecycleTest.php
    if [[ $mode == plain ]]; then file=tests/Feature/PlainTest.php; fi
    if [[ $mode == pure ]]; then file=tests/Feature/PureTest.php; fi
    if [[ $mode == bare ]]; then file=tests/Unit/BareTest.php; fi
    if [[ $mode == setupCleanup ]]; then file=tests/Feature/SetupTest.php; fi
    case "$mode" in
        meter) file=tests/Unit/MeterTest.php ;;
        plainMeter) file=tests/Unit/PlainMeterTest.php ;;
        custom) file=tests/Custom/PureTest.php ;;
        wrapped) file=tests/Feature/WrappedTest.php ;;
        held) file=tests/Feature/HeldTest.php ;;
        guard) file=tests/Feature/GuardTest.php ;;
        closedBuffer|openBuffer|balanced|printed) file=tests/Feature/BufferTest.php ;;
        frame) file=tests/Feature/FrameTest.php ;;
        directBuffer) file=tests/Feature/OpenTest.php ;;
        closedFailure) file=tests/Feature/ClosedFailureTest.php ;;
        closed) file=tests/Feature/ClosedTest.php ;;
        class) file=tests/Plain/ClassTest.php ;;
        bodyMock) file=tests/Unit/MockTest.php ;;
        mockedDb|throwingRollback) file=tests/Feature/AbortTest.php ;;
        fileBeforeFail) file=tests/Feature/SetupFailureTest.php ;;
        fileBeforeSkipCleanup) file=tests/Feature/SetupSkipTest.php ;;
        fileBeforeSkip) file=tests/Feature/FileBeforeSkipTest.php ;;
        fileSkip) file=tests/Unit/FileSkipTest.php ;;
        unmapped|rustOnly) file=tests/Unit/PureTest.php ;;
    esac
    echo "$mode" >tests/mode
    echo body >tests/expected
    if [[ $mode == fail ]]; then echo wrong >tests/expected; fi
    for runner in pest rust; do
        : >tests/trace
        status=0
        if [[ $runner == pest ]]; then
            vendor/bin/pest "$file" >"$mode.pest" 2>&1 || status=$?
        else
            config=laravel-testing.toml
            if [[ $mode == unmapped ]]; then config=unmapped.toml; fi
            UNIT_PROFILE_CASES=1 "$bin" laravel-test suite test --config "$config" "$file" >"$mode.rust" 2>&1 || status=$?
        fi
        echo "$mode $runner $status $(cat tests/trace)"
        if [[ $runner == pest ]]; then
            expected=$((status!=0))
            cp tests/trace tests/oracle
        else
            case "$mode" in
                preIncomplete|incompleteCleanup|skip|beforeSkip|setupSkip|incomplete|preSkip) result=SKIP ;;
                mockedDb|throwingRollback|postSkip|fileBeforeSkipCleanup|fileBeforeSkip|fileSkip|globalIncomplete|resumeFail|pendingIncomplete|incompleteAssertion|incompleteNative|incompleteGlobal|afterSkip) if ((expected)); then result=FAIL; else result=SKIP; fi ;;
                fileBeforeFail|closedFailure|bodyMock|empty|dirty|double|fail|skipFailure|mock|exception|deprecation|log|output|pure|attribute|setupCleanup) result=FAIL ;;
                *) result=PASS ;;
            esac
            if [[ $((status!=0)) != "$expected" ]] || ! cmp -s tests/trace tests/oracle ||
                ! grep -q "^$result .* $file: lifecycle" "$mode.rust"; then
                cat "$mode.pest" "$mode.rust"
                failed=1
            fi
        fi
    done
done
grep -q 'PHP: Exception: original error' double.rust
grep -q 'cleanup error' double.rust
if grep -q '^PROFILE ' rustOnly.rust; then echo 'Plain Rust case started PHP'; failed=1; fi
grep -q body-output-marker printed.rust
grep -q 'Application::for_body()' translated/Feature/FrameTest.rs
grep -q 'Application::for_setup()' translated/Feature/PlainTest.rs
# Both bodies are pure Rust. Only the fixture map brings them to the PHP
# worker, where the skipped Before leaves state for the next postcondition.
cat >>tests/Pest.php <<'PHP'
abstract class SkipCase extends Tests\TestCase {
    public static bool $left = false;
    #[Before] public function leaveState():void {
        self::$left = true;
        $this->markTestSkipped('left state');
    }
}
abstract class CheckCase extends Tests\TestCase {
    #[PostCondition] public function checkState():void {
        $this->assertFalse(SkipCase::$left,'state from skipped hook');
    }
}
pest()->extend(CheckCase::class)->in('Replay/CheckTest.php');
pest()->extend(SkipCase::class)->in('Replay/SkipTest.php');
PHP
mkdir -p tests/Replay
echo "<?php test('checks state', fn() => expect(true)->toBeTrue());" >tests/Replay/CheckTest.php
echo "<?php test('leaves state', fn() => expect(true)->toBeTrue());" >tests/Replay/SkipTest.php
# Seed 2 reverses the two files. The check passes alone, so bisect must
# replay the recorded skip to reproduce the failure.
if "$bin" laravel-test suite test tests/Replay --output replay --shuffle --seed 2 --workers 1 >order.log 2>&1; then
    cat order.log
    exit 1
fi
grep -q '^SKIP .* tests/Replay/SkipTest.php: leaves state' order.log
grep -q '^FAIL .* tests/Replay/CheckTest.php: checks state' order.log
grep -Fq 'PHPUnit\Framework\ExpectationFailedException' order.log
records=(replay/orders/*.json)
[[ ${#records[@]} -eq 1 ]]
record=${records[0]}
php -r '
    $run = json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
    $process = $run["workers"][1][0];
    if ($run["seed"]!==2 || $process["cases"]!==["case_f1_0","case_f0_0"] ||
        $run["passed"]!==[] || $run["failed"]!==[[$process["batch"],"case_f0_0"]]) exit(1);
' "$record"
"$bin" laravel-test suite bisect 'checks state' --output replay --order "$record" >bisect.log 2>&1 || { cat bisect.log; exit 1; }
grep -F 'tests/Replay/CheckTest.php: checks state fails after tests/Replay/SkipTest.php: leaves state' bisect.log
exit "$failed"
