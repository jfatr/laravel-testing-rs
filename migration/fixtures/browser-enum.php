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

    private int $reads=0;

    public function getRouteKey(): int
    {
        return ++$this->reads;
    }

    public function fresh(): self
    {
        return clone $this;
    }

    public function getFirstMedia(string $collection): ?self
    {
        return $collection==='pdf' && !$this->removed ? $this : null;
    }

    public function getPathRelativeToRoot(): string
    {
        return 'record.pdf';
    }

    public function getCustomProperty(string $property): string
    {
        return $property==='digest' ? hash('sha256','%PDF-sample') : '';
    }

    public function trashed(): bool
    {
        return $this->removed;
    }
}

namespace Tests\Pages;

final class PendingJobs
{
    public const DEFAULT_VALUE='Alpha';

    private static int $steps=0;

    public static function tick(): void
    {
        ++self::$steps;
    }

    public static function advance(): void
    {
        ++self::$steps;
    }

    public static function toastSignal(): string
    {
        return self::paused() ? 'reject' : 'success';
    }

    public static function paused(): bool
    {
        return getenv('BROWSER_FIXTURE_PAUSED')==='1';
    }

    public static function inspectQueue(): void
    {
        if (self::paused()) throw new \RuntimeException('private fixture detail');
    }

    public static function steps(): int
    {
        return self::$steps;
    }
}

// This standalone fixture runs without Laravel's filesystem.
namespace Illuminate\Support\Facades;

final class Storage
{
    public static function disk(string $disk): self
    {
        if ($disk!=='preview') throw new \RuntimeException('Unexpected fixture disk');
        return new self();
    }

    public function get(string $path): string
    {
        if ($path!=='record.pdf') throw new \RuntimeException('Unexpected fixture file');
        return '%PDF-sample';
    }
}
