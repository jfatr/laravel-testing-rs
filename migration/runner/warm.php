<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Container\Container;
use Illuminate\Database\Connection;
use Illuminate\Database\Events\ConnectionEstablished;
use Illuminate\Database\Events\TransactionCommitting;
use Illuminate\Database\Events\TransactionRolledBack;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Testing\CachedState;
use Illuminate\Support\Facades\Facade;

// A test suite keeps in static properties what it works out once per process: the compiled routes, the permissions that it
// checked. Each batch forks its slots, so each slot would work it out again. Here the pool opens and closes an empty
// case of the test cases that the run uses most, with the database of its first slot, and the slots inherit what stays.
final class WarmStart
{
    /** Below this, the run ends before it pays. */
    private const MILLIS = 30_000;
    private const CLASSES = 8;
    private const SECONDS = 2.0;

    private static bool $watching = false;
    private static ?string $wrote = null;

    public static function pays(array $priorities): bool
    {
        // 0 when the pool begins again. 1: also in a short run.
        $asked = getenv('UNIT_WARM');
        $config = Suite::config();
        // Without a prepared database, the case would migrate one.
        if ($asked==='0' || $config['database']===':memory:' || ($config['template']===null && Suite::hook('prepare')===null) ||
            getenv('UNIT_TIA_DIR') || getenv('UNIT_STATE')) return false;
        return $asked==='1' || array_sum(array_map(static fn(string $times): int => array_sum(explode(',',$times)),$priorities))>=self::MILLIS;
    }

    /** Why the pool cannot keep what the cases left in it, or null. */
    public static function run(Application $worker, int $slot, array $files): ?string
    {
        $environment = [getenv(),$_ENV,$_SERVER];
        $connections = $worker['config']->get('database.connections');
        $state = self::statics();
        $shared = Suite::$sharedBatch;
        $own = array_unique([Suite::config()['database'],...Suite::config()['databases']]);
        $sockets = self::descriptors();
        $start = hrtime(true);
        $error = $config = $kept = null;
        $loaded = get_declared_classes();
        try {
            Suite::useWorkerDatabases($slot);
            Suite::$sharedBatch = true;
            $cached = Suite::config()['cached_boot'];
            if ($cached) Suite::compileBoot($worker);
            $config = CachedState::$cachedConfig;
            Suite::pointConnections($worker,$slot);
            if ($cached) CachedState::$cachedConfig = $worker['config']->all();
            self::$watching = true;
            foreach (self::chosen($files) as $class=>$path) {
                self::open($class,$path);
                if (self::$wrote!==null || hrtime(true)-$start>self::SECONDS*1e9) break;
            }
        } catch (\Throwable $thrown) {
            $error = $thrown::class.': '.$thrown->getMessage();
        } finally {
            self::$watching = false;
            CachedState::$cachedConfig = $config;
            Suite::$sharedBatch = $shared;
            foreach (array_keys($worker['db']->getConnections()) as $name) $worker['db']->purge($name);
            $worker['config']->set('database.connections',$connections);
            Container::setInstance($worker);
            Facade::setFacadeApplication($worker);
            Facade::clearResolvedInstances();
            $kept = self::restore($state,array_map(static fn(string $name): string => Suite::workerDatabase($name,$slot),$own));
            foreach (array_keys(array_diff_key(getenv(),$environment[0])) as $name) putenv((string)$name);
            foreach ($environment[0] as $name=>$value) if (getenv((string)$name)!==$value) putenv("$name=$value");
            [,$_ENV,$_SERVER] = $environment;
        }
        gc_collect_cycles();
        if (self::$wrote!==null) return 'its setup writes outside a transaction: '.self::$wrote;
        if ($error!==null) return $error;
        if ($kept!==null) return "its setup leaves in $kept what is only its own";
        // `overload:` and `alias:` of Mockery need that nobody loaded the class.
        if ($double = KeptClasses::double(array_slice(get_declared_classes(),count($loaded)),Suite::root(),$files)) return "a test doubles $double";
        // A connection that something static keeps would be one for all the slots.
        return self::descriptors()>$sockets ? 'its setup leaves a connection open' : null;
    }

