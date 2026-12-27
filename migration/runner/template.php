<?php
declare(strict_types=1);

namespace PestRustUnit;

// [template]: whether a worker's database still holds what its template does. The copy has the pages of
// the template, so each row keeps its place (ctid) and the transaction that wrote it (xmin). A write that
// commits adds or removes a row version, and one that rolls back leaves the visible ones as they were:
// the same versions in every table and in the catalogs are the same rows and the same schema.
// Sequences do not roll back: they are set again to the values of the template.
final class TemplateState
{
    // Tables per statement: each one is locked until its statement ends, and the server's locks are shared.
    private const int CHUNK = 50;
    // Reading the outcome of more transactions than these takes as long as the comparison.
    private const int TRANSACTIONS = 20000;
    // Catalogs that say nothing of the schema: ANALYZE writes the statistics, and the first temporary table
    // of a session leaves its schema in pg_namespace, which is read apart.
    private const string UNREAD = "'pg_statistic','pg_statistic_ext_data','pg_namespace'";

    // What restore() compares: the queries on the template, their answers and the values of its sequences.
    // Null when a change could go unseen: only a superuser reads the contents of the large objects.
    public static function capture(\PDO $pdo): ?array
    {
        $pdo->exec('set row_security = off');
        $quoted = "select format('%I.%I',n.nspname,c.relname) from pg_class c join pg_namespace n on n.oid = c.relnamespace
            where n.nspname not in ('pg_catalog','information_schema','pg_toast') and c.relpersistence <> 't' and c.relkind ";
        $tables = $pdo->query($quoted."in ('r','m') order by 1")->fetchAll(\PDO::FETCH_COLUMN);
        $versions = static fn(string $from): string => "(select count(*)||':'||coalesce(sum(hashtextextended(t.ctid::text||' '||t.xmin::text,0)),0) from $from)";
        $catalogs = $pdo->query("select relname from pg_class where relnamespace = 'pg_catalog'::regnamespace and relkind = 'r' and not relisshared
            and relname not in (".self::UNREAD.") and has_table_privilege(oid,'select') order by 1")->fetchAll(\PDO::FETCH_COLUMN);
        if (!in_array('pg_largeobject',$catalogs,true) && $pdo->query('select count(*) from pg_largeobject_metadata')->fetchColumn()) return null;
        $parts = array_map(static fn(string $catalog): string => $versions("pg_catalog.$catalog t"),$catalogs);
        $parts[] = $versions("pg_catalog.pg_namespace t where nspname !~ '^pg_(toast_)?temp_'");
        // A materialized view that was never filled cannot be read; the catalogs tell when it is.
        $unfilled = $pdo->query($quoted."= 'm' and not c.relispopulated")->fetchAll(\PDO::FETCH_COLUMN);
        foreach (array_diff($tables,$unfilled) as $table) $parts[] = $versions("only $table t");
        $queries = [];
        foreach (array_chunk($parts,self::CHUNK) as $chunk) $queries[] = 'select concat_ws(\',\','.implode(',',$chunk).')';
        $sequences = [];
        foreach ($pdo->query($quoted."= 'S' order by 1")->fetchAll(\PDO::FETCH_COLUMN) as $name) {
            [$last,$called] = $pdo->query("select last_value::text, is_called::int from $name")->fetch(\PDO::FETCH_NUM);
            $sequences[] = 'setval('.$pdo->quote($name)."::regclass,$last,".($called ? 'true' : 'false').')';
        }
        $restore = array_map(static fn(array $chunk): string => 'select '.implode(',',$chunk),array_chunk($sequences,self::CHUNK));
        return ['queries'=>$queries,'answers'=>self::answers($pdo,$queries),'restore'=>$restore];
    }

    // True when the database is the template again. False, or an exception, when it is not known to be.
    // $checked: the first transaction that the last answer for this database could not count, which this one replaces.
    public static function restore(\PDO $pdo, array $state, ?string &$checked = null): bool
    {
        $pdo->exec('set row_security = off');
        // The previous process of this worker has ended, but the server may still be closing its transaction.
        $busy = "select count(*) from pg_stat_activity where datname = current_database() and pid <> pg_backend_pid()
            and backend_type = 'client backend' and state is distinct from 'idle'";
        for ($i=0;(int)$pdo->query($busy)->fetchColumn()!==0;++$i) {
            if ($i===40) return false;
            usleep(5000);
        }
        // Taken before the comparison: what commits meanwhile is for the next answer.
        [$next,$last] = $pdo->query('select pg_snapshot_xmin(s)::text, pg_snapshot_xmax(s)::text from pg_current_snapshot() s')->fetch(\PDO::FETCH_NUM);
        if (($checked===null || self::committed($pdo,$checked,$last)) && self::answers($pdo,$state['queries'])!==$state['answers']) return false;
        $checked = $next;
        // setval() stays after a rollback, which leaves no committed transaction for the other workers to find.
        $pdo->beginTransaction();
        foreach ($state['restore'] as $query) $pdo->query($query)->fetchAll();
        $pdo->rollBack();
        return true;
    }

    // Whether a transaction from $first and before $last committed, in any database of the server: without one, nothing
    // changed in this one. One of another worker can still be open, and stays for the next answer.
    private static function committed(\PDO $pdo, string $first, string $last): bool
    {
        if ((int)$last-(int)$first>self::TRANSACTIONS) return true;
        return (bool)$pdo->query("select exists (select from generate_series($first::bigint,$last::bigint-1) x
            where coalesce(pg_xact_status(x::text::xid8),'') not in ('aborted','in progress'))::int")->fetchColumn();
    }

    private static function answers(\PDO $pdo, array $queries): array
    {
        return array_map(static fn(string $query): string => (string)$pdo->query($query)->fetchColumn(),$queries);
    }
}
