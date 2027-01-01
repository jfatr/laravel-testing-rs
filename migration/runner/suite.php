<?php
declare(strict_types=1);

namespace PestRustUnit;

use Dotenv\Exception\InvalidFileException;
use Illuminate\Database\Connectors\PostgresConnector;
use Illuminate\Database\Events\DatabaseRefreshed;
use Illuminate\Database\Events\MigrationEnded;
use Illuminate\Database\Events\MigrationsEnded;
use Illuminate\Database\Events\MigrationSkipped;
use Illuminate\Database\Events\MigrationsStarted;
use Illuminate\Database\Events\MigrationStarted;
use Illuminate\Database\Events\NoPendingMigrations;
use Illuminate\Database\Events\SchemaLoaded;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Bootstrap\LoadConfiguration;
use Illuminate\Foundation\Bootstrap\RegisterProviders;
use Illuminate\Foundation\Support\Providers\RouteServiceProvider;
use Illuminate\Foundation\Testing\CachedState;
use Illuminate\Foundation\Testing\Concerns\InteractsWithConsole;
use Illuminate\Foundation\Testing\LazilyRefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabaseState;
use Illuminate\Support\ConfigurationUrlParser;
use Illuminate\Support\Env;
use Illuminate\Support\Facades\ParallelTesting;

final class ReplacementLockTimeout extends \RuntimeException {}

require_once __DIR__.'/rows.php';
require_once __DIR__.'/whole.php';
require_once __DIR__.'/login-wait.php';

