<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Foundation\Application;

// [template] on MySQL, MariaDB and SQLite. PostgreSQL copies a database itself (suite.php, template.php).
final class TemplateCopies
{
    // Where a MySQL template keeps what it was built from. The copies do not have it.
    private const string MARK = 'laravel_testing_template';

    private static function name(string $name): string
    {
        return '`'.str_replace('`','``',$name).'`';
    }

    // --- MySQL and MariaDB ------------------------------------------------

    // Creates those that are missing.
    public static function createMysql(\PDO $pdo, array $config, array $databases): void
    {
        $charset = preg_replace('/\W/','',(string)($config['charset'] ?? '')) ?: 'utf8mb4';
        $collation = preg_replace('/\W/','',(string)($config['collation'] ?? ''));
        foreach ($databases as $database)
            $pdo->exec('create database if not exists '.self::name($database)." character set $charset".($collation ? " collate $collation" : ''));
    }

    public static function emptyMysql(\PDO $pdo, array $config, array $databases): void
    {
        foreach ($databases as $database) $pdo->exec('drop database if exists '.self::name($database));
        self::createMysql($pdo,$config,$databases);
    }

    public static function mysqlMark(\PDO $pdo, string $database): string
    {
        $exists = $pdo->prepare('select count(*) from information_schema.tables where table_schema = ? and table_name = ?');
        $exists->execute([$database,self::MARK]);
        return $exists->fetchColumn() ? (string)$pdo->query('select mark from '.self::name($database).'.'.self::MARK)->fetchColumn() : '';
    }

    public static function markMysql(\PDO $pdo, string $database, ?string $mark): void
    {
        $table = self::name($database).'.'.self::MARK;
        $pdo->exec("drop table if exists $table");
        if ($mark===null) return;
        $pdo->exec("create table $table (mark longtext not null)");
        $pdo->prepare("insert into $table values (?)")->execute([$mark]);
    }

    // MySQL has no copy of a database: each table is created as it is, and its rows inserted from the template.
    public static function copyMysql(\PDO $pdo, array $config, string $template, string $copy): void
    {
        self::emptyMysql($pdo,$config,[$copy]);
        [$from,$to] = [self::name($template),self::name($copy)];
        $pdo->exec("use $to");
        $pdo->exec("set foreign_key_checks = 0, unique_checks = 0, sql_mode = 'NO_AUTO_VALUE_ON_ZERO'");
        $tables = $pdo->query("show full tables from $from")->fetchAll(\PDO::FETCH_NUM);
        // The definitions of the template can name its database.
        $define = static function (string $kind, string $name) use ($pdo,$from,$to): void {
            $row = $pdo->query("show create $kind $from.".self::name($name))->fetch(\PDO::FETCH_NUM);
            // Triggers and routines have their sql_mode before it.
            $sql = $row[in_array($kind,['table','view'],true) ? 1 : 2];
            $pdo->exec(preg_replace('/ DEFINER=`(?:[^`]|``)*`@`(?:[^`]|``)*`/','',str_replace("$from.","$to.",$sql),1));
        };
        foreach ($tables as [$table,$type]) {
            if ($type!=='BASE TABLE' || $table===self::MARK) continue;
            $define('table',$table);
            if (!$pdo->query("select exists(select 1 from $from.".self::name($table).')')->fetchColumn()) continue;
            // MySQL computes the generated columns again.
            $columns = $pdo->prepare("select column_name from information_schema.columns where table_schema = ? and table_name = ? and generation_expression = '' order by ordinal_position");
            $columns->execute([$template,$table]);
            $list = implode(',',array_map(self::name(...),$columns->fetchAll(\PDO::FETCH_COLUMN)));
            $pdo->exec("insert into $to.".self::name($table)." ($list) select $list from $from.".self::name($table));
        }
        $views = array_column(array_filter($tables,static fn($row)=>$row[1]==='VIEW'),0);
        // A view can read another one that comes later.
        for ($left=count($views);$views;$left=count($views)) {
            foreach ($views as $i=>$view) {
                try {
                    $define('view',$view);
                    unset($views[$i]);
                } catch (\PDOException $error) {}
            }
            if (count($views)===$left) throw $error;
        }
        foreach (['trigger'=>'trigger_name from information_schema.triggers where trigger_schema','function'=>"routine_name from information_schema.routines where routine_type = 'FUNCTION' and routine_schema",
            'procedure'=>"routine_name from information_schema.routines where routine_type = 'PROCEDURE' and routine_schema"] as $kind=>$source) {
            $names = $pdo->prepare("select $source = ?");
            $names->execute([$template]);
            foreach ($names->fetchAll(\PDO::FETCH_COLUMN) as $name) $define($kind,$name);
        }
    }

