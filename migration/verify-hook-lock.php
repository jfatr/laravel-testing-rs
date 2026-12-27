<?php
declare(strict_types=1);

// A second session must be able to lock the row before the next collection.
namespace PestRustUnit;

use Illuminate\Database\Capsule\Manager;
use PHPUnit\Framework\Attributes\After;

require $argv[1];
require __DIR__.'/runner/suite.php';
require __DIR__.'/runner/lifecycle.php';

function secondary(\Throwable $error): void
{
    if ($error->getMessage()!=='broken disconnect') throw $error;
    BrokenConnection::$reported = true;
}

final class BrokenConnection extends \Illuminate\Database\Connection
{
    public static bool $reported = false;
    public function disconnect(): void { throw new \RuntimeException('broken disconnect'); }
}

final class LockedCase extends \Illuminate\Foundation\Testing\TestCase
{
    use FeatureLifecycle;
    protected function setUp(): void { $this->app['db']->beginTransaction(); }
    #[After(1)] public function abort(): void { throw new \RuntimeException('aborted hook'); }
    protected function tearDown(): void { throw new \LogicException('unexpected teardown'); }
}

(new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','--no-configuration']);
\Pest\TestSuite::getInstance(__DIR__,'tests');
(new \ReflectionProperty(Suite::class,'config'))->setValue(null,['root'=>__DIR__]);
(new \ReflectionProperty(Suite::class,'hooks'))->setValue(null,[]);
$db = new Manager;
$config = [
    'driver'=>$argv[2], 'database'=>$argv[3], 'host'=>getenv('DB_HOST') ?: '127.0.0.1',
    'port'=>getenv('DB_PORT'), 'username'=>getenv('DB_USERNAME') ?: 'suite',
    'password'=>getenv('DB_PASSWORD') ?: '', 'unix_socket'=>getenv('DB_SOCKET') ?: '',
];
// A failing disconnect must not prevent release of the following real connection.
$db->addConnection($config,'broken');
$db->getDatabaseManager()->extend('broken',static fn() => new BrokenConnection(null));
$db->getConnection('broken');
$db->addConnection($config);
$other = new Manager;
$other->addConnection($config);
$app = new \Illuminate\Foundation\Application;
$app->instance('db',$db->getDatabaseManager());
$observer = $other->getConnection();
$table = 'hook_'.bin2hex(random_bytes(6));
$observer->statement("create table $table (id int primary key)");
try {
    $observer->statement("insert into $table values (1)");
    $level = ob_get_level();
    $case = new LockedCase('laravelTestingRsScenario');
    $case->laravelTestingRsOpen('probe.php',$app);
    $app['db']->select("select * from $table for update");
    try {
        $case->laravelTestingRsClose(passed:true);
        throw new \LogicException('hook failure was lost');
    } catch (\RuntimeException $error) {
        if ($error->getMessage()!=='aborted hook') throw $error;
    }
    if (!BrokenConnection::$reported || ob_get_level()!==$level) throw new \LogicException('incomplete cleanup');
    $observer->select("select * from $table for update nowait");
    echo "Verified lock release after an aborted After hook on $argv[2]\n";
} finally {
    $app['db']->disconnect();
    $observer->statement("drop table $table");
}
