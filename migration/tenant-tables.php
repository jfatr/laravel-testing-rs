<?php
declare(strict_types=1);

// The tables of an application whose tenants have a schema of PostgreSQL each, once --boot starts one of them: without
// the schema of that tenant, so that the same Rust goes to any other, and the rest with theirs.

final class TenantTables
{
    /** @var array<string, true>|null */
    private static ?array $schemas = null;   // those of the connections before the boot
    private static array $connections = [];

    /** Call it before the boot, and only when there is one. */
    public static function before(): void
    {
        self::$schemas = [];
        foreach ((array)config('database.connections') as $name=>$config) {
            self::$connections[$name] = true;
            foreach (self::path((array)$config) as $schema) self::$schemas[$schema] = true;
        }
    }

    private static function path(array $config): array
    {
        $path = $config['search_path'] ?? $config['schema'] ?? 'public';
        return (is_array($path) ? $path : preg_split('/[\s,"\']+/', (string)$path, -1, PREG_SPLIT_NO_EMPTY)) ?: ['public'];
    }

    /** Whether what goes to this connection goes to the default one: they are of the same database. */
    public static function shared(?string $connection): bool
    {
        if (self::$schemas===null) return false;
        $default = (array)config('database.connections.'.config('database.default'));
        $own = $connection===null ? $default : (array)config("database.connections.$connection");
        return ($own['driver'] ?? '')==='pgsql' && ($default['driver'] ?? '')==='pgsql' && ($own['database'] ?? null)===($default['database'] ?? null);
    }

    /** `users` for a table of the tenant and `public.users` for one that is not. */
    public static function name(?string $connection, string $table): string
    {
        if (!self::shared($connection)) return $table;
        $connection ??= (string)config('database.default');
        $schema = str_contains($table, '.') ? substr($table, 0, strrpos($table, '.')) : null;
        $table = $schema===null ? $table : substr($table, strlen($schema)+1);
        $schema ??= isset(self::$connections[$connection]) ? self::path((array)config("database.connections.$connection"))[0] : null;
        return $schema!==null && isset(self::$schemas[$schema]) ? "$schema.$table" : $table;
    }

    /** SQL without the schema of that tenant, whose tables the search path of any other gives. */
    public static function sql(string $sql): string
    {
        if (!self::shared(null)) return $sql;
        $texts = '\bE\'(?:[^\'\\\\]|\\\\.|\'\')*+\'(*SKIP)(*FAIL)|\'(?:[^\']|\'\')*+\'(*SKIP)(*FAIL)|';
        // `"latest"."id"` is of the query's own table or alias, which is no schema.
        preg_match_all('/'.$texts.'\bas "([^"]+)"|\b(?:from|join|into|update) "([^"]+)"(?!\.)/is', $sql, $own);
        $own = array_flip([...$own[1], ...$own[2]]);
        return preg_replace_callback('/'.$texts.'"([^"]+)"\."(?=[^"]+")/is', static fn (array $found) => !isset($own[$found[1]]) && self::name(null, $found[1].'.x') === 'x' ? '"' : $found[0], $sql);
    }
}
