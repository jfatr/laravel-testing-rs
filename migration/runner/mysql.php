<?php
declare(strict_types=1);

namespace PestRustUnit;

final class MysqlSeedLimit extends \RuntimeException {}

// A description of a small, migrated InnoDB database. Use a private session for all of this:
// neither USE nor the temporary changes to foreign_key_checks and sql_mode reach a test.
final class MysqlTemplate
{
    // GET_LOCK is scoped to the server, including clients using another host alias or OS user.
    private static function acquire(\PDO $pdo, string $database): int
    {
        $name = $pdo->quote($database);
        $key = $pdo->query("select sha2(concat('laravel-testing/',if(@@lower_case_table_names,lower($name),$name)),256)")->fetchColumn();
        $lock = $pdo->quote($key);
        if ((int)$pdo->query("select get_lock($lock,0)")->fetchColumn()!==1) {
            $owner = $pdo->query("select is_used_lock($lock)")->fetchColumn();
            throw new \RuntimeException("Cannot lock $database".($owner ? ": another run holds MySQL session $owner" : ''));
        }
        // The session does no further work while the pools run.
        $pdo->exec('set session wait_timeout = 31536000');
        return (int)$pdo->query('select connection_id()')->fetchColumn();
    }

    // A forked prepareTokens child would send COM_QUIT on the controller's inherited PDO
    // when it exits. Open the connection in a sibling instead, before preparing any workers.
    public static function guard(\Closure $connect, string $database): void
    {
        if (!function_exists('pcntl_fork')) {
            static $session;
            $owner = self::acquire($session=$connect(),$database);
        } else {
            [$controller,$holder] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
            $pid = pcntl_fork();
            if ($pid===-1) throw new \RuntimeException('Cannot start the MySQL lock holder');
            if (!$pid) {
                fclose($controller);
                try {
                    $session = $connect();
                    $owner = self::acquire($session,$database);
                } catch (\Throwable $e) {
                    fwrite($holder,$e->getMessage()."\n");
                    exit(1);
                }
                fwrite($holder,"$owner\n");
                // Wait for explicit release or EOF if the controller was killed.
                stream_set_timeout($holder,31536000);
                fread($holder,1);
                exit(0);
            }
            fclose($holder);
            $owner = trim((string)fgets($controller));
            if (!ctype_digit($owner)) {
                pcntl_waitpid($pid,$status);
                throw new \RuntimeException($owner ?: "Failed to lock $database on MySQL");
            }
            $parent = getmypid();
            register_shutdown_function(static function () use ($parent,$controller,$pid): void {
                if (getmypid()!==$parent) return;
                stream_socket_shutdown($controller,STREAM_SHUT_WR);
                fclose($controller);
                pcntl_waitpid($pid,$status);
            });
        }
        fwrite(STDERR,"[template] Locked $database on MySQL session $owner for controller ".getmypid()."\n");
    }

    private static function quote(string $name): string
    {
        return '`'.str_replace('`','``',$name).'`';
    }

    private static function select(\PDO $pdo, string $database): void
    {
        $pdo->exec('use '.self::quote($database));
        $pdo->exec('set session sql_quote_show_create = 1, lock_wait_timeout = 2, innodb_lock_wait_timeout = 2');
        $pdo->exec('set names utf8mb4');
        $pdo->exec('set character_set_results = binary');
        $pdo->exec("set session sql_mode = 'STRICT_ALL_TABLES,NO_AUTO_VALUE_ON_ZERO'");
        $pdo->exec("set time_zone = '+00:00'");
        if ($pdo->query('select database()')->fetchColumn()!==$database) throw new \RuntimeException('Unexpected database');
    }

