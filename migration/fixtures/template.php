<?php
declare(strict_types=1);

// Run by verify-template.sh inside its disposable Laravel project.
use Illuminate\Database\Eloquent\Model;
use Illuminate\Contracts\Console\Kernel;
use PestRustUnit\Suite;

require __DIR__.'/../runner/suite.php';
require 'vendor/autoload.php';

function check(bool $ok, string $what): void
{
    global $failed;
    if (!$ok) {
        fwrite(STDERR,"Failed: $what\n");
        $failed = true;
    }
}

$failed = false;
$pg = getenv('DB_CONNECTION')==='pgsql';
$name = getenv('DB_DATABASE');
$copy = Suite::workerDatabase($name,1);
$queue = getenv('UNIT_SUITE_QUEUE');
$config = array_fill_keys(explode(' ','workers pools memory ini reuse_postgres parallel_prepare cached_boot fresh limits shared unprepared'),null);
$config += ['root'=>getcwd(),'database'=>$name,'databases'=>[$name],'isolated'=>'fork',
    'template'=>['seed'=>true,'seeder'=>null,'paths'=>[]]];
file_put_contents("$queue/config",json_encode($config));
putenv("UNIT_SUITE=$queue/config");
$app = require 'bootstrap/app.php';
$app->make(Kernel::class)->bootstrap();
$db = $app['db'];
$again = new ReflectionMethod(Suite::class,'copyAgain');
putenv('TEST_TOKEN=1');

