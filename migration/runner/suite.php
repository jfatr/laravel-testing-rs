<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Database\Connectors\PostgresConnector;
use Illuminate\Database\Events\DatabaseRefreshed;
use Illuminate\Database\Events\MigrationEnded;
use Illuminate\Database\Events\MigrationsEnded;
use Illuminate\Database\Events\MigrationsStarted;
use Illuminate\Database\Events\MigrationStarted;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Bootstrap\LoadConfiguration;
use Illuminate\Foundation\Bootstrap\RegisterProviders;
use Illuminate\Foundation\Support\Providers\RouteServiceProvider;
use Illuminate\Foundation\Testing\CachedState;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabaseState;

// The suite configuration that `cargo laravel-test suite` writes for one run,
// and the project's hooks. Every runner process reads the same file.
final class Suite
{
    // Set in each forked slot: true when the batch shares the pool's booted state.
    public static bool $sharedBatch = false;
    // The pool's booted Octane worker, inherited by every forked slot.
    public static ?\Laravel\Octane\Worker $worker = null;
    private static ?array $config = null;
    private static ?array $hooks = null;

    public static function config(): array
    {
        if (self::$config!==null) return self::$config;
        $path = getenv('UNIT_SUITE');
        if (!$path || !is_file($path)) throw new \RuntimeException('Run through cargo laravel-test suite');
        $config = json_decode(file_get_contents($path),true,flags:JSON_THROW_ON_ERROR);
        foreach (['root','database','databases','workers','pools','memory','ini','reuse_postgres','parallel_prepare','cached_boot','fresh','limits','shared','unprepared','isolated','template'] as $key) {
            if (!array_key_exists($key,$config)) throw new \RuntimeException("Suite configuration lacks $key");
        }
        if (!in_array($config['isolated'],['process','fork'],true)) throw new \RuntimeException('isolated must be process or fork');
        if (!str_ends_with($config['database'],'_testing') && !str_ends_with($config['database'],'_test')) {
            throw new \RuntimeException('The suite database name must end with _testing or _test');
        }
        return self::$config = $config;
    }

    public static function root(): string
    {
        return self::config()['root'];
    }

    // The run's own directory, deleted at its end. Each forked slot replaces it with one inside.
    public static function temporaryDirectory(): string
    {
        return realpath((string)getenv('UNIT_SUITE_TEMP')) ?: throw new \RuntimeException('Missing the temporary directory of the suite');
    }

    // A new temporary directory for this process and the ones it starts.
    public static function useOwnTemporaryDirectory(): string
    {
        $directory = self::temporaryDirectory().'/unit-'.bin2hex(random_bytes(12));
        if (!mkdir($directory,0700)) throw new \RuntimeException('Cannot create a temporary directory');
        putenv("TMPDIR=$directory");
        putenv("UNIT_SUITE_TEMP=$directory");
        $process = getmypid();
        register_shutdown_function(static function () use ($directory,$process): void {
            if (getmypid()===$process) (new \Illuminate\Filesystem\Filesystem)->deleteDirectory($directory);
        });
        return $directory;
    }

    public static function memoryLimit(): string
    {
        return self::config()['memory'];
    }

    // The project's hook file returns an array of optional closures:
    //   boot(Application, array $files): once in the controller, before the worker databases are prepared;
    //     Suite::loadContexts() gives it the context classes
    //   prepare(int $token): prepare one worker database (default: copy it with [template], or else run
    //     Laravel's ParallelTesting callbacks);
    //     with parallel_prepare, in a child process per token at the same time
    //   pool(Application, array $files): once in each pool, after boot; preload what every case reads
    //   application(Application): each time a test case creates its application
    //   open(object $test, string $path): after the test case's setUp and Pest's beforeEach hooks
    public static function hook(string $name): ?\Closure
    {
        if (self::$hooks===null) {
            $path = self::config()['hooks'] ?? null;
            $hooks = $path ? require $path : [];
            if (!is_array($hooks)) throw new \RuntimeException('The hook file must return an array of closures');
            foreach ($hooks as $key=>$hook) {
                if (!in_array($key,['boot','prepare','pool','application','open'],true) || !$hook instanceof \Closure) {
                    throw new \RuntimeException("Unknown or invalid suite hook $key");
                }
            }
            self::$hooks = $hooks;
        }
        return self::$hooks[$name] ?? null;
    }