    /**
     * What an application of these cases does with its databases. What would stay in them stops before it is there: the
     * first slot keeps this database, and would find what its own setup has yet to write.
     */
    public static function watch(Application $app): void
    {
        if (!self::$watching) return;
        $open = [];
        $name = static fn(object $connection): string => (string)$connection->getName();
        $stop = static function (string $sql): never {
            self::$wrote ??= $sql;
            throw new \RuntimeException('The pool keeps no rows of its empty case');
        };
        $check = static function (string $sql, array $bindings, Connection $connection) use (&$open,$name,$stop): void {
            if ($connection->pretending() || !preg_match('/^\s*(?:insert|update|delete|create|alter|drop|truncate|merge|replace|copy|call|do|comment|grant|revoke|with\b.*\b(?:insert|update|delete))\b/is',$sql)) return;
            if ($connection->transactionLevel()===0) $stop(substr($sql,0,80));
            $open[$name($connection)] = substr($sql,0,80);
        };
        foreach ($app['db']->getConnections() as $connection) $connection->beforeExecuting($check);
        $app['events']->listen(ConnectionEstablished::class,static function (ConnectionEstablished $event) use ($check): void {
            $event->connection->beforeExecuting($check);
        });
        $app['events']->listen(TransactionCommitting::class,static function (TransactionCommitting $event) use (&$open,$name,$stop): void {
            if (isset($open[$name($event->connection)])) $stop($open[$name($event->connection)]);
        });
        $app['events']->listen(TransactionRolledBack::class,static function (TransactionRolledBack $event) use (&$open,$name): void {
            if ($event->connection->transactionLevel()===0) unset($open[$name($event->connection)]);
        });
    }

    private static function open(string $class, string $path): void
    {
        $test = new (Suite::templateClass($class))('laravelTestingRsScenario');
        $failure = null;
        try {
            $test->laravelTestingRsOpen($path);
            if ($test->laravelTestingRsFeatureSkipReason===null) $test->laravelTestingRsBeforeBody();
        } catch (\Throwable $error) {
            $failure = $error;
        }
        $test->laravelTestingRsClose($failure,$failure===null && $test->laravelTestingRsFeatureSkipReason===null,$test->laravelTestingRsFeatureSkipReason!==null);
        if ($failure!==null) throw $failure;
    }

    /** The test cases of the most files, each with one of them. */
    private static function chosen(array $files): array
    {
        $count = $first = [];
        foreach ($files as $file) {
            $path = substr($file,strlen(Suite::root())+1);
            $class = Suite::contexts()[$path] ?? null;
            // A class of PHPUnit has a setup for the whole class, which is for its own cases.
            if ($class===null || !class_exists($class) || TestClass::has($class) || !method_exists($class,'laravelTestingRsOpen') || Suite::freshFile($path)) continue;
            $count[$class] = ($count[$class] ?? 0)+1;
            $first[$class] ??= $path;
        }
        arsort($count);
        return array_intersect_key(array_replace($count,$first),array_slice($count,0,self::CLASSES,true));
    }

    /** The static properties of each class that is loaded, with their values. */
    private static function statics(): array
    {
        $found = [];
        foreach (get_declared_classes() as $name) {
            $class = new \ReflectionClass($name);
            // The slots must inherit the compiled routes.
            if (!$class->getFileName() || $name===CachedState::class || (str_starts_with($name,__NAMESPACE__.'\\') && $name!==Suite::class)) continue;
            foreach ($class->getProperties(\ReflectionProperty::IS_STATIC) as $property) {
                if ($property->getDeclaringClass()->name!==$name || !$property->isInitialized()) continue;
                if ($name===Suite::class && !in_array($property->name,['ready','held','idle','outsideRefresh'],true)) continue;
                $found["$name::$property->name"] = [$property,$property->getValue()];
            }
        }
        return $found;
    }

    // Closing a case empties what Laravel and the packages keep, and the application of the pool still uses it: they
    // go back to what they had. The project's own classes keep what they worked out, when it is only data: an object
    // can hold the application that has ended or its connection, and a name with the slot is not for the others.
    // PHP has no way to empty a typed one that began without a value: its name, when that is more than data, or null.
    private static function restore(array $before, array $own): ?string
    {
        $packages = array_map(static fn(string $path): string => (realpath($path) ?: $path).'/',array_keys(\Composer\Autoload\ClassLoader::getRegisteredLoaders()));
        $kept = null;
        foreach (self::statics() as $name=>[$property,$value]) {
            if (isset($before[$name])) $old = $before[$name][1];
            // Its class was not loaded.
            elseif ($property->hasDefaultValue()) $old = $property->getDefaultValue();
            else {
                if (!self::data($value,$own)) $kept ??= preg_replace('/::(?=\w+$)/','::$',$name);
                continue;
            }
            if ($value===$old) continue;
            $class = $property->getDeclaringClass();
            if ($class->name===Suite::class || !self::data($value,$own) || array_any($packages,static fn(string $path): bool => str_starts_with((string)$class->getFileName(),$path))) $property->setValue(null,$old);
        }
        return $kept;
    }

    private static function data(mixed $value, array $own): bool
    {
        if (is_array($value)) return array_all($value,static fn($item,$key): bool => self::data($key,$own) && self::data($item,$own));
        if (is_string($value)) return !array_any($own,static fn(string $name): bool => str_contains($value,$name));
        return $value===null || is_scalar($value) || $value instanceof \UnitEnum;
    }

    private static function descriptors(): int
    {
        return count(@scandir('/dev/fd') ?: []);
    }
}
