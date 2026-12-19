<?php
declare(strict_types=1);

namespace PestRustUnit;

// The methods of the connector that useConnector() derives from the application's own, one
// instance per Laravel application. Each connection name of the worker database may borrow the
// session that the previous application left with the same configuration: never a reconnect,
// a database of another worker, or an unfinished transaction. Two names never share a session.
trait ReusesPostgres
{
    /** @var array<string, array{array, \PDO}> */
    private static array $idle = [];
    private array $connected = [];
    private bool $reuse = false;
    private bool $unprepared = false;

    public function configure(bool $reuse, bool $unprepared): static
    {
        $this->reuse = $reuse;
        $this->unprepared = $unprepared;
        return $this;
    }

    // PDO sends PREPARE, EXECUTE and DEALLOCATE for every query. Unprepared, it sends
    // the statement and its typed parameters in one message: PostgreSQL still binds them.
    public function getOptions(array $config)
    {
        $options = parent::getOptions($config);
        return $this->unprepared ? $options+[\Pdo\Pgsql::ATTR_DISABLE_PREPARES=>true] : $options;
    }

    public function createConnection($dsn, array $config, array $options)
    {
        $name = $config['name'] ?? null;
        if (!$this->reuse || !is_string($name) || isset($this->connected[$name]) ||
            ($config['database'] ?? null)!==getenv('DB_DATABASE')) {
            return parent::createConnection($dsn,$config,$options);
        }
        $this->connected[$name] = true;
        $key = [$dsn,$config,$options];
        [$settings,$session] = self::$idle[$name] ?? [null,null];
        unset(self::$idle[$name]);
        try {
            // Laravel reapplies its isolation, timezone and search path after
            // this method returns. Drop temporary objects, locks and GUCs first.
            // A session that a test closed, or left inside a transaction, fails here.
            if (!$session || $settings!==$key || $session->inTransaction() || $session->exec('DISCARD ALL')===false) $session = null;
        } catch (\PDOException) {
            $session = null;
        }
        $session ??= parent::createConnection($dsn,$config,$options);
        self::$idle[$name] = [$key,$session];
        return $session;
    }
}
