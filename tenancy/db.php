<?php
// The same process owns creation and cleanup. Only drop databases we created.
$driver=getenv('LAB_DRIVER');
$prefix=getenv('LAB_PREFIX');
if (!in_array($driver,['mysql','pgsql'],true) || !preg_match('/^lab_[a-f0-9]{16}_$/D',$prefix)) exit(2);
$connect=fn($db)=>new PDO($driver.':host=127.0.0.1;port='.intval(getenv('LAB_PORT')).';dbname='.$db,getenv('LAB_USER'),getenv('LAB_PASSWORD'),[PDO::ATTR_ERRMODE=>PDO::ERRMODE_EXCEPTION]);
$admin=$connect($driver==='mysql'?'information_schema':'postgres');
$created=[];
try {
    foreach (['central','a','b'] as $name) {
        $db=$prefix.$name;
        $admin->exec("CREATE DATABASE $db");
        $created[]=$db;
        $pdo=$connect($db);
        if ($name==='central') {
            $pdo->exec('CREATE TABLE tenants(id VARCHAR(10) PRIMARY KEY,data JSON)');
            $pdo->exec("INSERT INTO tenants VALUES ('a','{}'),('b','{}')");
        } else {
            $pdo->exec('CREATE TABLE receipts(case_id VARCHAR(60) PRIMARY KEY,owner VARCHAR(10))');
        }
        $pdo=null;
    }
    echo "ready\n";
    flush();
    if (trim(fgets(STDIN))==='verify') {
        foreach (['a','b'] as $key) {
            $pdo=$connect($prefix.$key);
            $counts[$key]=[$pdo->query("SELECT COUNT(*) FROM receipts")->fetchColumn(),$pdo->query("SELECT COUNT(*) FROM receipts WHERE owner <> '$key'")->fetchColumn()];
            $pdo=null;
        }
        echo json_encode($counts)."\n";
    }
} finally {
    $pdo=null;
    foreach (array_reverse($created) as $db) $admin->exec("DROP DATABASE $db");
}
