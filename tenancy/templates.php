<?php
// The coordinator owns only the databases successfully created by this invocation.
$driver=getenv('LAB_DRIVER');
$root=getenv('LAB_ROOT');
if (getenv('APP_ENV')!=='testing' || !is_dir($root) || !in_array($driver,['sqlite','pgsql','mysql'],true)) exit(2);
$prepared=getenv('LAB_SEED_MODE') !== 'worker';
$sqlite=$driver==='sqlite';
$pg=$driver==='pgsql';
$connect=fn($db)=>$sqlite ? new PDO("sqlite:$db") : new PDO($driver.':host=127.0.0.1;port='.intval(getenv('LAB_PORT')).';dbname='.$db,getenv('LAB_USER'),getenv('LAB_PASSWORD'));
$admin=$sqlite?null:$connect($pg?'postgres':'information_schema');
$created=[];
$prefixes=[];
$base='lab_'.bin2hex(random_bytes(8)).'_';
try {
    foreach (['central','tenant'] as $name) {
        $db=$base.$name;
        if (!$sqlite) {
            $admin->exec("CREATE DATABASE $db");
            $created[]=$db;
        }
        $pdo=$connect($sqlite?"$root/$db":$db);
        if ($name==='central') {
            $pdo->exec('CREATE TABLE tenants(id VARCHAR(10) PRIMARY KEY,data JSON)');
            $pdo->exec("INSERT INTO tenants VALUES ('a','{}'),('b','{}')");
        } else {
            if ($prepared) {
                $pdo->exec('CREATE TABLE reference_data(id INT PRIMARY KEY)');
                $pdo->exec('INSERT INTO reference_data VALUES (42)');
            }
            $pdo->exec('CREATE TABLE receipts(id INT PRIMARY KEY,owner VARCHAR(10))');
        }
        $pdo=null;
    }
    for($i=0;$i<(int)getenv('LAB_SIZE');$i++) {
        $prefix=$prefixes[]='lab_'.bin2hex(random_bytes(8)).'_';
        mkdir("$root/$i",0700);
        foreach (['central','a','b'] as $name) {
            $source=$base.($name==='central'?'central':'tenant');
            $db=$prefix.$name;
            if ($sqlite) {
                if (!copy("$root/$source","$root/$i/$db".($name==="central"?"":".sqlite"))) throw new RuntimeException('sqlite clone');
            } else {
                $admin->exec("CREATE DATABASE $db".($pg?" TEMPLATE $source":""));
                $created[]=$db;
                if (!$pg) {
                    $tables=$name==='central'?['tenants']:($prepared?['receipts','reference_data']:['receipts']);
                    foreach ($tables as $table) {
                        $admin->exec("CREATE TABLE $db.$table LIKE $source.$table");
                        $admin->exec("INSERT INTO $db.$table SELECT * FROM $source.$table");
                    }
                }
            }
        }
        if ($prepared && !touch("$root/$i/prepared")) throw new RuntimeException('worker marker');
    }
    echo json_encode($prefixes,JSON_THROW_ON_ERROR)."\n";
    flush();
    fgets(STDIN);
} finally {
    $pdo=null;
    $errors=[];
    foreach (array_reverse($created) as $db) {
        try {$admin->exec("DROP DATABASE $db".($pg?" WITH (FORCE)":""));}
        catch(Throwable $e){$errors[]=$db;}
    }
    if ($errors) throw new RuntimeException("Cleanup failed ".implode(',',$errors));
}
