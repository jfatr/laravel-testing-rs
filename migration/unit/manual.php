<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Database\Eloquent\Model;

// Handwritten tests share the Unit transport but have a fixed operation table.
// A session owns one transaction on each selected model connection.
final class ManualFactories
{
    private static array $connections = [];

    public static function create(string $class): array
    {
        if (!app()->environment('testing') || !is_subclass_of($class,Model::class) ||
            !method_exists($class,'factory')) {
            throw new \LogicException('Expected an Eloquent factory in a testing application');
        }
        $connection = (new $class)->getConnection();
        $id = spl_object_id($connection);
        if (!isset(self::$connections[$id])) {
            $level = $connection->transactionLevel();
            $connection->beginTransaction();
            self::$connections[$id] = [$connection,$level];
        }
        $model = $class::factory()->create();
        if (!$model instanceof $class || $model->getConnection() !== $connection || $model->getKey()===null) {
            throw new \LogicException('Expected a saved factory model on its original connection');
        }
        return [(string)$model->getKey(),$model->exists &&
            $model->newModelQuery()->whereKey($model->getKey())->exists()];
    }

    public static function rollback(): void
    {
        $connections = self::$connections;
        self::$connections = [];
        $failure = null;
        foreach (array_reverse($connections) as [$connection,$level]) {
            try {
                if ($connection->transactionLevel()<=$level) throw new \LogicException('Factory committed the test transaction');
                $connection->rollBack($level);
            } catch (\Throwable $error) {
                $failure ??= $error;
            }
        }
        if ($failure) throw $failure;
    }
}

function invokeService(int $id,#[\SensitiveParameter] array $args): mixed
{
    return match ($id) {
        0 => ManualFactories::create(...$args),
        default => throw new \LogicException('Unknown factory operation'),
    };
}

require __DIR__.'/adapter.php';
