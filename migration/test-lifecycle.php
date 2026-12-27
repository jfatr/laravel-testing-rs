<?php
declare(strict_types=1);

// Compare PHPUnit's own lifecycle with the PHP side of a translated case.
// Run in a separate process, with no Laravel application or database.
namespace PestRustUnit;

use Pest\TestSuite;
use PHPUnit\Framework\Attributes\{After,Before};
use PHPUnit\Framework\{IncompleteTest,SkippedTest,TestCase};

require $argv[1] ?? __DIR__.'/../baseline/vendor/autoload.php';
require __DIR__.'/runner/lifecycle.php';

// The compatibility jobs install only PHPUnit. Supply the two Pest fields
// the trait uses, leaving hook discovery and all assertions to real PHPUnit.
if (!class_exists(TestSuite::class)) {
    final class SuiteFields
    {
        public ?TestCase $test = null;
        public array $uses = [];
        public self $tests;
        public static function getInstance(): self
        {
            static $instance = new self;
            $instance->tests = $instance;
            return $instance;
        }
    }
    class_alias(SuiteFields::class,TestSuite::class);
}

final class Suite
{
    public static function root(): string { return __DIR__; }
    public static function hook(string $name): null { return null; }
    public static function readyDatabases(string $class, \Closure $beforeDestroy): void {}
}
function secondary(\Throwable $error): void {}

abstract class Probe extends TestCase
{
    public static array $faults = [];

    public function step(string $phase): void
    {
        match (self::$faults[$phase] ?? null) {
            'failure' => self::fail($phase),
            'exception' => throw new \RuntimeException($phase),
            'assertion' => throw new \AssertionError($phase),
            'skip' => self::markTestSkipped($phase),
            'incomplete' => self::markTestIncomplete($phase),
            default => null,
        };
    }

    #[Before(1)] public function early(): void { $this->step('before'); }
    protected function setUp(): void { $this->step('setup'); }
    #[Before(-1)] public function late(): void { $this->step('resume'); }
    protected function assertPreConditions(): void { $this->step('pre'); }
    public function testBody(): void
    {
        self::assertTrue(true);
        switch (self::$faults['expect'] ?? null) {
            case 'mock':
                $this->createMock(\Countable::class)->expects(self::once())->method('count');
                break;
            case 'output': $this->expectOutputString('missing'); break;
            case 'regex': $this->expectOutputRegex('/missing/'); break;
            case 'openBuffer': ob_start(); break;
            case 'closedBuffer': ob_end_clean(); break;
            case 'nestedBuffer':
                $this->expectOutputString('missing');
                ob_start();
                break;
            case 'log': $this->expectErrorLog(); break;
            case 'exception': $this->expectException(\RuntimeException::class); break;
            case 'deprecation': $this->expectUserDeprecationMessage('missing'); break;
        }
    }
    protected function assertPostConditions(): void { $this->step('post'); }
    #[After(1)] public function cleanup(): void { $this->step('after'); }
    protected function tearDown(): void { $this->step('down'); }
    #[After(-1)] public function finish(): void { $this->step('finish'); }
}

final class NativeProbe extends Probe
{
    protected function setUp(): void
    {
        parent::setUp();
        $this->step('fileSetup');
    }

    protected function tearDown(): void
    {
        try { $this->step('global'); }
        finally { parent::tearDown(); }
    }
}

final class TranslatedProbe extends Probe
{
    use FeatureLifecycle;
}

function nativeResult(): string
{
    $test = new NativeProbe('testBody');
    try {
        if (method_exists($test,'runLifecycle')) $test->runLifecycle();
        else $test->runBare();
    } catch (\Throwable $error) {
        if ($test->status()->isUnknown()) throw $error;
    }
    $status = $test->status();
    if ($status->isFailure() || $status->isError()) return 'FAIL';
    if ($status->isIncomplete() || $status->isSkipped()) return 'SKIP';
    if (!$status->isSuccess()) throw new \LogicException('Unknown PHPUnit status');
    return 'PASS';
}

function translatedResult(): string
{
    $test = new TranslatedProbe('testBody');
    try {
        $test->laravelTestingRsOpen('probe.php');
        // Rust reports a file beforeEach skip by closing without the pre frame.
        $passed = $test->laravelTestingRsFeatureSkipReason===null && !isset(Probe::$faults['fileSetup']);
        try {
            if ($passed) {
                $test->laravelTestingRsBeforeBody();
                $test->testBody();
            }
        } catch (SkippedTest|IncompleteTest) {
            $passed = false;
        } catch (\Throwable $error) {
            $test->laravelTestingRsClose($error);
        }
        $test->laravelTestingRsClose(passed:$passed,skipped:isset(Probe::$faults['fileSetup']));
        return $passed ? 'PASS' : 'SKIP';
    } catch (SkippedTest|IncompleteTest) {
        return 'SKIP';
    } catch (\Throwable) {
        return 'FAIL';
    }
}

(new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','--no-configuration']);
$repository = TestSuite::getInstance(__DIR__,'tests')->tests;
(new \ReflectionProperty($repository,'uses'))->setValue($repository,[
    __DIR__ => [[],[],[2=>[function () { $this->step('global'); }]]],
]);
$phases = ['before','setup','resume','pre','post','after','global','down','finish'];
$faults = ['failure','exception','assertion','skip','incomplete'];
$cases = [[],['fileSetup'=>'skip']];
foreach ($faults as $fault) $cases[] = ['fileSetup'=>'skip','resume'=>$fault];
foreach ($phases as $i=>$phase) {
    foreach ($faults as $fault) {
        $cases[] = [$phase=>$fault];
        foreach (array_slice($phases,$i+1) as $later) {
            foreach ($faults as $other) $cases[] = [$phase=>$fault,$later=>$other];
        }
    }
}
$expectations = ['mock','output','regex','openBuffer','closedBuffer','nestedBuffer','exception','deprecation'];
if (method_exists(Probe::class,'expectErrorLog')) $expectations[] = 'log';
foreach ($expectations as $expectation) {
    $cases[] = ['expect'=>$expectation];
    foreach (['post','after','global','down','finish'] as $phase) {
        foreach ($faults as $fault) $cases[] = ['expect'=>$expectation,$phase=>$fault];
    }
}
$failed = 0;
foreach ($cases as $case) {
    Probe::$faults = $case;
    $level = ob_get_level();
    $expected = nativeResult();
    $actual = translatedResult();
    if (ob_get_level()!==$level) throw new \LogicException("Unbalanced buffer in ".json_encode($case));
    if ($actual!==$expected) {
        echo json_encode($case)." PHPUnit $expected, runner $actual\n";
        ++$failed;
    }
}
echo count($cases)." lifecycle comparisons, $failed differences\n";
exit((int)($failed>0));
