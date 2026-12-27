<?php
declare(strict_types=1);

use PestRustUnit\MysqlTemplate;

require $argv[1] ?? __DIR__.'/runner/mysql.php';
$socket = getenv('DB_SOCKET');
$dsn = $socket ? "unix_socket=$socket" : 'host=127.0.0.1;port='.(getenv('DB_PORT') ?: '3306');
$connect = static fn() => new PDO("mysql:$dsn;charset=utf8mb4",getenv('DB_USERNAME') ?: 'suite',getenv('DB_PASSWORD') ?: '');
$pdo = $connect();
echo $pdo->query('select version()')->fetchColumn(),"\n";
$source = 'testing_template_'.bin2hex(random_bytes(5));
$pdo->exec("create database $source collate utf8mb4_bin");
$owner = getmypid();
register_shutdown_function(static function () use ($owner,$connect,$source): void {
    if ($owner===getmypid()) $connect()->exec("drop database if exists $source");
});
$pdo->exec("use $source");
$pdo->exec("create table migrations (id int auto_increment primary key, migration varchar(128) character set utf8mb4 collate utf8mb4_bin, batch int)");
$pdo->exec("insert into migrations values (1,'initial',1)");
$pdo->exec("create table parent (id int auto_increment primary key, body text character set utf8mb4 collate utf8mb4_bin, fulltext(body)) comment='sample'");
$pdo->exec("insert into parent values (1,'hello')");
$pdo->exec("alter table parent auto_increment=37");
$pdo->exec("create table child (id int primary key, parent_id int, hidden int default 4 invisible, total int as (parent_id+hidden) stored, foreign key(parent_id) references parent(id))");
$pdo->exec('insert into child (id,parent_id,hidden) values (1,1,7)');
$pdo->exec('create table users (id int primary key) engine=InnoDB');
$pdo->exec('create table readings (v float)');
$pdo->exec('insert into readings values(1234567)');
$pdo->exec('create table places (p point not null, spatial index(p))');
$pdo->exec('create table parts (id int primary key) partition by hash(id) partitions 2');
foreach ([
    'view listed'=>'as select * from migrations',
    'procedure run_it'=>'() select 1',
    'event scheduled'=>'on schedule every 1 day disable do select 1',
    'trigger writing'=>'before insert on parent for each row set new.body=upper(new.body)',
] as $object=>$definition) {
    try {
        $pdo->exec("create $object $definition");
    } catch (PDOException $e) {
        // With binary logging MySQL can restrict CREATE TRIGGER to administrators.
        if ($object!=='trigger writing' || ($e->errorInfo[1] ?? null)!==1419) throw $e;
        echo "Server restricts CREATE TRIGGER, skipped trigger fixture\n";
        continue;
    }
    try {
        MysqlTemplate::capture($pdo,$source);
        throw new LogicException("Accepted $object");
    } catch (RuntimeException $e) {
        if (!str_starts_with($e->getMessage(),'Database has ')) throw $e;
    }
    $pdo->exec("drop $object");
}
$state = MysqlTemplate::capture($pdo,$source);
$pdo = null;

// The first DROP must already be bounded, even before selecting the worker database.
$blocked = $source.'_busy';
$case = $connect();
$case->exec("create database $blocked");
$case->exec("create table $blocked.held (id int)");
$case->beginTransaction();
$case->query("select * from $blocked.held")->fetchAll();
$copy = $connect();
$copy->exec('set session lock_wait_timeout=6');
try {
    MysqlTemplate::restore($copy,$state,$blocked,true);
    throw new LogicException('Replaced a database with an active transaction');
} catch (PDOException $e) {
    if (($e->errorInfo[1] ?? null)!==1205 || (int)$copy->query('select @@lock_wait_timeout')->fetchColumn()!==2) throw $e;
} finally {
    $case->rollBack();
    $case->exec("drop database if exists $blocked");
}
$case = $copy = null;