    // What tells whether a copy is still what its template was: the checksum of each table and its definition.
    // The counters of the ids do not roll back: restoreMysql() sets them again.
    public static function mysqlState(\PDO $pdo, string $database): array
    {
        $pdo->exec('use '.self::name($database));
        try {
            // MySQL 8 keeps the counters of its catalog for a day.
            $pdo->exec('set session information_schema_stats_expiry = 0');
        } catch (\PDOException) {}
        $read = static function (string $sql) use ($pdo,$database): array {
            $query = $pdo->prepare($sql);
            $query->execute([$database]);
            return $query->fetchAll(\PDO::FETCH_NUM);
        };
        $tables = $read("select table_name, table_type, auto_increment from information_schema.tables where table_schema = ? and table_name <> '".self::MARK."' order by 1");
        $schema = [
            array_map(static fn($row)=>[$row[0],$row[1]],$tables),
            $read("select table_name, column_name, ordinal_position, column_default, is_nullable, column_type, collation_name, extra from information_schema.columns where table_schema = ? and table_name <> '".self::MARK."' order by 1, 3"),
            $read('select table_name, index_name, seq_in_index, column_name, non_unique from information_schema.statistics where table_schema = ? order by 1, 2, 3'),
            $read('select table_name, constraint_name, column_name, referenced_table_name, referenced_column_name from information_schema.key_column_usage where table_schema = ? order by 1, 2, 3'),
            $read('select trigger_name, action_statement from information_schema.triggers where trigger_schema = ? order by 1'),
        ];
        $counters = $names = [];
        foreach ($tables as [$table,$type,$next]) if ($type==='BASE TABLE') {
            $names[] = self::name($table);
            if ($next!==null) $counters[$table] = (int)$next;
        }
        $rows = $names ? array_map(static fn($row)=>[substr((string)strstr($row[0],'.'),1),$row[1]],$pdo->query('checksum table '.implode(',',$names))->fetchAll(\PDO::FETCH_NUM)) : [];
        return ['rows'=>hash('xxh128',serialize([$schema,$rows])),'counters'=>$counters];
    }

    public static function restoreMysql(\PDO $pdo, string $database, array $state): bool
    {
        // The previous process of this worker has ended, but the server may still be rolling its transaction back.
        $busy = $pdo->prepare('select count(*) from information_schema.processlist where db = ? and id <> connection_id()');
        for ($i=0;$busy->execute([$database]) && (int)$busy->fetchColumn()!==0;++$i) {
            if ($i===40) return false;
            usleep(5000);
        }
        $now = self::mysqlState($pdo,$database);
        if ($now['rows']!==$state['rows']) return false;
        foreach ($state['counters'] as $table=>$next)
            if (($now['counters'][$table] ?? $next)!==$next) $pdo->exec('alter table '.self::name((string)$table)." auto_increment = $next");
        return true;
    }

    // --- SQLite -----------------------------------------------------------

    public static function sqliteTemplate(): string
    {
        return getenv('UNIT_SUITE_QUEUE').'/template.sqlite';
    }

    public static function removeSqlite(string $path): void
    {
        foreach (['','-wal','-shm','-journal'] as $suffix) if (is_file($path.$suffix)) unlink($path.$suffix);
    }

    // A case that refreshes its database takes the file of the template.
    public static function restoreSqliteFile(Application $app, string $connection, string $path): void
    {
        $app['db']->purge($connection);
        self::removeSqlite($path);
        if (!copy(self::sqliteTemplate(),$path)) throw new \RuntimeException("Cannot copy the template to $path");
    }

    // The same for a database in memory, which only its own connection can write. False: with a virtual table,
    // whose own tables SQLite does not let anybody create, Laravel migrates.
    public static function restoreSqliteMemory(\PDO $pdo): bool
    {
        $quote = static fn(string $name): string => '"'.str_replace('"','""',$name).'"';
        $pdo->exec('attach database '.$pdo->quote(self::sqliteTemplate()).' as template');
        try {
            $items = $pdo->query("select type, name, sql from template.sqlite_master where sql is not null and name not like 'sqlite\\_%' escape '\\' order by rowid")->fetchAll(\PDO::FETCH_NUM);
            if (array_any($items,static fn($item)=>stripos($item[2],'create virtual')===0)) return false;
            if ($pdo->query("select count(*) from main.sqlite_master where name not like 'sqlite\\_%' escape '\\'")->fetchColumn()) return false;
            $keys = (int)$pdo->query('pragma foreign_keys')->fetchColumn();
            $pdo->exec('pragma foreign_keys = off');
            $pdo->exec('begin');
            foreach ($items as [$type,,$sql]) if ($type==='table') $pdo->exec($sql);
            foreach ($items as [$type,$name]) if ($type==='table') {
                // The generated columns are computed again.
                $columns = implode(',',array_map($quote,array_column(array_filter($pdo->query('pragma template.table_xinfo('.$quote($name).')')->fetchAll(\PDO::FETCH_ASSOC),
                    static fn($column)=>(int)$column['hidden']===0),'name')));
                $pdo->exec('insert into main.'.$quote($name)." ($columns) select $columns from template.".$quote($name));
            }
            if ($pdo->query("select count(*) from template.sqlite_master where name = 'sqlite_sequence'")->fetchColumn()) {
                $pdo->exec('delete from main.sqlite_sequence');
                $pdo->exec('insert into main.sqlite_sequence select * from template.sqlite_sequence');
            }
            foreach (['index','view','trigger'] as $kind) foreach ($items as [$type,,$sql]) if ($type===$kind) $pdo->exec($sql);
            $pdo->exec('commit');
            $pdo->exec('pragma foreign_keys = '.($keys ? 'on' : 'off'));
            return true;
        } finally {
            if ($pdo->inTransaction()) $pdo->exec('rollback');
            $pdo->exec('detach database template');
        }
    }
}
