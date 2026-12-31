<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Foundation\Testing\CachedState;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Foundation\Testing\Concerns\InteractsWithConsole;
use Pest\TestSuite;
use PHPUnit\Event\Facade as PHPUnitEvents;
use PHPUnit\Metadata\Api\HookMethods;

trait BootsFromSuite
{
    private bool $laravelTestingRsBooted = false;

    // A shared batch boots each case's application from the configuration and
    // routes the pool compiled once. A test that reboots gets a normal boot.
    // The project's own createApplication() always runs.
    public function createApplication(): \Illuminate\Foundation\Application
    {
        $cached = !$this->laravelTestingRsBooted && Suite::$sharedBatch && Suite::config()['cached_boot'];
        if ($cached) Suite::useCachedBoot();
        elseif ($this->laravelTestingRsBooted) Suite::forgetCachedBoot();
        $this->laravelTestingRsBooted = true;
        Suite::noteReads(false);
        // With a cached configuration and the WithCachedConfig trait, Laravel replaces the suite's
        // resolver before the application boots. Hide it until then.
        $config = CachedState::$cachedConfig;
        if ($cached) CachedState::$cachedConfig = null;
        try {
            $app = parent::createApplication();
        } finally {
            CachedState::$cachedConfig = $config;
        }
        if ($cached) BootScans::finish($app);
        if (Suite::config()['template']!==null) {
            // Providers can register an alias even when the configuration was cached.
            $driver = $app['config']['database.connections.'.$app['config']['database.default'].'.driver'];
            if ((!$cached && $driver==='sqlite') || in_array($driver,['mysql','mariadb'],true)) {
                Suite::pointConnections($app,(string)getenv('TEST_TOKEN'));
            }
        }
        Suite::useConnector($app);
        Suite::withoutLoginWait($app);
        Suite::hook('application')?->__invoke($app);
        Suite::noteReads(true);
        return $app;
    }
}

// Every class of the contexts map uses this trait. Rust reaches the test's
// properties and methods through it, and each case runs between Pest's
// beforeEach and afterEach hooks, as `vendor/bin/pest` runs it.
trait FeatureLifecycle
{
    // $app is not here: before PHP 8.5 a trait cannot widen the protected one Laravel's test case
    // declares. Each generated class does it (contexts.php).
    protected string $laravelTestingRsFeaturePath = '';
    use BootsFromSuite;

    public function laravelTestingRsScenario(): void {}

    // By reference, so that $this->items[$key] = $value reaches the property.
    public function &__get($key)
    {
        if (property_exists($this,$key)) return $this->$key;
        $missing = $this->$key;
        return $missing;
    }

    // Pest test cases keep dynamic properties. isset() and ?? must not
    // reach __get for one that a hook never assigned.
    public function __isset($key): bool
    {
        return isset($this->$key);
    }

    public function __set($key,$value): void
    {
        $this->$key = $value;
    }

