<?php
declare(strict_types=1);

namespace PestRustUnit;

use PHPUnit\Event\Facade;
use PHPUnit\Event\Test\Errored;
use PHPUnit\Event\Test\ErroredSubscriber;
use PHPUnit\Event\Test\Failed;
use PHPUnit\Event\Test\FailedSubscriber;
use PHPUnit\Framework\TestCase;

// [translate] untranslated = "php": a test that has no translation runs whole in PHP, in the same processes and
// databases as the others. PHPUnit's TestCase::run() runs it, with Pest's own class of the file: the hooks, the
// data sets and the expected exceptions are theirs.
final class WholeTest
{
    private static array $classes = []; // test file => its class
    private static array $alone = []; // the files whose test case makes its application itself
    public static string $failure = '';

    // Null when it passes, why it was skipped, or a list with why it failed. $row: the name of its row, or ''.
    // $count: the rows of its data set when it was translated.
    public static function run(string $test, string $row, int $count): string|array|null
    {
        $file = Suite::currentTest();
        self::prepare();
        $case = self::make($file,$test,$row,$count);
        if (isset(self::$alone[$file])) Suite::forgetCachedBoot();
        self::$failure = '';
        $level = ob_get_level();
        try {
            Suite::readyDatabases($case::class,\Closure::bind(function ($callback) { $this->beforeApplicationDestroyed($callback); },$case,$case));
            try {
                TestClass::around($case,'beforeClass');
            } catch (\PHPUnit\Framework\SkippedTest|\PHPUnit\Framework\IncompleteTest $skip) {
                return $skip->getMessage() ?: 'Skipped by class setup';
            }
            try {
                $case->run();
            } finally {
                TestClass::around($case,'afterClass');
            }
        } finally {
            while (ob_get_level()>$level) ob_end_clean();
        }
        $status = $case->status();
        if ($status->isSkipped() || $status->isIncomplete()) return $status->message() ?: 'Skipped by source';
        if ($status->isFailure() || $status->isError()) return [mb_scrub(trim(self::$failure ?: $status->message() ?: 'The test failed'))];
        if (self::$failure!=='') return [mb_scrub(self::$failure)];
        // What it said by other means, such as a method without a test: PHPUnit does not run it.
        if (!$status->isSuccess()) return ['PHPUnit did not run the test'];
        // PHPUnit emits risky events without changing status. Check its assertion
        // rules directly: Laravel also removes the pool's handlers on first teardown.
        $count = $case->numberOfAssertionsPerformed();
        if ($case->doesNotPerformAssertions()) {
            if ($count>0) return ['Risky: unexpected assertions'];
        } elseif ($count===0 && \PHPUnit\TextUI\Configuration\Registry::get()->reportUselessTests()) {
            return ['Risky: This test did not perform any assertions'];
        }
        return null;
    }

    private static function prepare(): void
    {
        static $ready = false;
        if ($ready) return;

        // What Pest\Kernel::boot() does, with the output of the errors that end the process, and without the classes and the files that Suite::loadContexts() has loaded.
        $container = \Pest\Support\Container::getInstance();
        $container->add(\Pest\TestSuite::class,\Pest\TestSuite::getInstance())->add(\Symfony\Component\Console\Input\InputInterface::class,new \Symfony\Component\Console\Input\ArrayInput([]))
            ->add(\Symfony\Component\Console\Output\OutputInterface::class,new \Symfony\Component\Console\Output\StreamOutput(STDERR))->add(\Pest\Support\Container::class,$container);
        foreach ((new \ReflectionClassConstant(\Pest\Kernel::class,'BOOTSTRAPPERS'))->getValue() as $bootstrapper)
            if (!in_array($bootstrapper,[\Pest\Bootstrappers\BootOverrides::class,\Pest\Bootstrappers\BootFiles::class],true)) $container->get($bootstrapper)->boot();
        // The plugins, such as the one of covers() and mutates().
        \Pest\Plugins\Actions\CallsBoot::execute();
        $events = Facade::instance();
        $events->registerSubscribers(new class implements FailedSubscriber {
            public function notify(Failed $event): void { WholeTest::$failure = $event->throwable()->asString(); }
        },new class implements ErroredSubscriber {
            public function notify(Errored $event): void { WholeTest::$failure = $event->throwable()->asString(); }
        });
        // Until then PHPUnit keeps every event in memory.
        $events->seal();
        $ready = true;
    }

    private static function make(string $file, string $test, string $row, int $count): TestCase
    {
        $path = Suite::root().'/'.$file;
        $class = Suite::loadContexts()[$file] ?? null;
        if ($class!==null && class_exists($class) && TestClass::has($class)) {
            $case = TestClass::make($class,$test.($row==='' ? '' : " with data set $row"));
            // Its rows are of its providers.
            $given = PestRows::row(PestRows::ofMethod($class,$case->name()),$row,$count,$test,$file);
            if ($row!=='') $case->setData($row[0]==='#' ? (int)substr($row,1) : substr($row,1,-1),$given);
            return $case;
        }
        $of = self::load($file) ?? throw new \RuntimeException("Pest has no tests in $file");
        $method = \Pest\TestSuite::getInstance()->tests->get($path)->methods[$test] ?? throw new \RuntimeException("Pest has no test \"$test\"");
        $case = new $of(\Pest\Support\Str::evaluable($test));
        $given = PestRows::row(PestRows::of($path,$test),$row,$count,$test,$file);
        if ($row!=='') $case->setData($row,$given);
        // Pest 4 fills the object when it filters its tests, and Pest 3, when it makes it.
        if (method_exists($case,'__initializeTestCase')) $case->__initializeTestCase();
        return $case;
    }

    // Loads a Pest file once in each process. Its tests boot as the others, and
    // share the template.
    public static function load(string $file): ?string
    {
        if (array_key_exists($file,self::$classes)) return self::$classes[$file];
        $path = Suite::root().'/'.$file;
        // One with Tests\CreatesApplication boots by itself: PHP does not take the method from two traits.
        $own = $artisan = false;
        $tests = \Pest\TestSuite::getInstance()->tests;
        foreach ((new \ReflectionProperty($tests,'uses'))->getValue($tests) as $folder=>[$types])
            if ($path===$folder || str_starts_with($path,$folder.'/')) {
                $own = $own || array_any($types,static fn($type)=>trait_exists($type) && method_exists($type,'createApplication'));
                $artisan = $artisan || array_any($types,Suite::ownArtisan(...));
            }
        // Pest keeps it when the object goes, and makes the class of the file later.
        $traits = [...($own ? [] : [BootsFromSuite::class]),...($artisan ? [] : [UsesTemplateCopy::class])];
        if ($traits) (new \Pest\PendingCalls\UsesCall($path,$traits))->in($path);
        if ($own) self::$alone[$file] = true;
        return self::$classes[$file] = PestRows::load(Suite::root(),$file);
    }

    // Whether it is one of those classes.
    public static function has(string $class): bool
    {
        return in_array($class,self::$classes,true);
    }
}
