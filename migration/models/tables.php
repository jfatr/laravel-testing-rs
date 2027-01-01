<?php
// The tables that the models use: any schema of any connection, on PostgreSQL, SQLite, MySQL and MariaDB.
// Every column says its type by PostgreSQL's name for it, whatever the database.
use Illuminate\Database\Connection;
use Illuminate\Database\Eloquent\Concerns\HasUuids;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations as R;
use Illuminate\Support\Str;

trait Tables
{
    private array $catalogs = [];    // connection => what it holds
    public array $tenants = [];      // connection => the schemas of which each tenant has one

    // What a connection reads: its driver, the schemas where it looks for a table, in order, and every table of the server's database.
    private function catalog(Connection $connection): array
    {
        $name = $connection->getName();
        if (isset($this->catalogs[$name])) return $this->catalogs[$name];
        $driver = $connection->getDriverName();
        $lower = static fn(array $rows)=>array_map(static fn($row)=>array_change_key_case((array)$row), $rows);
        [$path, $tables] = match ($driver) {
            'pgsql'=>[json_decode($connection->selectOne('select array_to_json(current_schemas(false)) as path')->path, true),
                $lower($connection->select("select table_schema, table_name from information_schema.tables where table_schema not in ('pg_catalog','information_schema') order by table_schema, table_name"))],
            'mysql','mariadb'=>[[$connection->getDatabaseName()],
                $lower($connection->select("select table_schema, table_name from information_schema.tables where table_schema not in ('mysql','information_schema','performance_schema','sys') order by table_schema, table_name"))],
            'sqlite'=>[['main'],$lower($connection->select("select schema as table_schema, name as table_name from pragma_table_list where type in ('table','view') and name not like 'sqlite_%' order by schema, name"))],
            default=>throw new NoRust("a connection to $driver"),
        };
        $where = [];
        foreach ($tables as $one) $where[$one['table_name']][] = $one['table_schema'];
        return $this->catalogs[$name] = ['driver'=>$driver,'path'=>$path,'where'=>$where,'connection'=>$connection,'schemas'=>[]];
    }

