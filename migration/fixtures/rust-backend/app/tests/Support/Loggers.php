<?php

namespace Tests\Support;

use Monolog\Attribute\AsMonologProcessor;
use Monolog\Attribute\WithMonologChannel;

/** Objects of a package that have only what their constructor takes. */
final class Loggers
{
    /** @return array{WithMonologChannel, AsMonologProcessor} */
    public static function of(string $channel): array
    {
        return [new WithMonologChannel($channel), new AsMonologProcessor($channel, priority: 5)];
    }
}