// The suite configuration that `cargo laravel-test suite` writes for one run,
// and the project's hooks. Every runner process reads the same file.
final class Suite
{
    // Set in each forked slot: true when the batch shares the pool's booted state.
    public static bool $sharedBatch = false;
    // The pool's booted Octane worker, inherited by every forked slot.
    public static ?\Laravel\Octane\Worker $worker = null;
    /** @var array<string, array{array, \PDO}> The sessions that ReusesPostgres keeps between applications. */
    public static array $idle = [];
    /** @var array<string, \PDO> The sessions that matchesTemplate() opened, until the case has its answer. */
    private static array $held = [];
    // Result of the pre-boot check, or null until checked. A failed repair requires a migration.
    private static ?bool $ready = null;
    private static bool $outsideRefresh = false;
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
        // The runner empties it.
        if (!self::isTestDatabase($config['database'])) {
            throw new \RuntimeException('Expected a database ending in test or testing, or :memory: for SQLite');
        }
        return self::$config = $config;
    }

    // Keep this in step with is_test_database() in suite.rs.
    private static function isTestDatabase(string $name): bool
    {
        return $name===':memory:' || preg_match('/(?:^|[^a-z0-9])test(?:ing)?(?:\.(?:sqlite3?|db))?$/iD',$name)===1;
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
    //     Suite::loadContexts() gives it the context classes, each one declared when it is used:
    //     PHP stops at one whose test case or trait is gone, so use only those of $files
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

    /**
     * Gives the application of a case to the services that came from the worker's with it: each case of Laravel boots them
     * with its own. Octane does it for some of them, and not for the dispatchers of events and of jobs, whose listeners and
     * jobs would not see what the case binds.
     */
    public static function ownServices(Application $worker, Application $app): void
    {
        static $properties = [];
        foreach ((fn (): array => $this->instances)->call($app) as $service) {
            if (!is_object($service) || $service instanceof Application) continue;
            $class = new \ReflectionClass($service);
            if ($class->isUninitializedLazyObject($service)) continue;
            if (!isset($properties[$service::class])) {
                $properties[$service::class] = [];
                for ($parent = $class; $parent; $parent = $parent->getParentClass()) foreach ($parent->getProperties() as $property) {
                    if (!$property->isStatic() && !$property->isReadOnly() && !$property->isVirtual() && $property->class === $parent->name) $properties[$service::class][] = $property;
                }
            }
            foreach ($properties[$service::class] as $property) {
                if ($property->isInitialized($service) && $property->getRawValue($service) === $worker) $property->setRawValue($service,$app);
            }
        }
    }

    // For a boot hook: run $build only when the files under $paths (folders or files; default: the
    // project's database folder) or $key changed since the last build of the suite database. With null,
    // the files are the database folder, those PHP had loaded once $build ended and $also. The fingerprint is a
    // comment on the PostgreSQL database, written once $build succeeds; tests only ever change the
    // workers' copies.
    public static function freshTemplate(Application $app, \Closure $build, ?array $paths = ['database'], string $key = '', array $also = []): bool
    {
        return self::refreshTemplate($app,$build,$paths,$key,$also);
    }

    private static function refreshTemplate(Application $app, \Closure $build, ?array $paths, string $key, array &$also): bool
    {
        $connection = $app['db']->connection();
        $database = $connection->getDatabaseName();
        $sqlite = $connection->getDriverName()==='sqlite';
        if (!$sqlite && $connection->getDriverName()!=='pgsql' || $database!==self::config()['database']) {
            $build();
            return true;
        }
        $quoted = self::quoted($database);
        // SQLite has no comments: the mark is a file beside the database.
        $file = $sqlite ? self::sqliteFile($database).'.template' : null;
        $current = $sqlite ? (string)@file_get_contents($file) :
            (string)$connection->scalar("select shobj_description(oid,'pg_database') from pg_database where datname = ?",[$database]);
        // "laravel-testing HASH", then the loaded files when $paths is null.
        clearstatcache();
        $known = $paths ?? json_decode(explode(' ',$current,3)[2] ?? '',true);
        if (is_array($known) && $current!=='' && $current===self::templateMark($known,$key,$paths===null,$sqlite)) return false;
        if ($sqlite) @unlink($file);
        else $connection->statement("comment on database $quoted is null");
        $files = self::buildInputs($app,$build,$paths,$key,$sqlite,$also);
        if ($files===null) return true;
        $mark = self::templateMark($files,$key,$paths===null,$sqlite,building:true);
        if ($mark===null) return true;
        if ($sqlite) {
            if (file_put_contents($file,$mark)!==strlen($mark)) throw new \RuntimeException("Cannot mark $database");
        } else $app['db']->connection()->statement("comment on database $quoted is '".str_replace("'","''",$mark)."'");
        return true;
    }

    // The build can add files discovered by the migration children to $also.
    private static function buildInputs(Application $app, \Closure $build, ?array $paths, string $key, bool $sqlite, array &$also): ?array
    {
        $inputs = $paths ?? [...self::loadedFiles($app),...$also];
        $before = self::templateMark($inputs,$key,false,$sqlite,inputsOnly:true);
        $build();
        clearstatcache();
        // Files loaded for the first time by a seeder were not known before the build.
        // Their change time also catches replacements that preserve the modification time.
        if ($before===null || $before!==self::templateMark($inputs,$key,false,$sqlite,inputsOnly:true)) return null;
        return $paths ?? [...self::loadedFiles($app),...$also];
    }

    private static function templateMark(array $paths, string $key, bool $list, bool $sqlite, bool $building = false, bool $inputsOnly = false): ?string
    {
        $paths = array_values(array_unique($paths));
        $hash = hash_init('sha256');
        // Not the database's name: a copy of the database under another name, such as a CI run's, keeps its mark.
        // A previous mark can have a list without installed.json. Never validate it
        // against that old list, even if composer.lock has stayed the same.
        hash_update($hash,'v2 '.PHP_VERSION.' '.$key);
        $ini = [(string)php_ini_loaded_file(),...array_map('trim',explode(',',(string)php_ini_scanned_files()))];
        foreach (array_filter($ini) as $file) {
            hash_update($hash,hash_file('sha256',$file));
            if ($building && self::changedSinceStart($file)) return null;
        }
        // Exclude both the configured path (sidecars and copies) and the resolved
        // target (possibly through a linked folder) from the inputs and ctime checks.
        $outputs = [];
        if ($sqlite) {
            foreach (self::config()['databases'] as $name) {
                $file = self::sqliteFile($name);
                $outputs[] = '~^'.preg_quote($file,'~').'(?:\.template|_test_[0-9]+(?:\.new)?)?(?:-wal|-shm|-journal)?$~D';
                if (($target = realpath($file))!==false && $target!==$file) {
                    $outputs[] = '~^'.preg_quote($target,'~').'(?:-wal|-shm|-journal)?$~D';
                }
                // A build changes its output by design. Only the reusable mark covers it.
                if ($inputsOnly) continue;
                if (!is_file($file) || self::pendingWrites($file)) return null;
                $digest = hash_file('sha256',$file);
                if ($digest===false) return null;
                hash_update($hash,$digest);
            }
        }
        foreach ($paths as $path) {
            $root = self::root().'/'.$path;
            $names = is_dir($root) ? array_map('strval',array_values(iterator_to_array(
                new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($root,\FilesystemIterator::SKIP_DOTS|\FilesystemIterator::FOLLOW_SYMLINKS))))) : (is_file($root) ? [$root] : []);
            // Laravel reads migrations and schema dumps through a linked folder. A broken link has no contents.
            $names = array_filter($names,is_file(...));
            sort($names);
            // Relative names: each runner of a machine checks the project out in a folder of its own.
            foreach ($names as $file) {
                foreach ($outputs as $pattern) if (preg_match($pattern,realpath($file))) continue 2;
                hash_update($hash,substr($file,strlen(self::root()))."\0".hash_file('sha256',$file)."\0");
                if ($building && self::changedSinceStart($file)) return null;
            }
        }
        return 'laravel-testing '.hash_final($hash).($list ? ' '.json_encode($paths,JSON_UNESCAPED_SLASHES|JSON_THROW_ON_ERROR) : '');
    }

    private static function changedSinceStart(string $file): bool
    {
        clearstatcache();
        return (filectime($file) ?: PHP_INT_MAX)>=$_SERVER['REQUEST_TIME'];
    }

    // What a build of the suite database read: the folders of migrations, the PHP files loaded so far,
    // the environment files and the locked packages, relative to the application. Not what changes on
    // every run: the runner's own files, and those Laravel writes.
    private static function loadedFiles(Application $app): array
    {
        // The whole folder: Laravel also loads a file of config/ that did not exist when the template was built.
        $files = ['database','config','.env','.env.testing','composer.lock','vendor/composer/installed.json'];
        foreach ([...$app['migrator']->paths(),...get_included_files()] as $file) {
            $file = realpath($file);
            if (!$file || str_starts_with($file,dirname(__DIR__).'/') || str_starts_with($file,self::temporaryDirectory().'/')) continue;
            // It can be outside the application, as a package of the same repository is.
            for ($base=self::root().'/',$up='';!str_starts_with($file,$base);$base=rtrim(dirname($base),'/').'/') $up .= '../';
            $path = $up.substr($file,strlen($base));
            if (!preg_match('~^(vendor|storage|bootstrap/cache|database|config)/~',$path)) $files[] = $path;
        }
        $files = array_values(array_unique($files));
        sort($files);
        return $files;
    }

    private static function databaseServer(Application $app): string
    {
        $config = $app['db']->connection()->getConfig();
        $server = implode(',',(array)($config['host'] ?? [])).':'.($config['port'] ?? '');
        if (self::usesMysql($app)) $server .= ':'.($config['unix_socket'] ?? '');
        return $server;
    }

    // Held until this process ends: another run could replace any of the worker copies.
    public static function lockDatabase(Application $app): void
    {
        $sqlite = $app['db']->connection()->getDriverName()==='sqlite';
        $server = self::databaseServer($app);
        $locks = [];
        foreach (self::config()['databases'] as $name) {
            $identity = $server.'/'.$name;
            if ($sqlite) {
                if ($name===':memory:') continue;
                $file = self::sqliteFile($name);
                $identity = realpath($file) ?: $file;
            }
            // Two configured paths can name the same SQLite file.
            if (isset($locks[$identity])) continue;
            $path = dirname(self::temporaryDirectory(),2).'/laravel-testing-'.hash('xxh128',$identity).'.lock';
            // In a sticky directory Linux can deny O_CREAT on another user's file.
            // flock needs only a readable descriptor on the local filesystem.
            $lock = @fopen($path,'r');
            if (!$lock) {
                $mask = umask(0022);
                try {
                    $lock = @fopen($path,'x');
                } finally {
                    umask($mask);
                }
                // Another controller may have created it since the first open.
                if (!$lock) $lock = @fopen($path,'r');
            }
            if (!$lock) throw new \RuntimeException("Cannot open the lock file $path");
            if (!flock($lock,LOCK_EX|LOCK_NB)) throw new \RuntimeException("Another run is using the database $name");
            $locks[$identity] = $lock;
        }
        // A program that a case left running has these locks too: end them for both.
        $process = getmypid();
        register_shutdown_function(static function () use ($locks,$process): void {
            if (getmypid()===$process) foreach ($locks as $lock) flock($lock,LOCK_UN);
        });
    }

    // [template]: migrate and seed the suite database once, and keep it while what built it is the same.
    public static function buildTemplate(Application $app): void
    {
        $template = self::config()['template'];
        $connection = $app['db']->connection();
        $sqlite = $connection->getDriverName()==='sqlite';
        $mysql = self::usesMysql($app);
        if (!$sqlite && !$mysql && $connection->getDriverName()!=='pgsql') throw new \RuntimeException('[template] needs PostgreSQL, SQLite, MySQL or MariaDB');
        self::lockDatabase($app);
        if ($mysql) {
            require_once __DIR__.'/mysql.php';
            $server = self::databaseServer($app);
            self::purgeConnections($app);
            MysqlTemplate::guard(static fn()=>self::session($app,'information_schema'),self::config()['database']);
            $connection = $app['db']->connection();
        }
        $main = self::config()['database'];
        $others = array_values(array_diff(self::config()['databases'],[$main]));
        if ($main===':memory:') {
            fwrite(STDERR,"NOTE [template] SQLite :memory: uses Laravel's in-memory migrations.\n");
            return;
        }
        // What follows empties them all, except on MySQL, which returns when there are others.
        foreach ($mysql ? [] : $others as $name) {
            if (!self::isTestDatabase($name)) throw new \RuntimeException('[template] makes the databases of `databases` again, so each name must end with testing or test: "'.$name.'" does not');
        }
        if ($mysql) {
            $settings = $app['config']['database.connections.'.$app['config']['database.default']];
            if ($others || isset($settings['read']) || isset($settings['write'])) {
                fwrite(STDERR,"NOTE [template] uses one MySQL database without replicas. Laravel will migrate.\n");
                return;
            }
            try {
                $pdo = self::session($app,'information_schema');
                if ($pdo->query('select @@lower_case_table_names')->fetchColumn()) {
                    touch(getenv('UNIT_SUITE_QUEUE').'/mysql-fold-names');
                }
                $pdo->exec('create database if not exists `'.str_replace('`','``',$main).'`');
                MysqlTemplate::checkDatabase($pdo,$main);
                $pdo = null;
            } catch (\Throwable $e) {
                fwrite(STDERR,"NOTE [template] {$e->getMessage()}. Laravel will migrate.\n");
                return;
            }
            $role = $connection->scalar('select current_user()',[],false);
            $renew = null;
        } elseif ($sqlite) {
            $missing = array_filter(self::config()['databases'],static fn(string $name): bool => !is_file(self::sqliteFile($name)));
            if ($missing) @unlink(self::sqliteFile($main).'.template');
            foreach ($missing as $database) touch(self::sqliteFile($database));
            $role = null;
            $renew = static function (string $database): void {
                foreach (['','-wal','-shm','-journal'] as $suffix) @unlink(self::sqliteFile($database).$suffix);
                touch(self::sqliteFile($database));
            };
        } else {
            $pdo = self::maintenance($app);
            $missing = array_filter([$main,...$others],static fn(string $name): bool => !self::hasDatabase($pdo,$name));
            if (in_array($main,$missing,true)) $pdo->exec('create database '.self::quoted($main));
            // The mark is on the main database: without the others, it no longer tells what they hold.
            elseif ($missing) $pdo->exec('comment on database '.self::quoted($main).' is null');
            // The role owns what it builds, wherever its name comes from.
            $role = $connection->scalar('select current_user',[],false);
            unset($pdo);
            $renew = static function (string $database) use ($app): void {
                $pdo = self::maintenance($app);
                $pdo->exec('drop database if exists '.self::quoted($database));
                $pdo->exec('create database '.self::quoted($database));
            };
        }
        $inputs = self::migrationInputs($app);
        // Unlike a mark in a table, this cannot collide with an application table. Never
        // trust a mark on its own: a user could have replaced the database between runs.
        $mysqlFile = null;
        if ($mysql && self::hook('prepare')===null) {
            $directory = $app->storagePath('framework/testing');
            $mysqlFile = $directory.'/mysql-'.hash('xxh128',$server.'/'.$main).'.template';
            $key = serialize([$template,$role,self::declaredVariables($app)]);
            clearstatcache();
            // Keep the observed migrate:fresh duration separate from the correctness digest.
            [$duration,$mark] = array_pad(explode("\n",(string)@file_get_contents($mysqlFile),2),2,'');
            $migrationNs = (int)$duration;
            $oversize = str_starts_with($mark,'oversize ');
            if ($oversize) $mark = substr($mark,9);
            $known = json_decode(explode(' ',$mark,3)[2] ?? '',true);
            if (is_array($known)) {
                try {
                    if ($oversize && $mark===self::templateMark($known,$key.$inputs.'oversize',true,false)) {
                        fwrite(STDERR,"NOTE [template] Previous build exceeded 1024 seed rows per table. Laravel will migrate.\n");
                        return;
                    }
                    $state = MysqlTemplate::capture(self::session($app,$main),$main);
                    if ($mark===self::templateMark($known,$key.$inputs.hash('sha256',serialize($state)),true,false)) {
                        self::saveStates('mysql-state',$state+['migrationNs'=>$migrationNs]);
                        file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-inputs',$inputs);
                        self::purgeConnections($app);
                        return;
                    }
                } catch (\Exception $error) {
                    fwrite(STDERR,"NOTE [template] Cannot verify the MySQL template: {$error->getMessage()}. Rebuilding.\n");
                }
            }
            @unlink($mysqlFile);
        }
        $options = ['--force'=>true];
        if ($template['seed'] || $template['seeder']!==null) $options['--seed'] = true;
        if ($template['seeder']!==null) $options['--seeder'] = $template['seeder'];
        $migrationNs = 0;
        $paths = $template['paths'];
        $build = static function () use ($app,$options,$renew,$others,$sqlite,$mysql,&$inputs,&$paths,&$migrationNs): void {
            if (!$sqlite && !$mysql) self::adviseServer(self::maintenance($app));
            $migrate = static function (Application $app) use ($options,$renew,$others): int {
                // migrate:fresh empties only the main database: the migrations of another connection start from nothing too.
                foreach ($others as $database) $renew($database);
                $kernel = $app->make(\Illuminate\Contracts\Console\Kernel::class);
                $start = hrtime(true);
                if ($kernel->call('migrate:fresh',$options)!==0) throw new \RuntimeException("Cannot migrate the suite database:\n".$kernel->output());
                return hrtime(true)-$start;
            };
            if (self::hook('boot')!==null) {
                $migrationNs = $migrate($app);
            } else {
                // Both children start with the controller's state. Neither can leave a seeder counter,
                // Eloquent resolver or open session in the controller or the other child.
                self::purgeConnections($app);
                foreach ([false,true] as $again) {
                    [$inputs,$files,$elapsed] = self::buildInChild($app,$migrate,$again ? $inputs : null);
                    if ($elapsed!==null) $migrationNs = $elapsed;
                    $paths = array_unique([...$paths,...$files]);
                }
            }
            if (!$sqlite && !$mysql) foreach (self::config()['databases'] as $database) self::stopAutovacuum(self::session($app,$database));
        };
        if ($mysqlFile!==null) {
            $files = self::buildInputs($app,$build,null,$key,false,$paths);
        } else {
            self::refreshTemplate($app,$build,null,serialize([$template,$role,self::declaredVariables($app),'isolated seeders']),$paths);
        }
        file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-inputs',$inputs);
        if ($mysql && self::hook('prepare')===null) {
            try {
                try {
                    $state = MysqlTemplate::capture(self::session($app,$main),$main);
                    $digest = hash('sha256',serialize($state));
                } catch (MysqlSeedLimit $limit) {
                    // Only cache deterministic refusals. Lock waits and other errors can pass.
                    $digest = 'oversize';
                }
                if ($files!==null && (is_dir($directory) || @mkdir($directory,0700,true))) {
                    $mark = self::templateMark($files,$key.$inputs.$digest,true,false,building:true);
                    if ($mark!==null) {
                        if (isset($limit)) $mark = 'oversize '.$mark;
                        $mark = $migrationNs."\n".$mark;
                        if (@file_put_contents("$mysqlFile.new",$mark)===strlen($mark)) @rename("$mysqlFile.new",$mysqlFile);
                    }
                }
                if (isset($limit)) throw $limit;
                self::saveStates('mysql-state',$state+['migrationNs'=>$migrationNs]);
                if (!self::savedStates('mysql-state')) throw new \RuntimeException('Cannot save MySQL template state');
            } catch (\Throwable $e) {
                fwrite(STDERR,"NOTE [template] {$e->getMessage()}. Laravel will migrate.\n");
            }
        } elseif (self::hook('prepare')===null && !$sqlite) file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-state',serialize(self::templateStates($app)));
        // PostgreSQL copies a database only while nobody is connected to it.
        self::purgeConnections($app);
        if ($sqlite) {
            // Compare against the snapshot, never against a file a hook or case could have changed since.
            $hashes = [];
            foreach (self::config()['databases'] as $name) {
                $file = self::sqliteFile($name);
                $hashes[$name] = hash_file('xxh128',$file);
            }
            self::saveStates('sqlite-state',$hashes);
        }
    }

    // [template]: say when PostgreSQL waits long for the disk. Only its owner knows what else is in the server.
    private static function adviseServer(\PDO $pdo): void
    {
        $times = [];
        try {
            if ($pdo->query('show fsync')->fetchColumn()!=='on') return;
            $pdo->exec('set synchronous_commit = on');
            for ($i=0;$i<4;++$i) {
                $start = hrtime(true);
                // It commits a record in the log that no database reads.
                $pdo->query("select pg_logical_emit_message(true,'laravel-testing','')")->fetchAll();
                $times[] = (hrtime(true)-$start)/1e6;
            }
        } catch (\PDOException) {
            return;
        }
        if (min($times)>=1) fwrite(STDERR,sprintf("NOTE PostgreSQL waits %.1f ms for the disk each time, and a copy of a database waits for each file. ".
            "If this server has only databases for tests, fsync = off and full_page_writes = off in its configuration avoid it\n",min($times)));
    }

    // On the second boot the application can read settings from the newly populated database.
    // Send back the files of both builds so a change to either invalidates the mark.
    private static function buildInChild(Application $app, \Closure $migrate, ?string $previous): array
    {
        $result = self::temporaryDirectory().'/build-'.bin2hex(random_bytes(8));
        $pid = pcntl_fork();
        if ($pid===-1) throw new \RuntimeException('Cannot fork to build the template');
        if (!$pid) {
            try {
                if ($previous!==null) {
                    $app = require self::root().'/bootstrap/app.php';
                    $app->make(\Illuminate\Contracts\Console\Kernel::class)->bootstrap();
                }
                $inputs = self::migrationInputs($app);
                $elapsed = $previous!==$inputs ? $migrate($app) : null;
                self::purgeConnections($app);
                file_put_contents($result,json_encode([$inputs,self::loadedFiles($app),$elapsed],JSON_THROW_ON_ERROR));
            } catch (\Throwable $error) {
                fwrite(STDERR,"Building the template: $error\n");
                exit(1);
            }
            exit(0);
        }
        if (pcntl_waitpid($pid,$status)!==$pid || !pcntl_wifexited($status) || pcntl_wexitstatus($status)!==0 || !is_file($result)) {
            throw new \RuntimeException('Cannot build the template');
        }
        return json_decode(file_get_contents($result),true,flags:JSON_THROW_ON_ERROR);
    }

    // Autovacuum sees the tables of a copy empty, or full of rows that no case committed: from then on PostgreSQL plans each
    // query for one row, and a join of some hundreds can take a second. Without statistics it supposes ten pages.
    private static function stopAutovacuum(\PDO $pdo): void
    {
        $tables = $pdo->query("select format('%I.%I',n.nspname,c.relname) from pg_class c join pg_namespace n on n.oid = c.relnamespace
            where n.nspname not in ('pg_catalog','information_schema','pg_toast') and c.relkind = 'r' and c.relpersistence <> 't'
            and pg_has_role(c.relowner,'usage')")->fetchAll(\PDO::FETCH_COLUMN);
        foreach ($tables as $table) $pdo->exec("alter table $table set (autovacuum_enabled = false)");
    }

    // The variables that the application's environment files name, with the values that they have: the shell's
    // win over the files'. Not what only says how to reach the server.
    private static function declaredVariables(Application $app): array
    {
        $names = [];
        // Laravel loads one of them, but the application can read a name of the other from the shell.
        foreach (array_unique(['.env','.env.testing',$app->environmentFile()]) as $file) {
            // A named pipe, as some secret managers make, could wait for a writer.
            if (!is_file($app->environmentPath().'/'.$file)) continue;
            try {
                $names += \Dotenv\Dotenv::createArrayBacked($app->environmentPath(),$file)->safeLoad();
            } catch (InvalidFileException) {
                // Not the one that Laravel loaded.
            }
        }
        // Each run has a temporary directory of its own. The command gives its path as the system does, with links.
        $temporary = [self::temporaryDirectory(),(string)getenv('UNIT_SUITE_TEMP')];
        $values = [];
        foreach (array_diff_key($names,['DB_HOST'=>1,'DB_PORT'=>1,'DB_SOCKET'=>1,'DB_DATABASE'=>1,'DB_PASSWORD'=>1]) as $name=>$_) {
            $value = Env::getRepository()->get((string)$name);
            $values[$name] = $value===null ? null : str_replace($temporary,'',$value);
        }
        ksort($values);
        return $values;
    }

    private static function mysqlCopy(Application $app, string $token, bool $fresh = false): bool
    {
        $state = self::savedStates('mysql-state');
        if (!$state) return false;
        require_once __DIR__.'/mysql.php';
        try {
            $copy = self::workerDatabase(self::config()['database'],$token);
            $start = hrtime(true);
            MysqlTemplate::restore(self::session($app,'information_schema'),$state,$copy,$fresh,self::connected($app,[$copy]));
            $elapsed = hrtime(true)-$start;
            // Advise once across all pools. Never run a second migration for a timing sample.
            if ($state['migrationNs']>0 && $elapsed>$state['migrationNs'] &&
                @mkdir(getenv('UNIT_SUITE_QUEUE').'/mysql-slow',0700)) {
                fwrite(STDERR,sprintf("NOTE [template] MySQL %s took %.1f ms, longer than migrate:fresh at build time (%.1f ms). Compare without [template].\n",
                    $fresh ? 'copy and verification' : 'check and repair',$elapsed/1e6,$state['migrationNs']/1e6));
            }
            return true;
        } catch (\Throwable $e) {
            // A later refresh checks the whole worker again before it can skip migration.
            fwrite(STDERR,"NOTE [template] {$e->getMessage()}. Laravel will migrate.\n");
            return false;
        }
    }

    private static function usesMysql(Application $app): bool
    {
        return in_array($app['db']->connection()->getDriverName(),['mysql','mariadb'],true);
    }

    public static function prepareWorker(Application $app, int $token): void
    {
        ParallelTesting::resolveTokenUsing(static fn()=>$token);
        ParallelTesting::callSetUpProcessCallbacks();
        // Let the project create and populate its own databases first.
        $driver = $app['db']->connection()->getDriverName();
        if (!in_array($driver,['pgsql','mysql','mariadb'],true)) return;
        try {
            $pdo = self::session($app,$driver==='pgsql' ? 'postgres' : 'information_schema');
            foreach (self::config()['databases'] as $name) {
                $copy = self::workerDatabase($name,$token);
                if ($driver==='pgsql') {
                    if (!self::hasDatabase($pdo,$copy)) $pdo->exec('create database '.self::quoted($copy));
                } else {
                    $pdo->exec('create database if not exists `'.str_replace('`','``',$copy).'`');
                }
            }
        } catch (\PDOException $e) {
            // The account may only have access to pre-provisioned copies.
            fwrite(STDERR,"Cannot create databases for worker $token: {$e->getMessage()}\n");
        }
    }

    // [template]: one worker's copy of every suite database.
    public static function copyTemplate(Application $app, int $token): void
    {
        if (self::usesMysql($app)) {
            if (!self::mysqlCopy($app,(string)$token,true)) {
                self::prepareWorker($app,$token);
            }
            return;
        }
        if (self::usesSqlite($app)) {
            if (self::config()['database']!==':memory:') self::copyFiles($token);
            return;
        }
        $pdo = self::maintenance($app);
        foreach (self::config()['databases'] as $database) {
            $copy = self::workerDatabase($database,$token);
            self::clearReplacements($pdo,$copy,timeout:30);
            self::copyDatabase($pdo,$database,$copy);
        }
    }

    // A disconnected backend can finish CREATE DATABASE after PHP dies. Keep a session
    // lock on the maintenance connection through CREATE, both renames and DROP. The
    // next cleanup then sees the completed command even if it started before it ended.
    private static function clearReplacements(\PDO $pdo, string $copy, int $timeout = 5): void
    {
        if (strlen($copy.'_new')>63) throw new \RuntimeException("The database name $copy is too long");
        // SET LOCAL and the lock must reach the same backend even under transaction pooling.
        // The session lock itself must outlive this transaction for CREATE DATABASE.
        $pdo->beginTransaction();
        try {
            $pdo->exec("set local lock_timeout = '{$timeout}s'");
            $pdo->query('select pg_advisory_lock(hashtextextended('.$pdo->quote('laravel-testing/'.$copy).',0))')->fetchColumn();
            $pdo->commit();
        } catch (\PDOException $error) {
            if ($pdo->inTransaction()) $pdo->rollBack();
            if ($error->getCode()!=='55P03') throw $error;
            throw new ReplacementLockTimeout("Timed out waiting for the replacement lock for $copy. Check for another worker or a retained session lock. Use a direct PostgreSQL connection or PgBouncer session pooling instead of transaction pooling.",0,$error);
        }
        foreach (['_new','_was'] as $suffix) {
            $pdo->exec('drop database if exists '.self::quoted($copy.$suffix));
        }
    }

    // Only an interrupted or failed replacement leaves its marker. Reconstruct the
    // names from the controller configuration, never from a worker-provided path.
    public static function finishReplacements(Application $app, int $workers): void
    {
        $queue = getenv('UNIT_SUITE_QUEUE');
        for ($token=1;$token<=$workers;++$token) {
            $pending = "$queue/replacing-$token";
            if (!is_file($pending)) continue;
            $pdo = self::maintenance($app);
            $complete = true;
            foreach (self::config()['databases'] as $database) {
                try {
                    self::clearReplacements($pdo,self::workerDatabase($database,$token));
                } catch (ReplacementLockTimeout $error) {
                    $complete = false;
                    fwrite(STDERR,"NOTE [template] {$error->getMessage()} Cleanup will retry at the next run.\n");
                }
            }
            if ($complete) unlink($pending);
        }
    }

    private static function usesSqlite(Application $app): bool
    {
        return $app['db']->connection()->getDriverName()==='sqlite';
    }

    // Where Laravel finds the file of an SQLite database: its path, or its path in the application.
    private static function sqliteFile(string $database): string
    {
        $path = str_starts_with($database,'/') ? $database : self::root().'/'.$database;
        return (realpath(dirname($path)) ?: dirname($path)).'/'.basename($path);
    }

    // Laravel gives the URL precedence over database. Resolve only URLs of this
    // suite so an unrelated connection keeps its own configuration and lazy errors.
    private static function templateSettings(array|string $settings): array|string
    {
        try {
            $parsed = is_array($settings) && empty($settings['url']) ? $settings : (new ConfigurationUrlParser)->parseConfiguration($settings);
        } catch (\Throwable) {
            return $settings;
        }
        if (($parsed['driver'] ?? null)==='sqlite' && self::sqliteTemplate($parsed['database'] ?? null)!==null) return $parsed;
        if (in_array($parsed['driver'] ?? null,['mysql','mariadb'],true) && is_string($parsed['database'] ?? null)) {
            foreach (self::config()['databases'] as $name) {
                if ($parsed['database']===$name) return $parsed;
                if (strcasecmp($parsed['database'],$name)===0 && is_file(getenv('UNIT_SUITE_QUEUE').'/mysql-fold-names')) {
                    $parsed['database'] = $name;
                    return $parsed;
                }
            }
        }
        return $settings;
    }

    private static function sqliteTemplate(mixed $value): ?string
    {
        if (!is_string($value) || $value==='') return null;
        $path = self::sqliteFile($value);
        foreach (self::config()['databases'] as $name) {
            $file = self::sqliteFile($name);
            if ($file===$path || (($real = realpath($file))!==false && $real===realpath($path))) return $name;
        }
        return null;
    }

    private static function pendingWrites(string $file): bool
    {
        return @filesize("$file-wal") || @filesize("$file-journal");
    }

    // Stage all files before replacing any. Initial preparation must fail if there is no safe
    // snapshot. Between cases Laravel can still migrate the worker's existing file.
    private static function copyFiles(int|string $token): void
    {
        clearstatcache();
        $hashes = self::savedStates('sqlite-state');
        $copies = [];
        foreach (self::config()['databases'] as $database) {
            $source = self::sqliteFile($database);
            $copy = self::sqliteFile(self::workerDatabase($database,$token));
            if (self::pendingWrites($source)) throw new \RuntimeException("Another program is using the database $database");
            if (is_link($copy) || is_link("$copy.new")) throw new \RuntimeException("Unexpected link for $copy");
            if (!copy($source,"$copy.new")) throw new \RuntimeException("Cannot copy the database $database");
            if (self::config()['template']!==null &&
                (empty($hashes[$database]) || hash_file('xxh128',"$copy.new")!==$hashes[$database] || self::pendingWrites($source))) {
                throw new \RuntimeException("The template $database changed during the run. Disable writes during application boot or run without [template].");
            }
            $copies[] = $copy;
        }
        foreach ($copies as $copy) {
            foreach (['-wal','-shm','-journal'] as $suffix) {
                if (file_exists($copy.$suffix) && !unlink($copy.$suffix)) throw new \RuntimeException("Cannot remove $copy$suffix");
            }
            if (!rename("$copy.new",$copy)) throw new \RuntimeException("Cannot replace the database $copy");
        }
    }

    // A disconnected persistent PDO can still refer to the unlinked file, even when the new
    // file matches byte for byte. Look at read/write options and the Octane slot as well.
    private static function persistentSqlite(Application $app): bool
    {
        foreach ([$app,self::$worker?->application()] as $context) {
            if (!$context) continue;
            foreach ($context['config']['database.connections'] as $config) {
                if (($config['driver'] ?? null)!=='sqlite') continue;
                $persistent = false;
                array_walk_recursive($config,static function ($value,$key) use (&$persistent): void {
                    if ($key===\PDO::ATTR_PERSISTENT && $value) $persistent = true;
                });
                if ($persistent) return true;
            }
        }
        return false;
    }

    // Null when it could not be read.
    private static function savedStates(string $name): ?array
    {
        return @unserialize((string)@file_get_contents(getenv('UNIT_SUITE_QUEUE')."/$name"),['allowed_classes'=>false]) ?: null;
    }

    private static function saveStates(string $name, array $states): void
    {
        $path = getenv('UNIT_SUITE_QUEUE')."/$name";
        if (@file_put_contents("$path.new",serialize($states))) rename("$path.new",$path);
    }

    // [template]: whether this worker's databases still are what the template held when it was copied.
    private static function matchesTemplate(Application $app): bool
    {
        if (self::usesSqlite($app)) {
            if (self::persistentSqlite($app)) return false;
            clearstatcache();
            $hashes = self::savedStates('sqlite-state');
            foreach (self::config()['databases'] as $database) {
                $copy = self::sqliteFile(self::workerDatabase($database,(string)getenv('TEST_TOKEN')));
                // What is not in the database's own file yet is a change too.
                if (empty($hashes[$database]) || self::pendingWrites($copy) || !is_file($copy) || is_link($copy) ||
                    hash_file('xxh128',$copy)!==$hashes[$database]) return false;
            }
            return true;
        }
        $states = self::savedStates('template-state');
        if (!$states) return false;
        require_once __DIR__.'/template.php';
        // Up to which transaction each database is known to hold its state.
        $checked = self::savedStates('checked-'.getenv('TEST_TOKEN')) ?? [];
        try {
            foreach ($states as [$database,$state]) {
                $checked[$database] ??= null;
                self::$held[$database] ??= self::session($app,self::workerDatabase($database,(string)getenv('TEST_TOKEN')));
                if (!TemplateState::restore(self::$held[$database],$state,$checked[$database])) return false;
            }
        } catch (\PDOException) {
            return false;
        }
        self::saveStates('checked-'.getenv('TEST_TOKEN'),$checked);
        return true;
    }

    // [template]: before the application of a case that refreshes its database boots, which can connect to it.
    // holdsTemplate() asks again when Laravel is about to migrate: the case can have changed it by then.
    public static function readyDatabases(string $class, \Closure $beforeDestroy): void
    {
        if (self::config()['database']===':memory:') return;
        // A case outside RefreshDatabase can commit between two that use it. Laravel's
        // process-wide flag would otherwise bypass both our checks and migrate:fresh.
        // DatabaseTruncation also reads the flag. Leave it to Laravel until a refresh actually follows.
        if (self::config()['template']===null) return;
        $traits = class_uses_recursive($class);
        if (!isset($traits[RefreshDatabase::class])) {
            self::$outsideRefresh = true;
            self::$ready = null;
            self::$held = [];
            return;
        }
        $lazy = self::$outsideRefresh && RefreshDatabaseState::$migrated && isset($traits[LazilyRefreshDatabase::class]);
        if (self::$outsideRefresh) {
            self::$outsideRefresh = false;
            RefreshDatabaseState::$migrated = false;
        }
        if (self::$ready!==null || RefreshDatabaseState::$migrated || !in_array(UsesTemplateCopy::class,class_uses($class),true) ||
            self::hook('prepare')!==null || getenv('UNIT_TIA_DIR')) return;
        // The last cases of this worker built another database: a copy would be one more thing that they drop.
        if (strlen((string)@file_get_contents(getenv('UNIT_SUITE_QUEUE').'/others-'.getenv('TEST_TOKEN')))>1) return;
        $app = self::$worker->application();
        self::$ready = self::usesMysql($app) ? self::mysqlCopy($app,(string)getenv('TEST_TOKEN')) :
            (self::matchesTemplate($app) || self::copyAgain($app));
        if ($lazy && self::$ready) {
            // Only a verified copy is safe for truncation. Register before Laravel
            // clears lazilyRefreshed so an unused refresh remains pending.
            $beforeDestroy(static function (): void {
                if (!RefreshDatabaseState::$lazilyRefreshed) {
                    RefreshDatabaseState::$migrated = true;
                    self::$outsideRefresh = true;
                    self::$ready = null;
                    self::$held = [];
                }
            });
        }
    }

    private static function connected(Application $app, array $copies): bool
    {
        // A case that has already connected can have left something in its session, which migrate:fresh keeps.
        foreach ($app['db']->getConnections() as $connection) {
            if (in_array($connection->getDatabaseName(),$copies,true) &&
                ($connection->getRawPdo() instanceof \PDO || $connection->getRawReadPdo() instanceof \PDO)) return true;
        }
        return false;
    }

    // [template]: replace this worker's databases, which a case has changed, with new copies: a small part of what
    // migrating them takes. False when something still uses them: Laravel migrates.
    private static function copyAgain(Application $app): bool
    {
        $token = (string)getenv('TEST_TOKEN');
        $copies = array_map(static fn(string $database): string => self::workerDatabase($database,$token),self::config()['databases']);
        if (self::usesSqlite($app)) {
            if (self::persistentSqlite($app)) return false;
            foreach ([$app,self::$worker?->application()] as $context) {
                if (!$context) continue;
                foreach ($context['db']->getConnections() as $connection) {
                    // A read handle need not name the write database, and an alias can use another path.
                    if ($connection->getDriverName()==='sqlite' &&
                        ($connection->getRawPdo() instanceof \PDO || $connection->getRawReadPdo() instanceof \PDO)) return false;
                }
            }
            try {
                self::copyFiles($token);
                return true;
            } catch (\RuntimeException|\ErrorException) {
                return false;
            }
        }
        if (self::connected($app,$copies)) return false;
        self::$idle = self::$held = [];
        try {
            $pdo = self::maintenance($app);
            $names = implode(',',array_map($pdo->quote(...),$copies));
            // The sessions that this process closed can take a moment to end.
            for ($i=0;$pdo->query("select exists (select from pg_stat_activity where datname in ($names))::int")->fetchColumn();++$i) {
                if ($i===0) gc_collect_cycles();
                if ($i===40) return false;
                usleep(2500);
            }
            // Until the copies are complete, nobody has compared them.
            @unlink(getenv('UNIT_SUITE_QUEUE')."/checked-$token");
            $checked = [];
            $pending = getenv('UNIT_SUITE_QUEUE')."/replacing-$token";
            if (!touch($pending)) return false;
            foreach (self::config()['databases'] as $i=>$database) {
                $changed = $copies[$i].'_was';
                $next = $copies[$i].'_new';
                if (strlen($next)>63) return false;
                self::clearReplacements($pdo,$copies[$i]);
                // Through the log, a small copy does not wait for a checkpoint, which the other workers make long.
                $small = $pdo->query('select pg_database_size('.$pdo->quote($database).') < 32*1024*1024')->fetchColumn();
                self::createCopy($pdo,$database,$next,$small ? 'wal_log' : 'file_copy');
                // Even if this worker dies between the renames, the next case has a database.
                $pdo->beginTransaction();
                $pdo->exec('alter database '.self::quoted($copies[$i]).' rename to '.self::quoted($changed));
                $pdo->exec('alter database '.self::quoted($next).' rename to '.self::quoted($copies[$i]));
                $pdo->commit();
                $pdo->exec('drop database '.self::quoted($changed));
                $checked[$database] = $pdo->query('select pg_snapshot_xmin(pg_current_snapshot())::text')->fetchColumn();
            }
            unlink($pending);
            self::saveStates("checked-$token",$checked);
        } catch (ReplacementLockTimeout $error) {
            fwrite(STDERR,"NOTE [template] {$error->getMessage()} Laravel will migrate.\n");
            return false;
        } catch (\PDOException) {
            return false;
        }
        return true;
    }

    // What TemplateState compares, of every suite database, or false when one of them cannot be compared.
    private static function templateStates(Application $app): array|false
    {
        require_once __DIR__.'/template.php';
        $states = [];
        try {
            foreach (self::config()['databases'] as $database) {
                $state = TemplateState::capture(self::session($app,$database));
                if ($state===null) return false;
                $states[] = [$database,$state];
            }
        } catch (\PDOException) {
            return false;
        }
        return $states;
    }

    // [template]: what migrate:fresh builds from that the mark of the template does not cover: the folders of
    // migrations and the configuration of the application that runs it. It is the same for the one that built
    // the template and for a case's, unless the project changes something for its cases.
    private static function migrationInputs(Application $app): string
    {
        $token = (string)getenv('TEST_TOKEN');
        $names = [];
        if ($token!=='') foreach (self::config()['databases'] as $name) $names[self::workerDatabase($name,$token)] = $name;
        $settings = $app['config']->all();
        if (self::usesSqlite($app) || self::usesMysql($app)) {
            foreach ($settings['database']['connections'] as &$connection) {
                $connection = self::templateSettings($connection);
                if (($connection['driver'] ?? null)!=='sqlite') continue;
                array_walk_recursive($connection,static function (&$value,$key): void {
                    if ($key==='database') $value = self::sqliteTemplate($value) ?? $value;
                });
            }
            unset($connection);
        }
        $config = \Illuminate\Support\Arr::dot($settings);
        // Laravel's parallel testing gives each worker its own, before each case.
        unset($config['cache.prefix'],$config['view.compiled']);
        foreach ($config as &$value) {
            // A slot's temporary directory is inside the run's.
            if (is_string($value)) $value = $names[$value] ?? preg_replace('~/unit-[a-f0-9]{24}(?=/|$)~D','',$value);
            elseif (is_object($value)) {
                try {
                    $value = serialize($value);
                } catch (\Throwable) {
                    $value = $value::class;
                }
            }
        }
        unset($value);
        ksort($config);
        // In their order: of two migrations with one name, Laravel keeps the last.
        return hash('xxh128',serialize([$config,$app->databasePath(),$app['migrator']->paths()]));
    }

    // A class or a trait of the project with an artisan() that is not Laravel's. Its types can be any, and PHP
    // refuses a subclass whose own artisan() does not have them: UsesTemplateCopy is not for it.
    public static function ownArtisan(string $type): bool
    {
        return method_exists($type,'artisan') &&
            (new \ReflectionMethod($type,'artisan'))->getFileName()!==(new \ReflectionClass(InteractsWithConsole::class))->getFileName();
    }

    // [template]: the class of a case that refreshes its database, with the trait that asks holdsTemplate().
    // A test case with its own artisan(), or with private members in its traits, stays as it is and migrates.
    public static function templateClass(string $class): string
    {
        static $classes = [];
        if (isset($classes[$class])) return $classes[$class];
        // It has the trait already.
        if (TestClass::has($class)) return $class;
        if (self::config()['template']===null || !self::$worker || !isset(class_uses_recursive($class)[RefreshDatabase::class]) ||
            self::ownArtisan($class)) {
            return $classes[$class] = $class;
        }
        // Pest's hooks run with the scope of the test's class: in a subclass they do not reach its private
        // members, which are those of its traits.
        $private = static function (string $name): array {
            $type = new \ReflectionClass($name);
            $own = [];
            foreach ([...$type->getReflectionConstants(),...$type->getProperties(),...$type->getMethods()] as $member) {
                if ($member->isPrivate() && $member->getDeclaringClass()->getName()===$name) $own[] = $member::class.' '.$member->getName();
            }
            return $own;
        };
        if (array_diff($private($class),$private(FeatureLifecycle::class))) return $classes[$class] = $class;
        $name = 'Template'.hash('xxh64',$class);
        eval('namespace '.__NAMESPACE__."; final class $name extends \\$class { use UsesTemplateCopy; }");
        return $classes[$class] = __NAMESPACE__.'\\'.$name;
    }

    // [template]: whether this worker's databases are what migrate:fresh would build with these options. The
    // copies are, until a case commits a change, and then a new copy is. In any doubt Laravel migrates.
    public static function holdsTemplate(Application $app, array $options): bool
    {
        $ready = self::$ready;
        self::$ready = null;
        $others = getenv('UNIT_SUITE_QUEUE').'/others-'.getenv('TEST_TOKEN');
        if (!self::buildsTemplate($app,$options)) {
            @file_put_contents($others,'.',FILE_APPEND);
            self::$held = [];
            return false;
        }
        @unlink($others);
        // Do not wait on the same lock again when Laravel asks to migrate.
        if ($ready===false) {
            self::$held = [];
            return false;
        }
        if (self::usesMysql($app)) return self::mysqlCopy($app,(string)getenv('TEST_TOKEN'));
        $holds = self::matchesTemplate($app) || self::copyAgain($app);
        self::$held = [];
        return $holds;
    }

    // [template]: whether migrate:fresh would build the template with these options.
    private static function buildsTemplate(Application $app, array $options): bool
    {
        $template = self::config()['template'];
        if (self::config()['database']===':memory:' || $template===null || self::hook('prepare')!==null || !self::$worker) return false;
        // --tia-record: the case is recorded with what its migrations and seeders run.
        if (getenv('UNIT_TIA_DIR')) return false;
        $connection = $app['config']['database.default'];
        if ($app['config']["database.connections.$connection.database"]!==self::workerDatabase(self::config()['database'],(string)getenv('TEST_TOKEN'))) return false;
        // A connection that names a suite database itself, also in its URL, does not use this worker's copy.
        $copies = true;
        try {
            foreach ($app['config']['database.connections'] as $settings) {
                $settings = (new ConfigurationUrlParser)->parseConfiguration($settings);
                $sqlite = ($settings['driver'] ?? null)==='sqlite';
                array_walk_recursive($settings,static function (mixed $value, int|string $key) use (&$copies,$sqlite): void {
                    if ($key==='database' && (in_array($value,self::config()['databases'],true) ||
                        ($sqlite && self::sqliteTemplate($value)!==null))) $copies = false;
                });
            }
        } catch (\Throwable) {
            // Laravel reads a connection only when somebody uses it: one that cannot be read is not this case's error.
            return false;
        }
        if (!$copies) return false;
        $events = [MigrationsStarted::class,MigrationsEnded::class,MigrationStarted::class,MigrationEnded::class,MigrationSkipped::class,
            NoPendingMigrations::class,DatabaseRefreshed::class];
        // Laravel sends this one only after loading a schema file, from this folder. Packages such as
        // spatie/laravel-settings listen to it in every application.
        if (is_dir($app->databasePath('schema'))) $events[] = SchemaLoaded::class;
        foreach ($events as $event) {
            if ($app['events']->hasListeners($event)) return false;
        }
        $seeder = static fn(mixed $class, mixed $seed): ?string => $class ? ltrim((string)$class,'\\') : ($seed ? 'Database\Seeders\DatabaseSeeder' : null);
        if (array_diff_key(array_filter($options),['--seed'=>1,'--seeder'=>1]) ||
            $seeder($options['--seeder'] ?? null,$options['--seed'] ?? false)!==$seeder($template['seeder'],$template['seed'])) return false;
        return self::migrationInputs($app)===@file_get_contents(getenv('UNIT_SUITE_QUEUE').'/template-inputs');
    }

    // A session of its own in the server's maintenance database.
    private static function maintenance(Application $app): \PDO
    {
        return self::session($app,'postgres');
    }

    // A session of its own in a database of the default connection's server.
    private static function session(Application $app, string $database): \PDO
    {
        $config = $app['db']->connection()->getConfig();
        // The runner reads the errors as exceptions, whatever the application's connection does.
        $options = [\PDO::ATTR_ERRMODE=>\PDO::ERRMODE_EXCEPTION,\PDO::ATTR_PERSISTENT=>false]+($config['options'] ?? []);
        $connection = $app['db.factory']->make(['database'=>$database,'options'=>$options]+$config,'laravel-testing');
        $pdo = $connection->getPdo();
        // The connection is in a cycle with its grammar: without this, the session would last until PHP collects it.
        $connection->disconnect();
        return $pdo;
    }

    // A name of PostgreSQL in a statement.
    private static function quoted(string $name): string
    {
        return '"'.str_replace('"','""',$name).'"';
    }

    private static function hasDatabase(\PDO $pdo, string $name): bool
    {
        $found = $pdo->prepare('select 1 from pg_database where datname = ?');
        $found->execute([$name]);
        return (bool)$found->fetchColumn();
    }

    private static function purgeConnections(Application $app): void
    {
        foreach (array_keys($app['db']->getConnections()) as $name) $app['db']->purge($name);
    }

    // For a prepare hook: copy a PostgreSQL template into a worker database. The previous copy is only
    // renamed here; run.php drops it once the pools run, off the path to the first case.
    public static function copyDatabase(\PDO $pdo, string $template, string $copy): void
    {
        $old = $copy.'_old';
        if (strlen($old)>63) throw new \RuntimeException("The database name $copy is too long");
        if (self::hasDatabase($pdo,$copy)) {
            $pdo->exec('drop database if exists '.self::quoted($old));
            $pdo->exec('alter database '.self::quoted($copy).' rename to '.self::quoted($old));
            file_put_contents(self::temporaryDirectory().'/old-databases',$old."\n",FILE_APPEND|LOCK_EX);
        }
        self::createCopy($pdo,$template,$copy);
    }

    private static function createCopy(\PDO $pdo, string $template, string $copy, string $strategy = 'file_copy'): void
    {
        $create = 'create database '.self::quoted($copy).' template '.self::quoted($template).' strategy '.$strategy;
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
            if (self::hasDatabase($pdo,$copy)) throw $cloning;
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
            $connection->statement('drop database if exists '.self::quoted($old));
        }
        unlink($list);
        $connection->disconnect();
    }

    // Worker N uses `<name>_test_N` for every suite database, as Laravel's parallel testing does.
    public static function workerDatabase(string $name, int|string $slot): string
    {
        return $name===':memory:' ? $name : $name.'_test_'.$slot;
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
            $original = $settings;
            if (self::config()['template']!==null) $settings = self::templateSettings($settings);
            $driver = $settings['driver'] ?? null;
            if (self::config()['template']!==null && in_array($driver,['sqlite','mysql','mariadb'],true)) {
                array_walk_recursive($settings,static function (&$value,$key) use ($slot,$driver,$names): void {
                    if ($key!=='database') return;
                    $name = $driver==='sqlite' ? self::sqliteTemplate($value) : $value;
                    if (in_array($name,$names,true)) $value = self::workerDatabase($name,$slot);
                });
            } elseif (in_array($settings['database'] ?? null,$names,true)) {
                $settings['database'] = self::workerDatabase($settings['database'],$slot);
            }
            if ($original===$settings) continue;
            // A provider can resolve a named or split connection at boot, including a custom
            // driver. Updating the configuration alone leaves its PDO on the suite database.
            foreach ([$connection,$connection.'::read',$connection.'::write'] as $key) $app['db']->purge($key);
            $app['config']->set("database.connections.$connection",$settings);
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
                RouteServiceProvider::loadCachedRoutesUsing(static fn()=>BootRoutes::install(app('router'),CachedState::$cachedRoutes));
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
            return;
        }
        $lost = self::lostWithoutRouteFiles($app->basePath());
        if ($lost===[]) return;
        CachedState::$cachedRoutes = null;
        fwrite(STDERR,'Routes are not cached: the route files also register '.implode(', ',$lost)."\n");
    }

    // Laravel does not load the route files when it has cached routes, and Pest always loads them. Boot the
    // application both ways in a child process, and give what only the route files register, such as a
    // Route::bind(): with any of it, the cases load them.
    private static function lostWithoutRouteFiles(string $root): array
    {
        if (!function_exists('pcntl_fork') || !function_exists('posix_kill')) return [];
        $file = self::temporaryDirectory().'/routes-'.bin2hex(random_bytes(6));
        $pid = pcntl_fork();
        if ($pid===-1) throw new \RuntimeException('Cannot fork to check the cached routes');
        if ($pid===0) {
            try {
                $routes = CachedState::$cachedRoutes;
                $states = [];
                foreach ([null,$routes] as $cached) {
                    CachedState::$cachedRoutes = $cached;
                    self::useCachedBoot();
                    $app = require $root.'/bootstrap/app.php';
                    $app->make(\Illuminate\Contracts\Console\Kernel::class)->bootstrap();
                    $states[] = self::registered($app);
                }
                $lost = array_keys(array_diff_assoc(...$states));
            } catch (\Throwable $error) {
                $lost = ['something that could not be compared ('.$error->getMessage().')'];
            }
            file_put_contents($file,json_encode($lost,JSON_INVALID_UTF8_SUBSTITUTE));
            // Nothing of the pool ends here: its destructors and shutdown functions are the parent's.
            posix_kill(getmypid(),SIGKILL);
        }
        pcntl_waitpid($pid,$status);
        $lost = is_file($file) ? json_decode((string)file_get_contents($file),true) : null;
        if (is_file($file)) unlink($file);
        return is_array($lost) ? $lost : ['something that could not be compared'];
    }

    // What an application registers by name besides its routes: name => where each callback is.
    private static function registered(Application $app): array
    {
        $place = static function (mixed $value) use (&$place): string {
            if ($value instanceof \Closure) {
                $function = new \ReflectionFunction($value);
                // Route::model() and a class given to Route::bind() are closures of Laravel over a name.
                $names = array_filter($function->getStaticVariables(),is_string(...));
                return $function->getFileName().':'.$function->getStartLine().' '.json_encode($names);
            }
            return is_array($value) ? '['.implode(',',array_map($place,$value)).']' : (is_object($value) ? $value::class : var_export($value,true));
        };
        $read = static fn(object $service, string $property): array => property_exists($service,$property) ?
            (array)(new \ReflectionProperty($service,$property))->getValue($service) : [];
        $router = $app['router'];
        $groups = ['Route::bind'=>$read($router,'binders'),'Route::pattern'=>$router->getPatterns(),
            'middleware'=>$router->getMiddleware(),'middleware group'=>$router->getMiddlewareGroups(),
            'Gate::define'=>$app->make(\Illuminate\Contracts\Auth\Access\Gate::class)->abilities(),
            'RateLimiter::for'=>$read($app->make(\Illuminate\Cache\RateLimiter::class),'limiters'),
            'listener of'=>method_exists($app['events'],'getRawListeners') ? $app['events']->getRawListeners() : []];
        $state = [];
        foreach ($groups as $kind=>$entries) foreach ($entries as $name=>$value) $state["$kind $name"] = $place($value);
        return $state;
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

    // With --tia-record, what the laravel_tia extension saw read: by the case, and before it or while
    // its application booted, which every case repeats and says nothing of this one.
    private static array $reads = [[],[]];

    public static function noteReads(bool $boot): void
    {
        if (function_exists('laravel_tia_reads')) array_push(self::$reads[(int)$boot],...laravel_tia_reads());
    }

    public static function takeReads(): array
    {
        self::noteReads(false);
        [$reads,self::$reads] = [self::$reads,[[],[]]];
        return $reads;
    }

    private static ?array $contexts = null;

    // Once per process that runs cases: PHPUnit's configuration, Pest's own
    // files (tests/Pest.php and its uses() rules), the contexts map and the
    // project's pool hook. Forked children inherit all of it.
    public static function initialize(Application $app, array $files): void
    {
        if (self::$contexts!==null) return;
        $contexts = self::loadContexts();
        // The map declares a class when it is needed: here, so that the forks inherit it.
        foreach ($files as $file)
            if ($class = $contexts[substr($file,strlen(self::root())+1)] ?? null) {
                if (class_exists($class) && method_exists($class,'laravelTestingRsFeaturePlan')) $class::laravelTestingRsFeaturePlan();
            }
        self::hook('pool')?->__invoke($app,$files);
    }

    // The contexts map, with what its classes need: Pest's files and the project's hooks.
    public static function loadContexts(): array
    {
        if (self::$contexts!==null) return self::$contexts;
        $root = self::root();
        // Pest has its own version of some classes of PHPUnit, which must come before it.
        if (class_exists(\Pest\Bootstrappers\BootOverrides::class)) (new \Pest\Bootstrappers\BootOverrides)->boot();
        $configuration = array_find(['phpunit.xml','phpunit.dist.xml','phpunit.xml.dist'],static fn($name)=>is_file("$root/$name")) ?? 'phpunit.xml';
        (new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','-c',"$root/$configuration"]);
        \Pest\TestSuite::getInstance($root,'tests');
        (new \Pest\Bootstrappers\BootFiles)->boot();
        require_once __DIR__.'/classes.php';
        require_once __DIR__.'/loose.php';
        require_once __DIR__.'/lifecycle.php';
        require_once __DIR__.'/warm.php';
        self::hook('boot');
        $map = self::config()['contexts'] ?? null;
        $contexts = $map ? require $map : [];
        if (!is_array($contexts)) throw new \RuntimeException('The contexts map must return an array');
        return self::$contexts = $contexts;
    }

    public static function contexts(): array
    {
        return self::$contexts ?? throw new \LogicException('Suite not initialized');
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

    // The full Pest name includes the dataset. The generated index changes with --failed.
    private static function entry(string $case, string $directory): array
    {
        static $files = [], $names = [];
        if (!preg_match('/^case_f(\d+)_/D',$case,$match)) throw new \LogicException('Expected a named batch case');
        if (!isset($files[$directory])) {
            $report = json_decode(file_get_contents($directory.'/report.json'),true,flags:JSON_THROW_ON_ERROR);
            $files[$directory] = $report['files'];
            $names[$directory] = array_column($report['cases'],'name','rust');
        }
        return [$files[$directory][(int)$match[1]] ?? throw new \LogicException("Unknown case $case"),
            $names[$directory][$case] ?? throw new \LogicException("Unknown case $case")];
    }

    private static function file(string $case, string $directory): array
    {
        return self::entry($case,$directory)[0];
    }

    // The object that runs a case.
    public static function testCase(string $class, string $case, string $directory): object
    {
        if (!class_exists($class) || !TestClass::has($class)) return new (self::templateClass($class))('laravelTestingRsScenario');
        return TestClass::make($class,self::entry($case,$directory)[1]);
    }

    private static ?string $test = null; // of the case that runs
    public static bool $writes = false; // whether it can write in the application's folders
    private static ?\Closure $waits = null; // waits for the others that write, once
    private static mixed $permit = null;

    // Before a case writes in the application's folders: all other writers wait until it ends.
    public static function writing(): void
    {
        self::$permit ??= self::$waits?->__invoke();
    }

    public static function keepsPermit(): void
    {
        self::$waits = null;
    }

    public static function endWriting(): void
    {
        if (self::$permit) release(self::$permit);
        self::$permit = null;
    }

    public static function currentTest(): string
    {
        return self::$test ?? throw new \LogicException('No case runs');
    }

    // Whether PHP runs the test of a case whole: the test makes its own test case.
    public static function whole(string $case, string $directory): bool
    {
        static $whole = [];
        $whole[$directory] ??= array_fill_keys(json_decode(file_get_contents($directory.'/report.json'),true,flags:JSON_THROW_ON_ERROR)['whole'] ?? [],true);
        return isset($whole[$directory][$case]);
    }

    // The arguments of a case whose data set only PHP can compute. $count: the rows when it was translated.
    public static function row(string $test, string $label, int $count): array
    {
        $context = context();
        $class = TestClass::has($context::class);
        $rows = $class ? PestRows::ofMethod($context::class,$context->name()) : PestRows::of(self::root().'/'.self::$test,$test);
        $row = PestRows::row($rows,$label,$count,$test,self::$test);
        if ($class) return $row;
        return PestRows::arguments($row,new \ReflectionFunction(\Pest\TestSuite::getInstance()->tests->get(self::root().'/'.self::$test)->methods[$test]->closure),$context);
    }

    // The files that the test file loads itself, before its test case, as PHP does when it reads it.
    public static function loadSupport(string $case, string $directory): void
    {
        $test = self::source($case,$directory);
        self::endWriting(); // One without a test case has no end of its own.
        self::$test = $test;
        ['writes'=>$writes] = self::file($case,$directory)+['writes'=>false];
        self::$writes = (bool)$writes;
        // One that has a permit from its start needs no other: keepsPermit().
        self::$waits = !$writes ? null : static function () use ($case) {
            caseClock(null);
            $permit = permit((string)getenv('UNIT_SUITE_QUEUE'),WRITE_GROUP,1);
            caseClock($case);
            return $permit;
        };
        foreach (self::file($case,$directory)['loads'] ?? [] as $file) {
            // The test file itself, whose data sets, functions or classes PHP has.
            if ($file===$test) {
                WholeTest::load($file);
                continue;
            }
            $path = self::root().'/'.$file;
            if (realpath($path)!==$path || str_starts_with($file,'vendor/')) throw new \RuntimeException("Invalid support path: $file");
            (static function (string $path): void { require_once $path; })(self::root().'/'.$file);
        }
    }

    // A case's source file, relative to the application root, from its batch report.
    public static function source(string $case, string $directory): string
    {
        return self::identity($case,$directory)[0];
    }

    public static function identity(string $case, string $directory): array
    {
        [$file,$name] = self::entry($case,$directory);
        $path = $file['path'];
        $prefix = self::root().'/';
        if (!str_starts_with($path,$prefix) || realpath($path)!==$path) throw new \LogicException('Unexpected test source');
        return [substr($path,strlen($prefix)),$name];
    }
}