// The default connection commits. A second connection still owns an uncommitted row
// that the worker DELETE must visit. Bound a live lock and collect an abandoned one.
$copy = $connect();
try {
    MysqlTemplate::restore($copy,$state,$blocked,true);
    $case = $connect();
    $case->beginTransaction();
    $case->exec("insert into $blocked.users values (1)");
    $case->commit();
    $alias = $connect();
    $alias->beginTransaction();
    $alias->exec("insert into $blocked.users values (2)");
    $copy->exec('set session innodb_lock_wait_timeout=6');
    try {
        MysqlTemplate::restore($copy,$state,$blocked);
        throw new LogicException('Deleted a locked row');
    } catch (PDOException $e) {
        if (($e->errorInfo[1] ?? null)!==1205 || (int)$copy->query('select @@innodb_lock_wait_timeout')->fetchColumn()!==2) throw $e;
    }
    $cycle = (object)['connection'=>$alias];
    $cycle->self = $cycle;
    unset($cycle,$alias);
    MysqlTemplate::restore($copy,$state,$blocked);
    if ($case->query("select 1 from $blocked.users")->fetchColumn()!==false) throw new LogicException('Leaked a row');
} finally {
    unset($alias,$case);
    gc_collect_cycles();
    $copy->exec("drop database if exists $blocked");
}
$copy = null;

function attack(string $copy, int $slot): void
{
    global $connect,$state;
    mt_srand(831+$slot);
    $pdo = $connect();
    try {
        MysqlTemplate::restore($pdo,$state,$copy,true);
        $queries = [
            'begin; insert into parent(body) values ("gone"); rollback',
            'begin; insert into parts values (5); commit',
            'begin; insert into parts values (6); create table leaked(i int)',
            'alter table parent auto_increment=900',
            'truncate table migrations',
            'update readings set v=1234568',
            'update child set hidden=99',
            'begin; delete from child; commit; select * from missing',
            'begin; insert into parts values(8); rollback',
            'alter table child drop foreign key child_ibfk_1',
            'alter table parts comment="changed"',
            'begin; insert into parts values(9); truncate table child',
            'alter table child add column unlisted int invisible',
            'update migrations set migration="changed"',
            'alter table parent modify body text collate utf8mb4_general_ci',
        ];
        foreach ([...array_keys($queries),...array_map(fn()=>mt_rand(0,count($queries)-1),range(1,30))] as $i) {
            $case = $connect();
            $case->exec("use $copy");
            try {
                foreach (explode(';',$queries[$i]) as $sql) $case->exec($sql);
            } catch (PDOException $e) {
                if ($e->getCode()!=='42S02' || $i!==7) throw $e;
            }
            $case = null;
            MysqlTemplate::restore($pdo,$state,$copy);
            $actual = MysqlTemplate::capture($pdo,$copy);
            unset($actual['source']);
            if ($actual!==array_diff_key($state,['source'=>1])) throw new RuntimeException("Leak after $queries[$i]");
            if ((int)$pdo->query('select v + 0e0 from readings')->fetchColumn()!==1234567) throw new RuntimeException('Rounded FLOAT');
            if ((int)$pdo->query('select total from child')->fetchColumn()!==8) throw new RuntimeException('Generated column');
        }
    } finally {
        $pdo->exec("drop database if exists $copy");
    }
}
attack($source.'_test_1',1);
$children = [];
foreach (range(1,4) as $slot) {
    $pid = pcntl_fork();
    if ($pid===-1) throw new RuntimeException('fork');
    if (!$pid) {
        attack($source.'_test_'.$slot,$slot);
        exit(0);
    }
    $children[] = $pid;
}
$failed = false;
foreach ($children as $pid) {
    pcntl_waitpid($pid,$status);
    if (!pcntl_wifexited($status) || pcntl_wexitstatus($status)) $failed = true;
}
if ($failed) throw new RuntimeException('Worker failed');
echo "Verified isolated copies with one and four workers\n";

// Exercise the final partial batch of existence probes on a wide schema.
$pdo = $connect();
$pdo->setAttribute(PDO::ATTR_EMULATE_PREPARES,false);
$pdo->exec("use $source");
for ($i=0;$i<500;++$i) $pdo->exec("create table wide_$i (n int) engine=InnoDB");
$wide = MysqlTemplate::capture($pdo,$source);
$copy = $source.'_wide';
try {
    MysqlTemplate::restore($pdo,$wide,$copy,true);
    $pdo->exec("insert into $copy.wide_99 values(1)"); // Last in lexical order.
    MysqlTemplate::restore($pdo,$wide,$copy);
    if ($pdo->query("select 1 from $copy.wide_99")->fetchColumn()!==false) throw new RuntimeException('Last batch leaked');
} finally {
    $pdo->exec("drop database if exists $copy");
}
