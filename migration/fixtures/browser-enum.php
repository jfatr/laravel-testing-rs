<?php
namespace App\Enums;

enum PanelStatus: string
{
    case Draft = 'draft';
    case Issued = 'issued';
    case Unknown = 'unknown';
}

final class PanelRecord
{
    public function __construct(private bool $removed) {}

    public function trashed(): bool
    {
        return $this->removed;
    }
}

namespace Tests\Pages;

final class PendingJobs
{
    private static int $steps=0;

    public static function advance(): void
    {
        ++self::$steps;
    }

    public static function steps(): int
    {
        return self::$steps;
    }
}
