<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Database\Connectors\PostgresConnector;

// One instance per new Laravel application. Only the first default connection
// may borrow the previous application's session, never a reconnect, a second
// connection, a different configuration, or an unfinished transaction.
final class ReusedPostgresConnector extends PostgresConnector
{
    private static ?\PDO $idle = null;
    private static ?array $settings = null;
    private bool $connected = false;

    public function createConnection($dsn, array $config, array $options): \PDO
    {
        if (($config['name'] ?? null)!==config('database.default') || $this->connected ||
            ($config['database'] ?? null)!==getenv('DB_DATABASE')) {
            return parent::createConnection($dsn,$config,$options);
        }
        $this->connected = true;
        $key = [$dsn,$config,$options];
        $session = self::$idle;
        self::$idle = null;
        if ($session && self::$settings===$key && !$session->inTransaction()) {
            // Laravel reapplies its isolation, timezone and search path after
            // this method returns. Drop temporary objects, locks and GUCs first.
            $session->exec('DISCARD ALL');
        } else {
            $session = parent::createConnection($dsn,$config,$options);
        }
        self::$settings = $key;
        return self::$idle = $session;
    }
}