    // information_schema silently omits objects for which the account has no privileges.
    // Require direct grants across this schema, including the privilege to see each kind
    // of stored program. A role or a collection of table grants may be enough, but is
    // harder to prove. In that case run the migrations.
    private static function checkVisibility(\PDO $pdo): void
    {
        $account = "concat(quote(substring_index(current_user(),'@',1)),'@',quote(substring_index(current_user(),'@',-1)))";
        $grants = $pdo->query("select privilege_type from information_schema.user_privileges where grantee=$account
            union select privilege_type from information_schema.schema_privileges
            where grantee=$account and cast(database() as binary) like cast(table_schema as binary)")->fetchAll(\PDO::FETCH_COLUMN);
        $missing = array_diff(['SELECT','TRIGGER','EVENT','EXECUTE','SHOW VIEW'],$grants);
        if ($missing) throw new \RuntimeException('Cannot verify schema privileges: '.implode(', ',$missing));
    }

    // Check an existing template before migrate:fresh, which can leave views and routines behind.
    public static function checkDatabase(\PDO $pdo, string $database): void
    {
        self::select($pdo,$database);
        self::checkObjects($pdo);
    }

    private static function checkObjects(\PDO $pdo): void
    {
        self::checkVisibility($pdo);
        foreach (['triggers'=>'trigger_schema','routines'=>'routine_schema','events'=>'event_schema'] as $object=>$schema) {
            if ($pdo->query("select 1 from information_schema.$object where $schema=database() limit 1")->fetchColumn()) {
                throw new \RuntimeException("Database has $object");
            }
        }
        if ($pdo->query("select 1 from information_schema.views where table_schema=database() limit 1")->fetchColumn()) {
            throw new \RuntimeException('Database has views');
        }
    }

    private static function tables(\PDO $pdo): array
    {
        self::checkObjects($pdo);
        $tables = [];
        foreach ($pdo->query('select table_name, table_type, engine from information_schema.tables where table_schema=database()')->fetchAll(\PDO::FETCH_NUM) as [$name,$type,$engine]) {
            if ($type!=='BASE TABLE' || $engine!=='InnoDB') throw new \RuntimeException("Unsupported $type or engine on $name");
            $table = self::quote($name);
            $tables[$table] = $pdo->query("show create table $table")->fetch(\PDO::FETCH_NUM)[1];
        }
        ksort($tables);
        return $tables;
    }

    private static function defaults(\PDO $pdo): string
    {
        return $pdo->query('select default_collation_name from information_schema.schemata where schema_name=database()')->fetchColumn();
    }

    public static function capture(\PDO $pdo, string $database): array
    {
        self::select($pdo,$database);
        $tables = self::tables($pdo);
        if ($pdo->query('select 1 from information_schema.key_column_usage where table_schema=database()
            and referenced_table_schema<>database() limit 1')->fetchColumn()) {
            throw new \RuntimeException('Foreign key to another database');
        }
        $columns = $all = $seed = [];
        foreach ($tables as $table=>$ddl) {
            if (preg_match('/\b(?:DATA DIRECTORY|INDEX DIRECTORY|TABLESPACE|SYSTEM VERSIONING)/i',$ddl)) {
                throw new \RuntimeException("Unsupported storage or external reference on $table");
            }
            $columns[$table] = [];
            foreach ($pdo->query("show full columns from $table")->fetchAll(\PDO::FETCH_NUM) as $column) {
                // Text protocol FLOAT can round distinct values to the same six digits.
                $all[$table][] = self::quote($column[0]).(preg_match('/^float\b/i',$column[1]) ? ' + 0e0' : '');
                // EXTRA can also be DEFAULT_GENERATED or INVISIBLE. Both are writable.
                if (!preg_match('/(VIRTUAL|STORED|PERSISTENT) GENERATED/i',$column[6])) $columns[$table][] = self::quote($column[0]);
            }
            $columns[$table] = implode(',',$columns[$table]);
            $all[$table] = implode(',',$all[$table]);
            if ($pdo->query("select 1 from $table limit 1")->fetchColumn()) {
                $seed[$table] = self::rows($pdo,$table,$all[$table],1025);
                if (count($seed[$table])>1024) throw new MysqlSeedLimit("More than 1024 seed rows in $table");
            }
        }
        return ['source'=>$database,'collation'=>self::defaults($pdo),'tables'=>$tables,'columns'=>$columns,'all'=>$all,'seed'=>$seed];
    }

    private static function rows(\PDO $pdo, string $table, string $columns, int $limit): array
    {
        $rows = $pdo->query("select $columns from $table limit $limit")->fetchAll(\PDO::FETCH_NUM);
        $rows = array_map('serialize',$rows);
        sort($rows,SORT_STRING);
        return $rows;
    }

    // Only at a migration boundary. One existence probe per initially empty table,
    // including writes from other sessions. SHOW CREATE includes the next AUTO_INCREMENT.
    private static function changed(\PDO $pdo, array $state, ?array &$counters = null): ?array
    {
        if (self::defaults($pdo)!==$state['collation']) return null;
        $actual = self::tables($pdo);
        if (array_keys($actual)!==array_keys($state['tables'])) return null;
        $dirty = array_diff_assoc($state['tables'],$actual);
        // MySQL adds an explicit character set when a column's COLLATE is replayed.
        // A collation already identifies its character set. Never edit quoted text.
        $charset = <<<'REGEX'
~(?:'(?:[^'\\]|\\.|'')*'|`(?:[^`]|``)*`)(*SKIP)(*F)| CHARACTER SET \w+(?= COLLATE \w+)~s
REGEX;
        foreach ($dirty as $table=>$ddl) {
            $expected = preg_replace($charset,'',$ddl);
            $found = preg_replace($charset,'',$actual[$table]);
            if ($expected===null || $found===null) continue;
            if ($expected===$found) {
                unset($dirty[$table]);
                continue;
            }
            // Only choose ALTER as a repair. Verification below still requires an exact match.
            $next = '/\) ENGINE=InnoDB\K AUTO_INCREMENT=([0-9]+)/';
            if ($counters!==null && preg_replace($next,'',$expected)===preg_replace($next,'',$found)) {
                $counters[$table] = preg_match($next,$expected,$match) ? $match[1] : '1';
                unset($dirty[$table]);
            }
        }
        // A definition means recreate the table. Null means only its rows changed.
        $empty = [];
        foreach (array_diff_key($actual,$dirty) as $table=>$ddl) {
            $seed = $state['seed'][$table] ?? null;
            if ($seed===null) $empty[$table] = "exists(select 1 from $table)";
            elseif (self::rows($pdo,$table,$state['all'][$table],count($seed)+1)!==$seed) $dirty[$table] = null;
        }
        // Hundreds of references in one prepared statement can exhaust MySQL's
        // table definition cache during parallel copies (ER_NEED_REPREPARE).
        foreach (array_chunk($empty,64,true) as $batch) {
            $flags = $pdo->query('select '.implode(',',$batch))->fetch(\PDO::FETCH_NUM);
            foreach (array_keys($batch) as $i=>$table) if ($flags[$i]) $dirty[$table] = null;
        }
        return $dirty;
    }

    public static function restore(\PDO $pdo, array $state, string $database, bool $fresh = false, bool $connected = false): void
    {
        // A fresh worker has no selected database yet. Bound the very first DROP too.
        $pdo->exec('set session lock_wait_timeout = 2, innodb_lock_wait_timeout = 2');
        $source = self::quote($state['source']);
        $target = self::quote($database);
        if (strcasecmp($source,$target)===0) throw new \RuntimeException('Cannot replace the template itself');
        $dirty = null;
        $counters = [];
        if (!$fresh) {
            self::select($pdo,$database);
            $dirty = self::changed($pdo,$state,$counters);
            if ($dirty===[] && !$counters) return;
            if ($connected) throw new \RuntimeException('The case already connected to the changed database');
            // A discarded application can still hold an alias transaction in a reference cycle.
            gc_collect_cycles();
        }
        $replace = $dirty===null;
        if ($replace) {
            $pdo->exec("drop database if exists $target");
            $pdo->exec("create database $target collate ".self::quote($state['collation']));
            self::select($pdo,$database);
            $dirty = $state['tables'];
        }
        $pdo->exec('set foreign_key_checks = 0');
        try {
            foreach ($dirty as $table=>$definition) {
                if ($definition===null) $pdo->exec("delete from $table");
                else {
                    if (!$replace) $pdo->exec("drop table $table");
                    $pdo->exec($definition);
                }
                if (isset($state['seed'][$table])) {
                    $columns = $state['columns'][$table];
                    $pdo->exec("insert into $table ($columns) select $columns from $source.$table");
                }
            }
            foreach ($counters as $table=>$next) $pdo->exec("alter table $table auto_increment=$next");
        } finally {
            $pdo->exec('set foreign_key_checks = 1');
        }
        if (self::changed($pdo,$state)!==[]) throw new \RuntimeException('Copy differs from the migrated database');
    }
}