if ($pg) {
    $connect = fn($database) => new PDO('pgsql:host=127.0.0.1;port='.getenv('DB_PORT').';dbname='.$database,'suite');
    $server = $connect('postgres');
    $server->exec("create database $name");
    $server->exec("alter database $name set work_mem='11MB'");
    $server->exec("revoke connect on database $name from public");
    // A session lock retained by a pool must not hang the next controller.
    $holder = $connect('postgres');
    $holder->query("select pg_advisory_lock(hashtextextended('laravel-testing/$copy',0))")->fetchColumn();
    $started = hrtime(true);
    try {
        Suite::copyTemplate($app,1);
        check(false,'replacement lock was ignored');
    } catch (RuntimeException $error) {
        check(hrtime(true)-$started>=29e9,'startup allows a long copy to finish');
        check(str_contains($error->getMessage(),$copy) && str_contains($error->getMessage(),'PgBouncer'),
            'replacement lock timeout identifies the copy and pooling mode');
    }
    // Cleanup must still visit a later worker while the first lock is unavailable.
    $next = Suite::workerDatabase($name,2);
    $server->exec("create database {$next}_was");
    touch("$queue/replacing-1");
    touch("$queue/replacing-2");
    Suite::finishReplacements($app,2);
    check(is_file("$queue/replacing-1") && !is_file("$queue/replacing-2") &&
        !$server->query("select 1 from pg_database where datname='{$next}_was'")->fetchColumn(),
        'cleanup continues after a replacement lock timeout');
    unset($holder);
    // Left behind by an interrupted worker before and after the rename transaction.
    $server->exec("create database {$copy}_new");
    $server->exec("create database {$copy}_was");
    Suite::copyTemplate($app,1);
    check(!$server->query("select count(*) from pg_database where datname in ('{$copy}_new','{$copy}_was')")->fetchColumn(),
        'startup clears interrupted replacements');
    // CREATE DATABASE copies neither per-database settings nor access privileges.
    check($server->query("select datacl is null and not exists (select from pg_db_role_setting where setdatabase=d.oid)
        from pg_database d where datname='$copy'")->fetchColumn(),'database settings and grants are documented as unsupported');
    gc_disable();
    $cycle = new stdClass;
    $cycle->self = $cycle;
    $cycle->session = $connect($copy);
    unset($cycle);
    check($again->invoke(null,$app),'unreachable session collected before replacing a copy');
    gc_collect_cycles();

    // Hold CREATE DATABASE open until we can kill the worker.
    $busy = $connect($name);
    $pid = pcntl_fork();
    if ($pid<0) throw new RuntimeException('fork failed');
    if (!$pid) {
        $again->invoke(null,$app);
        exit(1);
    }
    $creating = fn() => $server->query("select count(*) from pg_stat_activity where state='active' and query like 'create database %$name%'")->fetchColumn();
    for ($i=0;$i<400;++$i) {
        if ($creating()) break;
        usleep(5000);
    }
    posix_kill($pid,SIGKILL);
    pcntl_waitpid($pid,$status);
    check($i<400 && pcntl_wifsignaled($status),'interrupted CREATE DATABASE');
    check((bool)$server->query("select 1 from pg_database where datname='$copy'")->fetchColumn(),'worker still has a database');
    // Release the blocker and immediately run the controller cleanup. PostgreSQL may
    // still be creating the replacement when PHP has already reaped the worker.
    $busy = null;
    Suite::finishReplacements($app,1);
    check(!$creating(),'cleanup waited for the backend');
    check(!$server->query("select count(*) from pg_database where datname in ('{$copy}_new','{$copy}_was')")->fetchColumn(),
        'no interrupted copy after the pools finish');
    if (!$failed) echo "Verified PostgreSQL replacement\n";
    exit((int)$failed);
}

putenv('TEST_TOKEN');
$build = static function () use ($name): void {
    (new PDO("sqlite:$name"))->exec('create table if not exists sample (id int)');
};
Suite::freshTemplate($app,$build);
unlink($name);
check(Suite::freshTemplate($app,$build),'missing SQLite file');
if (is_file($name)) unlink($name);
touch($name);
check(Suite::freshTemplate($app,$build),'empty replacement');
unlink($name.'.template');
// An independent checkout already holds the old, relative-path lock.
$lock = fopen(dirname(Suite::temporaryDirectory(),2).'/laravel-testing-'.hash('xxh128',":/$name").'.lock','c');
flock($lock,LOCK_EX);
try {
    Suite::buildTemplate($app);
} catch (RuntimeException $error) {
    if (!str_contains($error->getMessage(),'Another run')) throw $error;
    check(false,'same relative path in another checkout');
    flock($lock,LOCK_UN);
    Suite::buildTemplate($app);
}
$paths = json_decode(explode(' ',file_get_contents($name.'.template'),3)[2],true,flags:JSON_THROW_ON_ERROR);
check(array_is_list($paths) && $paths===array_unique($paths),'each template input is listed once');
check(Model::getConnectionResolver()===$db && Model::getEventDispatcher()===$app['events'],'controller Eloquent after second boot');
Suite::copyTemplate($app,1);
$db->purge();
config(['database.connections.sqlite.database'=>$copy]);
check($db->table('users')->value('name')==='Seeded','factory counter starts at one');
App\Models\User::create(['name'=>'Worker','email'=>'worker@example.org','password'=>'x']);
check($db->table('users')->count()===2,'prepare writes through the worker connection');
check((new PDO("sqlite:$name"))->query('select count(*) from users')->fetchColumn()===1,'prepare leaves template untouched');
$db->purge();
putenv('TEST_TOKEN=1');
$clean = file_get_contents($name);
(new PDO("sqlite:$name"))->exec('create table unexpected (id int)');
check(!$again->invoke(null,$app),'template changed after its mark');
try {
    Suite::copyTemplate($app,2);
    check(false,'changed template copied during startup');
} catch (RuntimeException $error) {
    check(str_contains($error->getMessage(),'boot'),'explain writes during application boot');
}
file_put_contents($name,$clean);
Suite::copyTemplate($app,1);
config(['database.connections.sqlite.options'=>[PDO::ATTR_PERSISTENT=>true]]);
$db->table('users')->insert(['name'=>'Left','email'=>'left@example.org','password'=>'x']);
$db->purge();
check(!$again->invoke(null,$app) || !$db->table('users')->where('name','Left')->exists(),'persistent connection after replacement');
$db->purge();
config(['database.connections.sqlite.options'=>[]]);
config(['database.connections.alias'=>['database'=>realpath($copy)] + config('database.connections.sqlite')]);
$db->connection('alias')->getReadPdo();
check(!$again->invoke(null,$app),'second connection to absolute path');
$db->purge('alias');
config(['database.connections.sqlite.read'=>['options'=>[PDO::ATTR_PERSISTENT=>true]],
    'database.connections.sqlite.write'=>['database'=>$copy]]);
$db->connection()->getReadPdo();
$db->purge();
check(!$again->invoke(null,$app),'persistent read connection');
config(['database.connections.sqlite.read'=>null]);
file_put_contents("$name-wal",'busy');
try {
    check(!$again->invoke(null,$app),'busy WAL needs migration');
} catch (Throwable $e) {
    check(false,$e->getMessage());
}
unlink("$name-wal");
file_put_contents("$name-journal",'busy');
check(!$again->invoke(null,$app),'template with a rollback journal');
unlink("$name-journal");

config(['database.connections.alias.database'=>realpath($name),
    'database.connections.sqlite.read.database'=>$name,
    'database.connections.sqlite.write.database'=>$name]);
$db->connection('alias')->getPdo();
Suite::pointConnections($app,1);
check(realpath($db->connection('alias')->getDatabaseName())===realpath($copy),'slot drops an already resolved alias');
foreach (['alias','sqlite.read','sqlite.write'] as $connection) {
    check(realpath(config("database.connections.$connection.database"))===realpath($copy),"slot points $connection at its copy");
}
if (!$failed) echo "Verified SQLite isolation\n";
exit((int)$failed);