    public function __call($method,$args)
    {
        if (!method_exists($this,$method)) throw new \BadMethodCallException($method);
        // The steps of a file with strict_types are in strict.php.
        $strict = str_ends_with(debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS,1)[0]['file'] ?? '','/strict.php');
        return $strict ? $this->$method(...$args) : looseCall($this->$method(...),$args);
    }

    private bool $laravelTestingRsBufferStopped = false;
    private ?\Throwable $laravelTestingRsBodyError = null;
    private ?\Throwable $laravelTestingRsAfterError = null;
    private bool $laravelTestingRsRunTearDown = true;
    private bool $laravelTestingRsClosed = false;
    private ?\Throwable $laravelTestingRsPendingSkip = null;
    private bool $laravelTestingRsResumePending = false;
    private bool $laravelTestingRsAfterStarted = false;
    public ?string $laravelTestingRsFeatureSkipReason = null;

    private static function laravelTestingRsPestHooks(string $path,int $index): array
    {
        if (class_exists(TestClass::class,false) && TestClass::has(static::class)) return [];
        $repository = TestSuite::getInstance()->tests;
        $rules = (new \ReflectionProperty($repository,'uses'))->getValue($repository);
        $file = Suite::root().'/'.$path;
        $result = [];
        foreach ($rules as $path=>[,,$hooks]) {
            if ($file!==$path && !str_starts_with($file,$path.'/')) continue;
            array_push($result,...($hooks[$index] ?? []));
        }
        return $result;
    }

    // Only metadata is shared by the pool. Never retain a test or a bound closure here.
    public static function laravelTestingRsFeaturePlan(): array
    {
        static $plans = [];
        if (isset($plans[static::class])) return $plans[static::class];
        $hooks = (new HookMethods(PHPUnitEvents::emitter()))->hookMethods(static::class);
        $plan = ['before'=>[], 'resume'=>[], 'preCondition'=>[], 'postCondition'=>[], 'after'=>[], 'finish'=>[]];
        foreach (['before','preCondition','postCondition','after'] as $phase) {
            $names = $hooks[$phase]->methodNamesSortedByPriority();
            // Pest overrides both methods without attributes. Older PHPUnit versions also
            // list the inherited attribute. Remove that occurrence, retaining priority zero.
            $default = match ($phase) { 'before'=>'setUp', 'after'=>'tearDown', default=>null };
            if ($default) {
                $positions = array_keys(array_map('strtolower',$names),strtolower($default));
                if (count($positions)>1) {
                    $attribute = $phase==='before' ? \PHPUnit\Framework\Attributes\Before::class : \PHPUnit\Framework\Attributes\After::class;
                    $priority = (new \ReflectionMethod(static::class,$default))->getAttributes($attribute)[0]->newInstance()->priority();
                    unset($names[$positions[$priority>0 || ($priority===0 && $phase==='before') ? 0 : 1]]);
                }
            }
            $part = $phase;
            foreach ($names as $name) {
                $method = new \ReflectionMethod(static::class,$name);
                if ($default && strcasecmp($default,$name)===0) {
                    // The translated file hooks run inside Pest's setUp and tearDown.
                    $part = $phase==='before' ? 'resume' : 'finish';
                } elseif ($method->getDeclaringClass()->name!==\PHPUnit\Framework\TestCase::class) {
                    $plan[$part][] = $method;
                }
            }
        }
        return $plans[static::class] = $plan;
    }

    private static function laravelTestingRsContinueOnSkip(): bool
    {
        $version = \PHPUnit\Runner\Version::id();
        return version_compare($version,str_starts_with($version,'12.') ? '12.5.40' : '13.4.3','<');
    }

    private function laravelTestingRsFeatureHooks(string $phase): void
    {
        foreach (self::laravelTestingRsFeaturePlan()[$phase] as $method) {
            try {
                $method->invoke($this);
            } catch (\PHPUnit\Framework\SkippedTest $skip) {
                // Older PHPUnit continues this list. A later hook can still fail.
                if (!self::laravelTestingRsContinueOnSkip()) throw $skip;
                $this->laravelTestingRsPendingSkip = $skip;
            } catch (\Throwable $error) {
                $this->laravelTestingRsPendingSkip = null;
                throw $error;
            }
        }
        if ($this->laravelTestingRsPendingSkip && !in_array($phase,['before','after'],true)) {
            $skip = $this->laravelTestingRsPendingSkip;
            $this->laravelTestingRsPendingSkip = null;
            throw $skip;
        }
    }

    // Piggyback on the existing context handle. A plain fixture needs no extra round trip.
    public function laravelTestingRsFeaturePhases(): string
    {
        $plan = self::laravelTestingRsFeaturePlan();
        $pre = $this->laravelTestingRsPendingSkip || $plan['resume'] || $plan['preCondition'];
        return ($pre ? 'pre ' : '').'fixture ';
    }

    // Only skip PHP when the class adds nothing to Laravel's standard fixture.
    public static function laravelTestingRsNeedsFixture(string $path): bool
    {
        if (class_exists(TestClass::class,false) && TestClass::has(static::class)) return true;
        if (array_filter(self::laravelTestingRsFeaturePlan()) || self::laravelTestingRsPestHooks($path,1) ||
            self::laravelTestingRsPestHooks($path,2) || Suite::hook('open') || Suite::hook('application')) return true;
        $base = \Illuminate\Foundation\Testing\TestCase::class;
        // Laravel runs some traits specially (RefreshDatabase among them).
        if (array_diff(class_uses_recursive(static::class),class_uses_recursive($base),[FeatureLifecycle::class,BootsFromSuite::class])) return true;
        $parent = new \ReflectionClass(get_parent_class(static::class));
        foreach ($parent->getMethods() as $method) {
            if (is_subclass_of($method->getDeclaringClass()->name,$base) && method_exists($base,$method->name)) return true;
        }
        return false;
    }

    public function laravelTestingRsOpen(string $path, ?object $app = null): void
    {
        $this->laravelTestingRsFeaturePath = $path;
        if ($app) $this->app = $app;
        else Suite::readyDatabases(static::class,fn($callback) => $this->beforeApplicationDestroyed($callback));
        TestSuite::getInstance()->test = $this;
        try {
            $this->laravelTestingRsPhpunit(function () {
                if (isset($this->outputBuffer)) $this->outputBuffer->start();
                else $this->startOutputBuffering();
            });
            if (class_exists(TestClass::class,false) && TestClass::has(static::class)) {
                // A failed class setup never enters PHPUnit's per-test lifecycle
                // and does not run afterClass, even for an incomplete class.
                try {
                    TestClass::around($this,'beforeClass');
                } catch (\Throwable $error) {
                    $this->laravelTestingRsClosed = $this->laravelTestingRsAfterStarted = true;
                    TestSuite::getInstance()->test = null;
                    $this->laravelTestingRsStopOutput(false);
                    if ($error instanceof \PHPUnit\Framework\SkippedTest || $error instanceof \PHPUnit\Framework\IncompleteTest) {
                        $this->laravelTestingRsFeatureSkipReason = $error->getMessage() ?: 'Skipped by class setup';
                        return;
                    }
                    throw $error;
                }
            }
            $this->laravelTestingRsFeatureHooks('before');
            try {
                $this->setUp();
                foreach (self::laravelTestingRsPestHooks($this->laravelTestingRsFeaturePath,1) as $hook) $hook->call($this);
                Suite::hook('open')?->__invoke($this,$path);
            } catch (\PHPUnit\Framework\SkippedTest $skip) {
                // In older PHPUnit, Pest's setUp is one entry in a continuing Before list.
                if (self::laravelTestingRsContinueOnSkip()) {
                    $this->laravelTestingRsPendingSkip = $skip;
                    $this->laravelTestingRsFeatureHooks('resume');
                }
                throw $skip;
            }
            $this->laravelTestingRsPhpunit(function () {
                // Recent PHPUnit starts capture itself when expectErrorLog is called.
                if (!is_object($this->errorLogCapture)) $this->startErrorLogCapture();
                elseif (is_callable([$this->errorLogCapture,'start'])) $this->errorLogCapture->start();
            });
            $this->laravelTestingRsResumePending = true;
        } catch (\PHPUnit\Framework\SkippedTest|\PHPUnit\Framework\IncompleteTest $skip) {
            $this->laravelTestingRsPendingSkip = null;
            // The file's afterEach can still use this test instance and fail.
            $this->laravelTestingRsFeatureSkipReason = $skip->getMessage();
            if ($skip instanceof \PHPUnit\Framework\IncompleteTest) $this->laravelTestingRsBodyError = $skip;
        } catch (\Throwable $error) {
            $this->laravelTestingRsPendingSkip = null;
            if ($this->laravelTestingRsClosed) throw $error;
            $this->laravelTestingRsClose($error);
        }
    }

    public function laravelTestingRsBeforeBody(): void
    {
        $this->laravelTestingRsResumePending = false;
        try {
            $this->laravelTestingRsFeatureHooks('resume');
            $this->laravelTestingRsFeatureHooks('preCondition');
        } catch (\PHPUnit\Framework\IncompleteTest $error) {
            $this->laravelTestingRsBodyError = $error;
            throw $error;
        }
    }

    // PHPUnit 13 moved these checks from TestCase into separate objects. Run
    // them in TestCase scope so an application property cannot shadow one.
    private function laravelTestingRsPhpunit(\Closure $operation): void
    {
        if ($this instanceof \PHPUnit\Framework\TestCase)
            $operation->bindTo($this,\PHPUnit\Framework\TestCase::class)();
    }

    private function laravelTestingRsVerifyBody(): void
    {
        $this->laravelTestingRsPhpunit(function () {
            if (isset($this->errorLogCapture) && is_object($this->errorLogCapture))
                $this->errorLogCapture->verify();
            else $this->verifyErrorLogExpectation();

            if (isset($this->exceptionExpectation)) $this->exceptionExpectation->assertWasRaised($this);
            else $this->expectedExceptionWasNotRaised();

            if (isset($this->deprecationExpectation)) $this->deprecationExpectation->verify($this);
            else $this->verifyDeprecationExpectations();

            if (isset($this->mockObjectRegistry)) $this->mockObjectRegistry->verify($this,PHPUnitEvents::emitter());
            else $this->verifyMockObjects();
        });
        $this->laravelTestingRsFeatureHooks('postCondition');
    }

    private function laravelTestingRsStopCapture(bool $verify): void
    {
        $this->laravelTestingRsPhpunit(function () use ($verify) {
            if (is_object($this->errorLogCapture)) $this->errorLogCapture->stop();
            else $this->stopErrorLogCapture();
        });
        if ($verify) $this->laravelTestingRsStopOutput(true);
    }

    // Buffer imbalance is risky in PHPUnit. Only an explicit expectation
    // moves the end of capture ahead of afterEach and tearDown.
    private function laravelTestingRsStopOutput(bool $early): void
    {
        if ($this->laravelTestingRsBufferStopped) return;
        $stopped = &$this->laravelTestingRsBufferStopped;
        $this->laravelTestingRsPhpunit(function () use ($early,&$stopped) {
            $modern = isset($this->outputBuffer);
            if ($early && !($modern ? $this->outputBuffer->hasExpectation() : $this->hasExpectationOnOutput())) return;
            $stopped = true;
            $clean = $modern ? $this->outputBuffer->stop()->closedCleanly : $this->stopOutputBuffering();
            if ($clean && $early) {
                if ($modern) $this->outputBuffer->performAssertions();
                else $this->performAssertionsOnOutput();
            } elseif ($this->hasUnexpectedOutput()) {
                fwrite(STDERR,$this->output());
            }
        });
    }

    public function laravelTestingRsAfterBody(bool $passed, array $keep = [], bool $skipped = false): void
    {
        if ($this->laravelTestingRsAfterStarted) return;
        $this->laravelTestingRsAfterStarted = true;
        $first = &$this->laravelTestingRsBodyError;
        try {
            // Release body locals while Laravel is alive.
            if (class_exists(Registry::class,false)) Registry::releaseBody($keep);
            if ($passed) $this->laravelTestingRsVerifyBody();
            // A skip in translated file setup bypasses the pre frame. Older
            // PHPUnit still invokes the rest of the Before list, without preconditions.
            elseif ($skipped && $this->laravelTestingRsResumePending && self::laravelTestingRsContinueOnSkip())
                $this->laravelTestingRsFeatureHooks('resume');
        } catch (\Throwable $error) {
            $first = $error;
        }
        try {
            $this->laravelTestingRsStopCapture($passed && !$first);
        } catch (\Throwable $error) {
            self::laravelTestingRsKeepFailure($first,$error);
        }
        try {
            $this->laravelTestingRsFeatureHooks('after');
        } catch (\Throwable $error) {
            // PHPUnit stopped before Pest's tearDown entry.
            $this->laravelTestingRsRunTearDown = false;
            $this->laravelTestingRsAfterError = $error;
            return;
        }
        try {
            foreach (self::laravelTestingRsPestHooks($this->laravelTestingRsFeaturePath,2) as $hook) $hook->call($this);
        } catch (\Throwable $error) {
            // Pest calls parent::tearDown() in finally, so keep this error provisional.
            $this->laravelTestingRsAfterError = $error;
        }
    }

    // PHPUnit only started reporting skips from teardown as skips in these releases.
    private static function laravelTestingRsCleanupFailure(\Throwable $error): \Throwable
    {
        if ($error instanceof \PHPUnit\Framework\SkippedTest || $error instanceof \PHPUnit\Framework\IncompleteTest) {
            $version = \PHPUnit\Runner\Version::id();
            if (version_compare($version,str_starts_with($version,'12.') ? '12.5.43' : '13.4.6','<'))
                return new \PHPUnit\Framework\AssertionFailedError($error->getMessage(),0,$error);
        }
        return $error;
    }

    private static function laravelTestingRsKeepFailure(?\Throwable &$first, \Throwable $error): void
    {
        if (!$first) $first = $error;
        elseif ($first instanceof \PHPUnit\Framework\SkippedTest) $first = $error;
        // Older PHPUnit counts a cleanup assertion as a failure even after an incomplete test.
        elseif ($first instanceof \PHPUnit\Framework\IncompleteTest &&
            ($error instanceof \PHPUnit\Framework\AssertionFailedError || $error instanceof \AssertionError) &&
            version_compare(\PHPUnit\Runner\Version::id(),'13.4.6','<')) $first = $error;
        else secondary($error);
    }

    // A higher-priority After stopped the list. Release locks before the
    // next case without invoking Laravel callbacks that PHPUnit never reached.
    private function laravelTestingRsReleaseLocks(): void
    {
        try {
            if (!isset($this->app) || !$this->app->resolved('db')) return;
            foreach ($this->app['db']->getConnections() as $connection) {
                try {
                    $pdo = $connection->getRawPdo();
                    if ($pdo instanceof \PDO && $pdo->inTransaction()) $pdo->rollBack();
                } catch (\Throwable $error) {
                    secondary($error);
                }
                try {
                    // disconnect() can itself invoke the test's rollback callbacks.
                    if (method_exists($connection,'unsetTransactionManager')) $connection->unsetTransactionManager();
                    $connection->disconnect();
                } catch (\Throwable $error) {
                    secondary($error);
                }
            }
        } catch (\Throwable $error) {
            // Even getConnections() can throw when the test mocks DB.
            secondary($error);
        }
    }

    // Also called by the worker on an aborted session. EOF is never a successful body.
    public function laravelTestingRsClose(?\Throwable $first = null, bool $passed = false, bool $skipped = false): void
    {
        if ($this->laravelTestingRsClosed) return;
        $this->laravelTestingRsClosed = true;
        try {
            try {
                $cleanup = $this->laravelTestingRsAfterStarted;
                $this->laravelTestingRsAfterBody($passed,skipped:$skipped);
                if ($this->laravelTestingRsBodyError) self::laravelTestingRsKeepFailure($first,$this->laravelTestingRsBodyError);
                if ($cleanup) Registry::releaseBody();
            } catch (\Throwable $error) {
                self::laravelTestingRsKeepFailure($first,$error);
            }
            $after = $this->laravelTestingRsAfterError;
            if ($this->laravelTestingRsRunTearDown) {
                try {
                    $this->tearDown();
                    if (!$after || ($after instanceof \PHPUnit\Framework\SkippedTest && self::laravelTestingRsContinueOnSkip()))
                        $this->laravelTestingRsFeatureHooks('finish');
                } catch (\Throwable $error) {
                    $after = $error;
                }
            } else $this->laravelTestingRsReleaseLocks();
            if (class_exists(TestClass::class,false) && TestClass::has(static::class)) {
                try {
                    TestClass::around($this,'afterClass');
                } catch (\Throwable $error) {
                    self::laravelTestingRsKeepFailure($after,$error);
                }
            }
            if ($after) self::laravelTestingRsKeepFailure($first,self::laravelTestingRsCleanupFailure($after));
            try {
                $this->laravelTestingRsStopOutput(false);
            } catch (\Throwable $error) {
                self::laravelTestingRsKeepFailure($first,$error);
            }
        } finally {
            TestSuite::getInstance()->test = null;
        }
        if ($first) throw $first;
    }
}

// [template]: the test cases that refresh their database are of a subclass with this trait (Suite::templateClass).
trait UsesTemplateCopy
{
    // RefreshDatabase asks for migrate:fresh here once it has decided to migrate, whether at the start of the
    // case or at its first query, and does not read the answer. Any other caller runs the command.
    public function artisan($command, $parameters = [])
    {
        // The other test cases with their own artisan() do not have this trait.
        if ($command!=='migrate:fresh' || ((TestClass::has(static::class) || WholeTest::has(static::class)) &&
            (new \ReflectionMethod(parent::class,'artisan'))->getFileName()!==(new \ReflectionClass(InteractsWithConsole::class))->getFileName()) ||
            (debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS,1)[0]['file'] ?? null)!==(new \ReflectionClass(RefreshDatabase::class))->getFileName()) return parent::artisan($command,$parameters);
        if (Suite::holdsTemplate($this->app,$parameters)) return 0;
        return parent::artisan($command,$parameters);
    }
}
