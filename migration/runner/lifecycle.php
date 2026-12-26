<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Foundation\Testing\CachedState;
use Illuminate\Foundation\Testing\Concerns\InteractsWithConsole;
use Illuminate\Foundation\Testing\DatabaseTruncation;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabaseState;
use Illuminate\Testing\PendingCommand;
use Pest\TestSuite;

// Every class of the contexts map uses this trait. Rust reaches the test's
// properties and methods through it, and each case runs between Pest's
// beforeEach and afterEach hooks, as `vendor/bin/pest` runs it.
trait FeatureLifecycle
{
    // $app is not here: before PHP 8.5 a trait cannot widen the protected one Laravel's test case
    // declares. Each generated class does it (contexts.php).
    protected string $featurePath = '';
    private bool $booted = false;

    public function scenario(): void {}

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
        return $this->$method(...$args);
    }

    // A shared batch boots each case's application from the configuration and
    // routes the pool compiled once. A test that reboots gets a normal boot.
    // The project's own createApplication() always runs.
    public function createApplication(): \Illuminate\Foundation\Application
    {
        $cached = !$this->booted && Suite::$sharedBatch && Suite::config()['cached_boot'];
        if ($cached) Suite::useCachedBoot();
        elseif ($this->booted) Suite::forgetCachedBoot();
        $this->booted = true;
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
        Suite::useConnector($app);
        Suite::hook('application')?->__invoke($app);
        Suite::noteReads(true);
        return $app;
    }

    private function pestHooks(int $index): void
    {
        $repository = TestSuite::getInstance()->tests;
        $rules = (new \ReflectionProperty($repository,'uses'))->getValue($repository);
        $file = Suite::root().'/'.$this->featurePath;
        foreach ($rules as $path=>[,,$hooks]) {
            if ($file!==$path && !str_starts_with($file,$path.'/')) continue;
            foreach ($hooks[$index] ?? [] as $hook) $hook->call($this);
        }
    }

    // $app: the slot's booted application, for a case that does not boot its own.
    public function open(string $path, ?object $app = null): void
    {
        $this->featurePath = $path;
        if ($app) $this->app = $app;
        TestSuite::getInstance()->test = $this;
        $this->setUp();
        $this->pestHooks(1);
        Suite::hook('open')?->__invoke($this,$path);
    }

    public function close(): void
    {
        try {
            $this->pestHooks(2);
        } finally {
            try {
                $this->tearDown();
            } finally {
                TestSuite::getInstance()->test = null;
            }
        }
    }
}

// [template]: the test cases that refresh their database are of a subclass with this trait (Suite::templateClass).
trait UsesTemplateCopy
{
    // RefreshDatabase asks for migrate:fresh here once it has decided to migrate, whether at the start of the
    // case or at its first query, and does not read the answer. Any other caller runs the command.
    public function artisan($command, $parameters = [])
    {
        if ($command!=='migrate:fresh' ||
            !in_array(debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS,1)[0]['file'] ?? null,[(new \ReflectionClass(RefreshDatabase::class))->getFileName(),
                (new \ReflectionClass(DatabaseTruncation::class))->getFileName()],true)) return parent::artisan($command,$parameters);
        if (Suite::holdsTemplate($this->app,$parameters)) return 0;
        $result = parent::artisan($command,$parameters);
        // Laravel would run it when nobody holds it any more.
        if ($result instanceof PendingCommand) $result = $result->run();
        // At the first query of a case, its clock and its fakes have reached the migrations and the seeders.
        if ($result===0 && !RefreshDatabaseState::$lazilyRefreshed) Suite::keepMigrated($this->app);
        return $result;
    }
}