    // For a boot hook: run $build only when the files under $paths (folders or files; default: the
    // project's database folder) or $key changed since the last build of the suite database. With null,
    // the files are the database folder, those PHP had loaded once $build ended and $also. The fingerprint is a
    // comment on the PostgreSQL database, written once $build succeeds; tests only ever change the
    // workers' copies.
    public static function freshTemplate(Application $app, \Closure $build, ?array $paths = ['database'], string $key = '', array $also = []): bool
    {
        $connection = $app['db']->connection();
        $database = $connection->getDatabaseName();
        if ($connection->getDriverName()!=='pgsql' || $database!==self::config()['database']) {
            $build();
            return true;
        }
        $quoted = '"'.str_replace('"','""',$database).'"';
        $current = (string)$connection->scalar("select shobj_description(oid,'pg_database') from pg_database where datname = ?",[$database]);
        // "laravel-testing HASH", then the loaded files when $paths is null.
        $known = $paths ?? json_decode(explode(' ',$current,3)[2] ?? '',true);
        if (is_array($known) && $current===self::templateMark($known,$key,$paths===null)) return false;
        $connection->statement("comment on database $quoted is null");
        $build();
        $mark = self::templateMark($paths ?? [...self::loadedFiles($app),...$also],$key,$paths===null);
        $app['db']->connection()->statement("comment on database $quoted is '".str_replace("'","''",$mark)."'");
        return true;
    }

