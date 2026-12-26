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
use Illuminate\Foundation\Testing\DatabaseTruncation;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabaseState;
use Illuminate\Support\ConfigurationUrlParser;
use Illuminate\Support\Env;

require_once __DIR__.'/databases.php';
require_once __DIR__.'/rows.php';
require_once __DIR__.'/whole.php';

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
    // Whether the case's process migrates only because a case changed the worker's databases.
    private static bool $migrates = false;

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
        if (!self::isTestDatabase($config['database'])) throw new \RuntimeException('The suite database name must end with testing or test, or be :memory:');
        return self::$config = $config;
    }

    // The runner empties it. As in suite.rs.
    private static function isTestDatabase(string $name): bool
    {
        return $name===':memory:' || preg_match('/(?:^|[^a-z0-9])test(?:ing)?(?:\.(?:sqlite3?|db))?$/iD',$name);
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
        $driver = $connection->getDriverName();
        if ($driver==='sqlite') {
            self::buildSqliteTemplate($app);
            return;
        }
        if (!in_array($driver,['pgsql','mysql','mariadb'],true)) throw new \RuntimeException("[template] does not know the driver $driver");
        // Held until this process ends: a second run would replace the copies this one is using.
        static $lock;
        $server = $connection->getConfig('host').':'.$connection->getConfig('port');
        $lock = fopen(dirname(self::temporaryDirectory(),2).'/laravel-testing-'.hash('xxh128',$server.'/'.self::config()['database']).'.lock','c');
        if (!$lock || !flock($lock,LOCK_EX|LOCK_NB)) throw new \RuntimeException('Another run is using the database '.self::config()['database']);
        // A program that a case left running has this lock too: end it for both.
        $process = getmypid();
        register_shutdown_function(static function () use ($lock,$process): void {
            if (getmypid()===$process) flock($lock,LOCK_UN);
        });
        if ($driver!=='pgsql') {
            self::buildMysqlTemplate($app);
            return;
        }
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
        // The role owns what it builds, wherever its name comes from.
        $role = $connection->scalar('select current_user',[],false);
        file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-inputs',self::migrationInputs($app));
        self::freshTemplate($app,static function () use ($app,$pdo,$quote,$others): void {
            // migrate:fresh empties only the main database: the migrations of another connection start from nothing too.
            foreach ($others as $database) {
                $pdo->exec('drop database if exists '.$quote($database));
                $pdo->exec('create database '.$quote($database));
            }
            self::migrateTemplate($app);
        },null,serialize([$template,$role,self::declaredVariables($app)]),$template['paths']);
        if (self::hook('prepare')===null) file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-state',serialize(self::templateStates($app)));
        // PostgreSQL copies a database only while nobody is connected to it.
        foreach (array_keys($app['db']->getConnections()) as $name) $app['db']->purge($name);
    }

    private static function migrateTemplate(Application $app): void
    {
        $template = self::config()['template'];
        $options = ['--force'=>true];
        if ($template['seed'] || $template['seeder']!==null) $options['--seed'] = true;
        if ($template['seeder']!==null) $options['--seeder'] = $template['seeder'];
        $kernel = $app->make(\Illuminate\Contracts\Console\Kernel::class);
        if ($kernel->call('migrate:fresh',$options)!==0) throw new \RuntimeException("Cannot migrate the suite database:\n".$kernel->output());
    }

    private static function buildMysqlTemplate(Application $app): void
    {
        $databases = self::config()['databases'];
        $main = self::config()['database'];
        $config = $app['db']->connection()->getConfig();
        $pdo = self::maintenance($app);
        TemplateCopies::createMysql($pdo,$config,$databases);
        file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-inputs',self::migrationInputs($app));
        $key = serialize([self::config()['template'],$pdo->query('select current_user()')->fetchColumn(),self::declaredVariables($app)]);
        $current = TemplateCopies::mysqlMark($pdo,$main);
        $known = json_decode(explode(' ',$current,3)[2] ?? '',true);
        if (!is_array($known) || $current!==self::templateMark($known,$key,true)) {
            TemplateCopies::emptyMysql($pdo,$config,$databases);
            self::migrateTemplate($app);
            TemplateCopies::markMysql($pdo,$main,self::templateMark([...self::loadedFiles($app),...self::config()['template']['paths']],$key,true));
        }
        if (self::hook('prepare')===null) file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-state',serialize(array_map(static fn($name)=>[$name,TemplateCopies::mysqlState($pdo,$name)],$databases)));
        foreach (array_keys($app['db']->getConnections()) as $name) $app['db']->purge($name);
    }

    // A file of the run, which goes away with it: building it takes SQLite as long as checking an older one.
    private static function buildSqliteTemplate(Application $app): void
    {
        if (count(self::config()['databases'])>1) throw new \RuntimeException('[template] with SQLite takes one database');
        file_put_contents(getenv('UNIT_SUITE_QUEUE').'/template-inputs',self::migrationInputs($app));
        $connection = $app['config']['database.default'];
        $path = $app['config']["database.connections.$connection.database"];
        touch(TemplateCopies::sqliteTemplate());
        $app['db']->purge($connection);
        $app['config']->set("database.connections.$connection.database",TemplateCopies::sqliteTemplate());
        try {
            self::migrateTemplate($app);
            // The copies are of this file alone.
            $pdo = $app['db']->connection($connection)->getPdo();
            $pdo->exec('pragma wal_checkpoint(truncate)');
            $pdo->exec('pragma journal_mode = delete');
        } finally {
            foreach (array_keys($app['db']->getConnections()) as $name) $app['db']->purge($name);
            $app['config']->set("database.connections.$connection.database",$path);
        }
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

    // Without [template] nor a hook: the databases of a worker that do not exist, empty. Laravel creates one when it
    // migrates it, but not for a test case that connects before, or that never migrates.
    public static function createDatabases(Application $app, int $token): void
    {
        $driver = $app['db']->connection()->getDriverName();
        if (!in_array($driver,['pgsql','mysql','mariadb'],true)) return;
        $names = array_map(static fn($name)=>self::workerDatabase($name,$token),self::config()['databases']);
        try {
            $pdo = self::maintenance($app);
            if ($driver!=='pgsql') {
                TemplateCopies::createMysql($pdo,$app['db']->connection()->getConfig(),$names);
                return;
            }
            $exists = $pdo->prepare('select 1 from pg_database where datname = ?');
            foreach ($names as $name) {
                $exists->execute([$name]);
                if (!$exists->fetchColumn()) $pdo->exec('create database "'.str_replace('"','""',$name).'"');
            }
        } catch (\PDOException $error) {
            // A role that cannot, whose databases somebody else makes.
            fwrite(STDERR,'The databases of worker '.$token.' were not created: '.$error->getMessage()."\n");
        }
    }

    // [template]: one worker's copy of every suite database.
    public static function copyTemplate(Application $app, int $token): void
    {
        $driver = $app['db']->connection()->getDriverName();
        if ($driver==='sqlite') {
            // Each connection in memory takes the template when its case asks for it.
            $connection = $app['config']['database.default'];
            $path = self::workerPath($app['config']["database.connections.$connection.database"],$token);
            if ($path!==':memory:') TemplateCopies::restoreSqliteFile($app,$connection,$path);
            return;
        }
        $pdo = self::maintenance($app);
        foreach (self::config()['databases'] as $database) {
            if ($driver==='pgsql') self::copyDatabase($pdo,$database,self::workerDatabase($database,$token));
            else TemplateCopies::copyMysql($pdo,$app['db']->connection()->getConfig(),$database,self::workerDatabase($database,$token));
        }
    }

    // Null when it could not be read.
    private static function savedStates(string $name): ?array
    {
        return @unserialize((string)@file_get_contents(getenv('UNIT_SUITE_QUEUE')."/$name"),['allowed_classes'=>false]) ?: null;
    }

    // [template]: whether this worker's databases still are what the template held when it was copied, or what
    // Laravel built in them after a case changed that.
    private static function matchesTemplate(Application $app): bool
    {
        $connection = $app['config']['database.default'];
        $driver = $app['config']["database.connections.$connection.driver"];
        if ($driver==='sqlite') {
            $path = $app['config']["database.connections.$connection.database"];
            if ($path===':memory:') return TemplateCopies::restoreSqliteMemory($app['db']->connection()->getPdo());
            TemplateCopies::restoreSqliteFile($app,$connection,$path);
            return true;
        }
        $states = self::savedStates('migrated-state-'.getenv('TEST_TOKEN')) ?? self::savedStates('template-state');
        if (!$states) return false;
        require_once __DIR__.'/template.php';
        try {
            foreach ($states as [$database,$state]) {
                $copy = self::workerDatabase($database,(string)getenv('TEST_TOKEN'));
                if (!($driver==='pgsql' ? TemplateState::restore(self::session($app,$copy),$state) : TemplateCopies::restoreMysql(self::maintenance($app),$copy,$state))) return false;
            }
            return true;
        } catch (\PDOException) {
            return false;
        }
    }

    // [template]: Laravel has just migrated, only because a case had changed this worker's databases. The next
    // process does not need to do it again unless a case changes them once more.
    public static function keepMigrated(Application $app): void
    {
        if (!self::$migrates || !($states = self::savedStates('template-state')) || $app['db']->connection()->getDriverName()!=='pgsql') return;
        self::$migrates = false;
        require_once __DIR__.'/template.php';
        $token = (string)getenv('TEST_TOKEN');
        try {
            foreach ($states as &$entry) {
                $pdo = self::session($app,self::workerDatabase($entry[0],$token));
                // The case can have a transaction open, whose locks this other session would wait for without end.
                $pdo->exec("set lock_timeout = '1s'");
                // migrate:fresh empties only this one.
                if ($entry[0]===self::config()['database']) $entry[1] = TemplateState::capture($pdo);
                elseif (!TemplateState::restore($pdo,$entry[1])) return;
                if (!$entry[1]) return;
            }
        } catch (\PDOException) {
            return;
        }
        $path = getenv('UNIT_SUITE_QUEUE')."/migrated-state-$token";
        if (@file_put_contents("$path.new",serialize($states))) rename("$path.new",$path);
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
        $config = \Illuminate\Support\Arr::dot($app['config']->all());
        // Laravel's parallel testing gives each worker its own, before each case.
        unset($config['cache.prefix'],$config['view.compiled']);
        // Nor where each process keeps its cache: separateCaches().
        foreach (array_keys((array)$app['config']->get('cache.stores')) as $name) unset($config["cache.stores.$name.path"],$config["cache.stores.$name.lock_path"]);
        foreach ($config as &$value) {
            // The file of a SQLite database, by its whole path.
            if (is_string($value) && $value!==':memory:' && isset($names[$name=basename($value)]) && str_contains($value,'/')) $value = dirname($value).'/'.$names[$name];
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

    // [template]: the class of a case that refreshes its database, with the trait that asks holdsTemplate().
    // A test case with its own artisan(), or with private members in its traits, stays as it is and migrates.
    public static function templateClass(string $class): string
    {
        static $classes = [];
        if (isset($classes[$class])) return $classes[$class];
        // It has the trait already.
        if (TestClass::has($class)) return $class;
        if (self::config()['template']===null || !self::$worker || !array_intersect_key(class_uses_recursive($class),[RefreshDatabase::class=>1,DatabaseTruncation::class=>1]) ||
            (new \ReflectionMethod($class,'artisan'))->getFileName()!==(new \ReflectionClass(InteractsWithConsole::class))->getFileName()) {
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
    // copies are, until a case commits a change: most only roll back. In any doubt Laravel migrates.
    public static function holdsTemplate(Application $app, array $options): bool
    {
        self::$migrates = false;
        $template = self::config()['template'];
        if ($template===null || self::hook('prepare')!==null || !self::$worker) return false;
        // --tia-record: the case is recorded with what its migrations and seeders run.
        if (getenv('UNIT_TIA_DIR')) return false;
        $connection = $app['config']['database.default'];
        if (!self::names((string)$app['config']["database.connections.$connection.database"],self::workerDatabase(self::config()['database'],(string)getenv('TEST_TOKEN')))) return false;
        // A connection that names a suite database itself, also in its URL, does not use this worker's copy.
        $copies = true;
        try {
            foreach ($app['config']['database.connections'] as $settings) {
                $settings = (new ConfigurationUrlParser)->parseConfiguration($settings);
                array_walk_recursive($settings,static function (mixed $value, int|string $key) use (&$copies): void {
                    if ($key==='database' && $value!==':memory:' && in_array($value,self::config()['databases'],true)) $copies = false;
                });
            }
        } catch (\Throwable) {
            // Laravel reads a connection only when somebody uses it: one that cannot be read is not this case's error.
            return false;
        }
        if (!$copies) return false;
        foreach ([MigrationsStarted::class,MigrationsEnded::class,MigrationStarted::class,MigrationEnded::class,MigrationSkipped::class,
            NoPendingMigrations::class,SchemaLoaded::class,DatabaseRefreshed::class] as $event) {
            if ($app['events']->hasListeners($event)) return false;
        }
        $seeder = static fn(mixed $class, mixed $seed): ?string => $class ? ltrim((string)$class,'\\') : ($seed ? 'Database\Seeders\DatabaseSeeder' : null);
        if (array_diff_key(array_filter($options),['--seed'=>1,'--seeder'=>1]) ||
            $seeder($options['--seeder'] ?? null,$options['--seed'] ?? false)!==$seeder($template['seeder'],$template['seed'])) return false;
        if (self::migrationInputs($app)!==@file_get_contents(getenv('UNIT_SUITE_QUEUE').'/template-inputs')) return false;
        $holds = self::matchesTemplate($app);
        self::$migrates = !$holds;
        return $holds;
    }

    // A session of its own in the server's maintenance database.
    private static function maintenance(Application $app): \PDO
    {
        return self::session($app,$app['db']->connection()->getDriverName()==='pgsql' ? 'postgres' : '');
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
        return $name===':memory:' ? $name : $name.'_test_'.$slot;
    }

    // Whether a connection's database is the one of this name: the application can give SQLite its whole path.
    public static function names(string $database, string $name): bool
    {
        return $database===$name || str_ends_with($database,'/'.$name);
    }

    // The database of a worker that a connection of this database has, or the same one.
    private static function workerPath(string $database, int|string $slot): string
    {
        foreach (self::config()['databases'] as $name)
            if (self::names($database,$name)) return substr($database,0,-strlen($name)).self::workerDatabase($name,$slot);
        return $database;
    }

    public static function useWorkerDatabases(int|string $slot): void
    {
        // Only DB_DATABASE: other variables may name the suite database on purpose.
        foreach (['TEST_TOKEN'=>(string)$slot,'DB_DATABASE'=>self::workerDatabase(self::config()['database'],$slot)] as $key=>$value) {
            putenv("$key=$value");
            $_SERVER[$key] = $_ENV[$key] = $value;
        }
    }

    // Cases of one file run at the same time, and one that empties the cache would empty the others'. Pest
    // runs them one after another. Each process has the files of its caches for itself.
    public static function separateCaches(Application $app): void
    {
        foreach ($app['config']->get('cache.stores',[]) as $name=>$store) {
            if (!is_array($store) || ($store['driver'] ?? null)!=='file' || !is_string($store['path'] ?? null)) continue;
            $directory = self::temporaryDirectory().'/cache-'.hash('xxh32',(string)$name);
            $app['config']->set("cache.stores.$name.path",$directory);
            if (isset($store['lock_path'])) $app['config']->set("cache.stores.$name.lock_path",$directory);
        }
    }

    public static function pointConnections(Application $app, int|string $slot): void
    {
        foreach ($app['config']->get('database.connections',[]) as $connection=>$settings) {
            if (!is_string($settings['database'] ?? null) || ($database=self::workerPath($settings['database'],$slot))===$settings['database']) continue;
            $app['config']->set("database.connections.$connection.database",$database);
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
            if ($class = $contexts[substr($file,strlen(self::root())+1)] ?? null) class_exists($class);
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

    private static function file(string $case, string $directory): array
    {
        static $files = [];
        if (!preg_match('/^case_f(\d+)_/D',$case,$match)) throw new \LogicException('Expected a named batch case');
        $files[$directory] ??= json_decode(file_get_contents($directory.'/report.json'),true,flags:JSON_THROW_ON_ERROR)['files'];
        return $files[$directory][(int)$match[1]] ?? throw new \LogicException("Unknown case $case");
    }

    // The object that runs a case.
    public static function testCase(string $class, string $case, string $directory): object
    {
        if (!class_exists($class) || !TestClass::has($class)) return new (self::templateClass($class))('scenario');
        static $names = [];
        $names[$directory] ??= array_column(json_decode(file_get_contents($directory.'/report.json'),true,flags:JSON_THROW_ON_ERROR)['cases'],'name','rust');
        return TestClass::make($class,$names[$directory][$case] ?? '');
    }

    private static ?string $test = null; // of the case that runs
    public static bool $writes = false; // whether it can write in the application's folders
    private static ?\Closure $waits = null; // waits for the others that write, once
    private static mixed $permit = null;

    // Before a case writes in the application's folders: the others of its file that do it wait until it ends.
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
        if (count($rows)!==$count || !isset($rows[$label]))
            throw new \RuntimeException("The data set of \"$test\" is not the one that was translated: run suite translate ".self::$test);
        if ($class) return $rows[$label];
        return PestRows::arguments($rows[$label],new \ReflectionFunction(\Pest\TestSuite::getInstance()->tests->get(self::root().'/'.self::$test)->methods[$test]->closure),$context);
    }

    // The files that the test file loads itself, before its test case, as PHP does when it reads it.
    public static function loadSupport(string $case, string $directory): void
    {
        $test = self::source($case,$directory);
        self::endWriting(); // One without a test case has no end of its own.
        self::$test = $test;
        ['writes'=>$writes,'path'=>$path] = self::file($case,$directory)+['writes'=>false];
        self::$writes = (bool)$writes;
        // One that has a permit from its start needs no other: keepsPermit().
        self::$waits = !$writes ? null : static function () use ($case,$path) {
            caseClock(null);
            $permit = permit((string)getenv('UNIT_SUITE_QUEUE'),'writes-'.hash('xxh64',$path),1);
            caseClock($case);
            return $permit;
        };
        foreach (self::file($case,$directory)['loads'] ?? [] as $file) {
            // The test file itself, whose data sets, functions or classes PHP has.
            if ($file===$test) {
                WholeTest::load($file);
                continue;
            }
            (static function (string $path): void { require_once $path; })(self::root().'/'.$file);
        }
    }

    // A case's source file, relative to the application root, from its batch report.
    public static function source(string $case, string $directory): string
    {
        $path = self::file($case,$directory)['path'];
        $prefix = self::root().'/';
        if (!str_starts_with($path,$prefix)) throw new \LogicException('Unexpected test source');
        return substr($path,strlen($prefix));
    }
}