    // The columns and the unique ones of every table of a schema: read once, only for the schemas that a model uses.
    private function schema(Connection $connection, string $schema): array
    {
        $catalog = $this->catalog($connection);
        if (isset($catalog['schemas'][$schema])) return $catalog['schemas'][$schema];
        $columns = $unique = $keys = [];
        $add = static function (string $table, string $column, string $type, bool $nullable, bool $default, bool $generated, bool $text = false) use (&$columns): void {
            $columns[$table][$column] = (object)['table_name'=>$table,'column_name'=>$column,'udt_name'=>$type,'nullable'=>$nullable,'has_default'=>$default,'generated'=>$generated,'text'=>$text];
        };
        if ($catalog['driver']==='pgsql') {
            foreach ($connection->select("select c.table_name, c.column_name, c.udt_name, c.is_nullable='YES' as nullable,
                c.column_default is not null or c.is_identity='YES' as has_default, c.is_generated='ALWAYS' as generated
                from information_schema.columns c where c.table_schema=? order by c.table_name, c.ordinal_position", [$schema]) as $row) $add($row->table_name, $row->column_name, $row->udt_name, (bool)$row->nullable, (bool)$row->has_default, (bool)$row->generated);
            foreach ($connection->select("select t.relname as table_name, i.indisprimary as is_primary, array_to_json(array(select a.attname from unnest(i.indkey::int[]) with ordinality as k(n, at) join pg_attribute a on a.attrelid=t.oid and a.attnum=k.n where k.at<=i.indnkeyatts order by k.at)) as columns
                from pg_index i join pg_class t on t.oid=i.indrelid join pg_namespace n on n.oid=t.relnamespace
                where i.indisunique and i.indpred is null and i.indexprs is null and n.nspname=? order by t.relname, i.indisprimary desc, i.indexrelid", [$schema]) as $row) $keys[$row->table_name][] = json_decode($row->columns, true);
        } elseif ($catalog['driver']==='sqlite') {
            foreach ($catalog['where'] as $table=>$schemas) if (in_array($schema, $schemas, true)) {
                $table = (string)$table; $own = [];
                foreach ($connection->select('select * from pragma_table_xinfo(?, ?)', [$table,$schema]) as $row) {
                    if ($row->pk) $own[$row->pk] = $row->name;
                    $add($table, $row->name, self::plainType(strtolower($row->type), ''), !$row->notnull, $row->dflt_value!==null, $row->hidden>=2, true);
                }
                ksort($own);
                if ($own) $keys[$table][] = array_values($own);
                foreach ($connection->select('select * from pragma_index_list(?, ?)', [$table,$schema]) as $index) if ($index->unique && !$index->partial && $index->origin!=='pk') {
                    $of = array_column($connection->select('select name from pragma_index_info(?, ?) order by seqno', [$index->name,$schema]), 'name');
                    if (!in_array(null, $of, true)) $keys[$table][] = $of;
                }
            }
        } else {
            // MariaDB keeps JSON as a text that has to be valid.
            $json = [];
            if ($connection->getDriverName()==='mariadb' || str_contains(strtolower($connection->selectOne('select version() as version')->version), 'mariadb'))
                foreach ($connection->select('select table_name as t, check_clause as c from information_schema.check_constraints where constraint_schema=?', [$schema]) as $row) if (preg_match('/^json_valid\(`(.+)`\)$/i', $row->c, $of)) $json[$row->t][$of[1]] = true;
            foreach ($connection->select('select table_name as t, column_name as c, column_type as type, is_nullable as nullable, column_default as value, extra as extra, generation_expression as generation
                from information_schema.columns where table_schema=? order by table_name, ordinal_position', [$schema]) as $row)
                $add($row->t, $row->c, isset($json[$row->t][$row->c]) ? 'json' : self::plainType(strtolower($row->type), 'mysql'), $row->nullable==='YES', $row->value!==null && $row->value!=='NULL' || str_contains((string)$row->extra, 'auto_increment'), (string)$row->generation!=='', true);
            $found = [];
            foreach ($connection->select('select table_name as t, index_name as i, column_name as c from information_schema.statistics where table_schema=? and non_unique=0 order by table_name, index_name=\'PRIMARY\' desc, index_name, seq_in_index', [$schema]) as $row) $found[$row->t][$row->i][] = $row->c;
            foreach ($found as $table=>$indexes) foreach ($indexes as $of) if (!in_array(null, $of, true)) $keys[$table][] = $of;
        }
        foreach ($keys as $table=>$indexes) foreach ($indexes as $of) if (count($of)===1) $unique[$table][$of[0]] = true;
        return $this->catalogs[$connection->getName()]['schemas'][$schema] = ['columns'=>$columns,'unique'=>$unique,'keys'=>$keys];
    }

    // The declared type of a column of SQLite or MySQL, by PostgreSQL's name.
    private static function plainType(string $type, string $driver): string
    {
        $unsigned = str_contains($type, 'unsigned');
        $name = preg_replace('/[\s(].*$/', '', $type);
        return match (true) {
            preg_match('/^(tinyint\(1\)|bool|boolean)\b/', $type)===1 && !$unsigned=>'bool',
            $driver==='' && in_array($name, ['integer','int','bigint','smallint','mediumint','tinyint'], true)=>'int8',
            $name==='bigint'=>'int8', in_array($name, ['int','integer'], true)=>$unsigned ? 'int8' : 'int4', $name==='mediumint'=>'int4',
            $name==='smallint'=>$unsigned ? 'int4' : 'int2', in_array($name, ['tinyint','year'], true)=>'int2',
            $type==='char(36)' || $name==='uuid'=>'uuid',
            in_array($name, ['varchar','char','nvarchar','text','tinytext','mediumtext','longtext','clob','enum','set','character','string',''], true)=>'varchar',
            in_array($name, ['decimal','numeric'], true)=>'numeric', $name==='float' && $driver!==''=>'float4', in_array($name, ['float','double','real'], true)=>'float8',
            in_array($name, ['datetime','timestamp'], true)=>'timestamp', $name==='date'=>'date', $name==='time'=>'time',
            in_array($name, ['json','jsonb'], true)=>'json', in_array($name, ['blob','tinyblob','mediumblob','longblob','binary','varbinary'], true)=>'bytea',
            $name==='inet'=>'inet', default=>$type,
        };
    }

    // SQLite has no type for a UUID: it is the key that a model with HasUuids makes, and the column of a relation that keeps one.
    private function uuids(): void
    {
        $refers = [];
        foreach ($this->models as $class=>$m) {
            if ($m['model']->getConnection()->getDriverName()!=='sqlite') continue;
            if (in_array(HasUuids::class, class_uses_recursive($class), true) && Str::isUuid($m['model']->newUniqueId()))
                if (in_array($m['key'], $m['model']->uniqueIds(), true) && $m['columns'][$m['key']]->udt_name==='varchar') $m['columns'][$m['key']]->udt_name = 'uuid';
            foreach ($this->built($class) as $relation) {
                if (!$relation instanceof R\Relation || !($other=$this->models[$relation->getRelated()::class] ?? null)) continue;
                $pivot = $relation instanceof R\BelongsToMany ? $this->located($m['model']->getConnection(), $relation->getTable())['columns'] ?? [] : [];
                foreach (match (true) {
                    $relation instanceof R\MorphTo=>[],
                    $relation instanceof R\BelongsTo=>[[$m['columns'][$relation->getForeignKeyName()] ?? null,$other['columns'][$relation->getOwnerKeyName()] ?? null]],
                    $relation instanceof R\HasOneOrMany=>[[$other['columns'][$relation->getForeignKeyName()] ?? null,$m['columns'][$relation->getLocalKeyName()] ?? null]],
                    $relation instanceof R\BelongsToMany=>[[$pivot[$relation->getForeignPivotKeyName()] ?? null,$m['columns'][$relation->getParentKeyName()] ?? null],
                        [$pivot[$relation->getRelatedPivotKeyName()] ?? null,$other['columns'][$relation->getRelatedKeyName()] ?? null]],
                    default=>[],
                } as [$column,$key]) if ($column && $key && $column->udt_name==='varchar') $refers[spl_object_id($column)][] = [$column,$key];
            }
        }
        // One that keeps the key of several models is a UUID when all of them are.
        do {
            $isChanged = false;
            foreach ($refers as $id=>$pairs) if (!array_any($pairs, static fn($pair)=>$pair[1]->udt_name!=='uuid')) {
                $pairs[0][0]->udt_name = 'uuid';
                unset($refers[$id]);
                $isChanged = true;
            }
        } while ($isChanged);
    }

    // The columns of a table as its connection finds it, or null: [schema, columns, unique, keys].
    private function located(Connection $connection, string $table): ?array
    {
        $catalog = $this->catalog($connection);
        $prefix = $connection->getTablePrefix();
        [$schema, $name] = str_contains($table, '.') ? [substr($table, 0, strrpos($table, '.')),$prefix.substr($table, strrpos($table, '.')+1)] : [null,$prefix.$table];
        // A MySQL connection may name another database, and PostgreSQL its own one before the schema.
        if ($schema!==null && $catalog['driver']==='pgsql' && str_contains($schema, '.')) $schema = substr($schema, strrpos($schema, '.')+1);
        $where = $catalog['where'][$name] ?? [];
        $of = $schema!==null ? (in_array($schema, $where, true) ? $schema : null) : (array_values(array_intersect($catalog['path'], $where))[0] ?? null);
        $place = $schema!==null ? "$schema.$name" : $name;
        if ($of===null) {
            // Not where the connection looks: the schemas of the tenants, when every one has the same table.
            if ($schema!==null || !$where || $catalog['driver']!=='pgsql') return null;
            $shapes = $connection->select("select md5(string_agg(column_name||' '||udt_name||' '||is_nullable, ',' order by ordinal_position)) as shape, min(table_schema) as first, count(distinct table_schema) as many
                from (select * from information_schema.columns where table_name=? and table_schema not in ('pg_catalog','information_schema') order by table_schema, ordinal_position) c group by table_schema", [$name]);
            if (count(array_unique(array_column($shapes, 'shape')))!==1) throw new NoRust("its table $name is in the schemas ".implode(', ', $where).", which are not where the connection looks, and they differ: name one with --boot");
            $of = $where[0];
            $this->tenants[$connection->getName()] = array_values(array_unique([...($this->tenants[$connection->getName()] ?? []),...$where]));
        }
        $found = $this->schema($connection, $of);
        return !isset($found['columns'][$name]) ? null : ['schema'=>$of,'place'=>$place,'tenant'=>$schema===null && !in_array($of, $catalog['path'], true),
            'also'=>$schema===null ? array_values(array_diff($where, [$of])) : [],
            'columns'=>$found['columns'][$name],'unique'=>$found['unique'][$name] ?? [],'keys'=>$found['keys'][$name] ?? []];
    }

    // How the Rust of a model names a table of its connection: with its prefix and its schema.
    private function place(array $m, string $table): string
    {
        $prefix = $m['model']->getConnection()->getTablePrefix();
        $table = $prefix==='' ? $table : substr_replace($table, $prefix, (int)strrpos('.'.$table, '.'), 0);
        $name = $m['model']->getConnectionName();
        if (!TenantTables::shared($name) || !str_contains($table, '.') && ($this->located($m['model']->getConnection(), $table)['tenant'] ?? false)) return $table;
        return TenantTables::name($name, $table);
    }

    // The type of a column of a table that may have no model, such as a pivot.
    private function typeOf(array $m, string $table, string $column): ?string
    {
        $found = $this->located($m['model']->getConnection(), $table)['columns'][$column] ?? null;
        return $found ? self::TYPES[$found->udt_name] ?? null : null;
    }

    // The current time for a date of such a table.
    private function stampOf(array $m, string $table, string $column): string
    {
        $found = $this->located($m['model']->getConnection(), $table)['columns'][$column] ?? null;
        return self::nowFor(['zone'=>config('app.timezone')==='UTC' || $found?->udt_name==='timestamptz']);
    }

    // connections.rs: which connection each model goes to, and how to choose it. What stays beside a row asks it for that row's, in every app.
    private function connections(string $output): void
    {
        $named = $tenants = [];
        foreach ($this->models as $m) {
            if ($m['on']!==null) $named[$m['on']][] = $m['name'];
            elseif ($m['tenant']) $tenants[] = $m['name'];
        }
        ksort($named);
        $list = static fn(array $names)=>implode(', ', array_map(static fn($name)=>"`$name`", $names));
        $consts = ''; $all = [];
        foreach ($named as $name=>$models) {
            $catalog = $this->catalog(Illuminate\Support\Facades\DB::connection($name));
            $const = preg_replace('/^(?=\d)/', 'C', preg_replace('/\W+/', '_', strtoupper(Illuminate\Support\Str::snake((string)$name))));
            while (in_array($const, ['NAMED',...$all], true)) $const .= '_';
            $all[] = $const;
            $consts .= "\n/// {$catalog['driver']}, whose tables were read in ".$list($catalog['path']).(($tenant=$this->tenants[$name] ?? []) ? '; those of a tenant are in '.$list(array_slice($tenant, 0, 6)).(count($tenant)>6 ? ' and others' : '') : '').".\n/// Its models: ".$list($models).".\npub const $const: &str = ".quote((string)$name).";\n";
        }
        $default = $this->tenants[Illuminate\Support\Facades\DB::getDefaultConnection()] ?? [];
        $this->put($output.'/connections.rs', strtr(file_get_contents(__DIR__.'/connections.rs'), [
            "/*CONNECTIONS*/\n"=>$consts."\n/// Every connection that a model names. The application has to define each one.\npub const NAMED: &[&str] = &[".implode(', ', $all)."];\n",
            "/*TENANTS*/\n"=>$tenants ? "//!\n//! These models name no connection and their tables are in the schema of each tenant (".$list(array_slice($default, 0, 6))."): run\n//! what uses them inside [`within`]: ".$list($tenants).".\n" : '',
        ]));
    }
}