    private static function templateMark(array $paths, string $key, bool $list): string
    {
        $hash = hash_init('sha256');
        // Not the database's name: a copy of the database under another name, such as a CI run's, keeps its mark.
        hash_update($hash,PHP_VERSION.' '.$key);
        foreach ($paths as $path) {
            $root = self::root().'/'.$path;
            $names = is_dir($root) ? array_map('strval',array_values(iterator_to_array(
                new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($root,\FilesystemIterator::SKIP_DOTS))))) : (is_file($root) ? [$root] : []);
            sort($names);
            // Relative names: each runner of a machine checks the project out in a folder of its own.
            foreach ($names as $file) hash_update($hash,substr($file,strlen(self::root()))."\0".hash_file('sha256',$file)."\0");
        }
        return 'laravel-testing '.hash_final($hash).($list ? ' '.json_encode($paths,JSON_UNESCAPED_SLASHES|JSON_THROW_ON_ERROR) : '');
    }

    // What a build of the suite database read: the folders of migrations, the PHP files loaded so far,
    // the environment files and the locked packages, relative to the application. Not what changes on
    // every run: the runner's own files, and those Laravel writes.
    private static function loadedFiles(Application $app): array
    {
        $files = ['database','.env','.env.testing','composer.lock'];
        foreach ([...$app['migrator']->paths(),...get_included_files()] as $file) {
            $file = realpath($file);
            if (!$file || str_starts_with($file,dirname(__DIR__).'/') || str_starts_with($file,self::temporaryDirectory().'/')) continue;
            // It can be outside the application, as a package of the same repository is.
            for ($base=self::root().'/',$up='';!str_starts_with($file,$base);$base=rtrim(dirname($base),'/').'/') $up .= '../';
            $path = $up.substr($file,strlen($base));
            if (!preg_match('~^(vendor|storage|bootstrap/cache|database)/~',$path)) $files[] = $path;
        }
        $files = array_values(array_unique($files));
        sort($files);
        return $files;
    }

    // [template]: migrate and seed the suite database once, and keep it while what built it is the same.
    public static function buildTemplate(Application $app): void
    {
        $template = self::config()['template'];
        $connection = $app['db']->connection();
        if ($connection->getDriverName()!=='pgsql') throw new \RuntimeException('[template] needs a PostgreSQL connection');
        // Held until this process ends: a second run would replace the copies this one is using.
        static $lock;
        $server = $connection->getConfig('host').':'.$connection->getConfig('port');
        $lock = fopen(dirname(self::temporaryDirectory(),2).'/laravel-testing-'.hash('xxh128',$server.'/'.self::config()['database']).'.lock','c');
        if (!$lock || !flock($lock,LOCK_EX|LOCK_NB)) throw new \RuntimeException('Another run is using the database '.self::config()['database']);
        $pdo = self::maintenance($app);
        $exists = $pdo->prepare('select 1 from pg_database where datname = ?');
        $quote = static fn(string $name): string => '"'.str_replace('"','""',$name).'"';
        $main = self::config()['database'];
        $others = array_values(array_diff(self::config()['databases'],[$main]));
        $missing = [];
        foreach ([$main,...$others] as $database) {
            $exists->execute([$database]);
            if (!$exists->fetchColumn()) $missing[] = $database;
        }
        if (in_array($main,$missing,true)) $pdo->exec('create database '.$quote($main));
        // The mark is on the main database: without the others, it no longer tells what they hold.
        elseif ($missing) $pdo->exec('comment on database '.$quote($main).' is null');
        $options = ['--force'=>true];
        if ($template['seed'] || $template['seeder']!==null) $options['--seed'] = true;
        if ($template['seeder']!==null) $options['--seeder'] = $template['seeder'];
        self::freshTemplate($app,static function () use ($app,$options,$pdo,$quote,$others): void {
            // migrate:fresh empties only the main database: the migrations of another connection start from nothing too.
            foreach ($others as $database) {
                $pdo->exec('drop database if exists '.$quote($database));
                $pdo->exec('create database '.$quote($database));
            }
            $kernel = $app->make(\Illuminate\Contracts\Console\Kernel::class);
            if ($kernel->call('migrate:fresh',$options)!==0) throw new \RuntimeException("Cannot migrate the suite database:\n".$kernel->output());
        },null,json_encode($template,JSON_THROW_ON_ERROR),$template['paths']);
        // PostgreSQL copies a database only while nobody is connected to it.
        foreach (array_keys($app['db']->getConnections()) as $name) $app['db']->purge($name);
    }

    // [template]: one worker's copy of every suite database.
    public static function copyTemplate(Application $app, int $token): void
    {
        $pdo = self::maintenance($app);
        foreach (self::config()['databases'] as $database) self::copyDatabase($pdo,$database,self::workerDatabase($database,$token));
    }

    // Whether the case that starts is the first one on this worker's databases, in any process.
    private static bool $untouched = false;

    public static function claimDatabases(int|string $slot): void
    {
        static $claimed = false;
        $file = $claimed ? false : @fopen(getenv('UNIT_SUITE_QUEUE')."/used-$slot",'x');
        $claimed = true;
        self::$untouched = $file!==false;
        if ($file) fclose($file);
    }

    // [template]: whether this worker's database is still what the template holds. The first process that asks
    // reads the template for all of them, once the copies are made: PostgreSQL copies a database only while
    // nobody is connected to it.
    private static function matchesTemplate(Application $app): bool
    {
        $queue = getenv('UNIT_SUITE_QUEUE');
        if (!is_file("$queue/copied")) return false;
        require_once __DIR__.'/template.php';
        try {
            $file = fopen("$queue/template-state",'c+');
            if (!$file || !flock($file,LOCK_EX)) return false;
            $state = json_decode((string)stream_get_contents($file),true);
            if ($state===null) {
                // False when it cannot be read: the others do not try again.
                fwrite($file,'false');
                $state = TemplateState::capture(self::session($app,self::config()['database']));
                rewind($file);
                fwrite($file,json_encode($state,JSON_THROW_ON_ERROR));
            }
            fclose($file);
            return $state && TemplateState::restore(self::session($app),$state);
        } catch (\PDOException) {
            return false;
        }
    }

    // [template]: the first case of a worker finds the copy as it was made, and a later process often finds it
    // the same, since its cases rolled back. RefreshDatabase would drop the tables and migrate them again: skip
    // that when it would build what the database already holds. In any doubt Laravel migrates.
    public static function useTemplateCopy(object $test, Application $app): void
    {
        $untouched = self::$untouched;
        self::$untouched = false;
        $template = self::config()['template'];
        if (RefreshDatabaseState::$migrated || $template===null || self::hook('prepare')!==null || !self::$worker ||
            !isset(class_uses_recursive($test)[RefreshDatabase::class])) return;
        // Laravel's own methods, but for the ones that every case runs whether it migrates or not.
        $trait = new \ReflectionClass(RefreshDatabase::class);
        foreach ($trait->getMethods() as $method) {
            if (in_array($method->name,['afterRefreshingDatabase','beginDatabaseTransaction','connectionsToTransact'],true)) continue;
            if (!str_starts_with((string)(new \ReflectionMethod($test,$method->name))->getFileName(),dirname($trait->getFileName()).'/')) return;
        }
        // The same connection as the pool's application, which points to the copy.
        $name = $app['config']['database.default'];
        $connection = $app['config']["database.connections.$name"];
        if (($connection['database'] ?? null)!==self::workerDatabase(self::config()['database'],(string)getenv('TEST_TOKEN')) ||
            $name!==self::$worker->application()['config']['database.default'] ||
            $connection!=self::$worker->application()['config']["database.connections.$name"]) return;
        foreach ([MigrationsStarted::class,MigrationsEnded::class,MigrationStarted::class,MigrationEnded::class,DatabaseRefreshed::class] as $event) {
            if ($app['events']->hasListeners($event)) return;
        }
        $options = (new \ReflectionMethod($test,'migrateFreshUsing'))->invoke($test);
        $seeder = static fn(mixed $class, mixed $seed): ?string => $class ? ltrim((string)$class,'\\') : ($seed ? 'Database\Seeders\DatabaseSeeder' : null);
        if (array_diff_key(array_filter($options),['--seed'=>1,'--seeder'=>1]) ||
            $seeder($options['--seeder'] ?? null,$options['--seed'] ?? false)!==$seeder($template['seeder'],$template['seed'])) return;
        if ($untouched || self::matchesTemplate($app)) RefreshDatabaseState::$migrated = true;
    }

    // A session of its own in the server's maintenance database.
    private static function maintenance(Application $app): \PDO
    {
        return self::session($app,'postgres');
    }

    // A session of its own in a database of the default connection's server: its own one, or another.
    private static function session(Application $app, ?string $database = null): \PDO
    {
        $config = $app['db']->connection()->getConfig();
        return $app['db.factory']->make(($database===null ? [] : ['database'=>$database])+$config,'laravel-testing')->getPdo();
    }

    // For a prepare hook: copy a PostgreSQL template into a worker database. The previous copy is only
    // renamed here; run.php drops it once the pools run, off the path to the first case.
    public static function copyDatabase(\PDO $pdo, string $template, string $copy): void
    {
        $quote = static fn(string $name): string => '"'.str_replace('"','""',$name).'"';
        $old = $copy.'_old';
        if (strlen($old)>63) throw new \RuntimeException("The database name $copy is too long");
        $exists = $pdo->prepare('select 1 from pg_database where datname = ?');
        $exists->execute([$copy]);
        if ($exists->fetchColumn()) {
            $pdo->exec('drop database if exists '.$quote($old));
            $pdo->exec('alter database '.$quote($copy).' rename to '.$quote($old));
            file_put_contents(self::temporaryDirectory().'/old-databases',$old."\n",FILE_APPEND|LOCK_EX);
        }
        $create = 'create database '.$quote($copy).' template '.$quote($template).' strategy file_copy';
        // PostgreSQL 18 can clone the template's files (APFS, Btrfs, XFS) instead of writing and
        // syncing each of them again: about half the time for a large template. Older servers do
        // not know the setting, and a file system that cannot clone refuses it: both copy as before.
        try {
            $pdo->exec("set file_copy_method = 'clone'");
        } catch (\PDOException) {
            $pdo->exec($create);
            return;
        }
        try {
            $pdo->exec($create);
        } catch (\PDOException $cloning) {
            $pdo->exec("reset file_copy_method");
            $exists->execute([$copy]);
            if ($exists->fetchColumn()) throw $cloning;
            $pdo->exec($create);
            return;
        }
        $pdo->exec("reset file_copy_method");
    }

    // The copies that copyDatabase() renamed.
    public static function dropOldDatabases(Application $app): void
    {
        $list = self::temporaryDirectory().'/old-databases';
        if (!is_file($list)) return;
        $connection = $app['db']->connection();
        foreach (array_unique(array_filter(explode("\n",(string)file_get_contents($list)))) as $old) {
            $connection->statement('drop database if exists "'.str_replace('"','""',$old).'"');
        }
        unlink($list);
        $connection->disconnect();
    }

    // Worker N uses `<name>_test_N` for every suite database, as Laravel's parallel testing does.
    public static function workerDatabase(string $name, int|string $slot): string
    {
        return $name.'_test_'.$slot;
    }

    public static function useWorkerDatabases(int|string $slot): void
    {
        // Only DB_DATABASE: other variables may name the suite database on purpose.
        foreach (['TEST_TOKEN'=>(string)$slot,'DB_DATABASE'=>self::workerDatabase(self::config()['database'],$slot)] as $key=>$value) {
            putenv("$key=$value");
            $_SERVER[$key] = $_ENV[$key] = $value;
        }
    }

    public static function pointConnections(Application $app, int|string $slot): void
    {
        $names = self::config()['databases'];
        foreach ($app['config']->get('database.connections',[]) as $connection=>$settings) {
            if (in_array($settings['database'] ?? null,$names,true)) {
                $app['config']->set("database.connections.$connection.database",self::workerDatabase($settings['database'],$slot));
            }
        }
    }

    public static function useConnector(Application $app): void
    {
        $reuse = self::config()['reuse_postgres'];
        $unprepared = self::config()['unprepared'];
        if ((!$reuse && !$unprepared) || $app->bound(ReusesPostgres::class)) return;
        require_once __DIR__.'/connection.php';
        $app->instance(ReusesPostgres::class,true);
        if (!$app->bound('db.connector.pgsql')) $app->bind('db.connector.pgsql',PostgresConnector::class);
        // A provider may bind its own connector later. The container still extends that one.
        $connector = null;
        $app->extend('db.connector.pgsql',static function (object $inner, Application $app) use (&$connector,$reuse,$unprepared): object {
            $parent = new \ReflectionClass($inner);
            if (!$inner instanceof PostgresConnector || $parent->isFinal() || $parent->isAnonymous()) return $inner;
            $class = 'Reused'.hash('xxh64',$parent->getName());
            if (!class_exists(__NAMESPACE__.'\\'.$class,false)) {
                eval('namespace '.__NAMESPACE__."; final class $class extends \\{$parent->getName()} { use ReusesPostgres; }");
            }
            return $connector ??= $app->build(__NAMESPACE__.'\\'.$class)->configure($reuse,$unprepared);
        });
    }

    // Boot the next application from the configuration and routes compiled once by the pool.
    // Laravel asks for the configuration first, before any provider can open a connection.
    private static ?array $bootConfig = null;

    public static function useCachedBoot(): void
    {
        self::$bootConfig = CachedState::$cachedConfig;
        require_once __DIR__.'/scans.php';
        LoadConfiguration::alwaysUse(static function (Application $app): array {
            self::useConnector($app);
            BootScans::reuse($app);
            // The pool's configuration already holds what RegisterProviders and mergeConfigFrom() merge
            // into it. An application that marks its configuration as not cached would merge them again:
            // app.providers would list bootstrap/providers.php twice, so the provider manifest never
            // matches and every boot writes it again.
            $app->beforeBootstrapping(RegisterProviders::class,static fn(Application $app)=>$app->instance('config_loaded_from_cache',true));
            if (CachedState::$cachedRoutes!==null) $app->booting(static function () use ($app): void {
                $app->instance('routes.cached',true);
                RouteServiceProvider::loadCachedRoutesUsing(static fn()=>app('router')->setCompiledRoutes(CachedState::$cachedRoutes));
            });
            return self::$bootConfig;
        });
    }

    public static function forgetCachedBoot(): void
    {
        LoadConfiguration::alwaysUse(null);
        RouteServiceProvider::loadCachedRoutesUsing(null);
    }

    public static function compileBoot(Application $app): void
    {
        if (CachedState::$cachedConfig!==null) return;
        require_once __DIR__.'/scans.php';
        BootScans::compile($app);
        CachedState::$cachedConfig = $app['config']->all();
        $routes = $app['router']->getRoutes();
        $routes->refreshNameLookups();
        $routes->refreshActionLookups();
        try {
            CachedState::$cachedRoutes = self::compileRoutes($routes);
        } catch (\LogicException $error) {
            // Two routes with one name cannot be cached, as in route:cache. Cases register their routes.
            fwrite(STDERR,'Routes are not cached: '.$error->getMessage()."\n");
        }
    }

    // Compile the routes as route:cache does, also when several share a name, as an application's
    // routes do once per domain. Each repeated route but the first is compiled under a key of its own
    // and keeps its name, so a request still matches it under that name, and the name still finds the
    // first route registered with it, as without the cache.
    private static function compileRoutes(\Illuminate\Routing\RouteCollection $routes): array
    {
        $named = [];
        foreach ($routes->getRoutes() as $route) {
            $name = $route->getName();
            // route:cache names these itself.
            if ($name!==null && $name!=='' && !str_ends_with($name,'.')) $named[$name][] = $route;
        }
        $keys = [];
        foreach ($named as $name=>$list) {
            foreach (array_slice($list,1) as $index=>$route) {
                $key = "laravel-testing::$index::$name";
                $keys[$key] = $name;
                $route->setAction(['as'=>$key]+$route->getAction());
            }
        }
        try {
            $compiled = $routes->compile();
        } finally {
            foreach ($routes->getRoutes() as $route) {
                if (isset($keys[$route->getName()])) $route->setAction(['as'=>$keys[$route->getName()]]+$route->getAction());
            }
            $routes->refreshNameLookups();
        }
        foreach ($keys as $key=>$name) $compiled['attributes'][$key]['action']['as'] = $name;
        return $compiled;
    }

    // On each make(), the container asks whether the service name, such as "config" or "db",
    // is a subclass of every type that has a before-resolving callback. PHP then runs every
    // autoloader for that name. Run them once for a name that is not a class: a lower-case
    // name without a namespace. The autoloaders registered later still run.
    public static function rememberMissingServiceNames(): void
    {
        $loaders = spl_autoload_functions();
        foreach ($loaders as $loader) spl_autoload_unregister($loader);
        spl_autoload_register(static function (string $class) use ($loaders): void {
            static $missing = [];
            if (isset($missing[$class])) return;
            foreach ($loaders as $loader) {
                $loader($class);
                if (class_exists($class,false) || interface_exists($class,false) || trait_exists($class,false)) return;
            }
            if (preg_match('/^[a-z][a-z0-9._-]*$/D',$class)) $missing[$class] = true;
        });
    }

    private static ?array $contexts = null;

    // Once per process that runs cases: PHPUnit's configuration, Pest's own
    // files (tests/Pest.php and its uses() rules), the contexts map and the
    // project's pool hook. Forked children inherit all of it.
    public static function initialize(Application $app, array $files): void
    {
        if (self::$contexts!==null) return;
        self::loadContexts();
        self::hook('pool')?->__invoke($app,$files);
    }

    // The contexts map, with what its classes need: Pest's files and the project's hooks.
    public static function loadContexts(): array
    {
        if (self::$contexts!==null) return self::$contexts;
        $root = self::root();
        (new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','-c',$root.'/phpunit.xml']);
        \Pest\TestSuite::getInstance($root,'tests');
        (new \Pest\Bootstrappers\BootFiles)->boot();
        require_once __DIR__.'/lifecycle.php';
        self::hook('boot');
        $map = self::config()['contexts'] ?? null;
        $contexts = $map ? require $map : [];
        if (!is_array($contexts)) throw new \RuntimeException('The contexts map must return an array');
        return self::$contexts = $contexts;
    }

    // The context class of a test file, or null for a test that runs without Laravel.
    public static function contextFor(string $path): ?string
    {
        if (self::$contexts===null) throw new \LogicException('Suite not initialized');
        if (!array_key_exists($path,self::$contexts)) throw new \RuntimeException("Unmapped test file $path. Regenerate the contexts map.");
        return self::$contexts[$path];
    }

    // Whether the case's file is one of the [[fresh]] files, which run in a new PHP process.
    public static function fresh(string $case, string $directory): bool
    {
        return self::freshFile(self::source($case,$directory));
    }

    public static function freshFile(string $path): bool
    {
        return array_any(self::config()['fresh'],static fn($fresh)=>
            $fresh['file']===$path && (!isset($fresh['os']) || $fresh['os']===PHP_OS_FAMILY));
    }

    // A case's source file, relative to the application root, from its batch report.
    public static function source(string $case, string $directory): string
    {
        static $files = [];
        if (!preg_match('/^case_f(\d+)_/D',$case,$match)) throw new \LogicException('Expected a named batch case');
        $files[$directory] ??= json_decode(file_get_contents($directory.'/report.json'),true,flags:JSON_THROW_ON_ERROR)['files'];
        $path = $files[$directory][(int)$match[1]]['path'] ?? throw new \LogicException("Unknown case $case");
        $prefix = self::root().'/';
        if (!str_starts_with($path,$prefix.'tests/')) throw new \LogicException('Unexpected test source');
        return substr($path,strlen($prefix));
    }
}
