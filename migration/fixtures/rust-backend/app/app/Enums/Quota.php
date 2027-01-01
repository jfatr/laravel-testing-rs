<?php

namespace App\Enums;

/** What its cases say depends on the application at that moment. */
enum Quota: string
{
    case Small = 'small';
    case Large = 'large';

    public function label(): string
    {
        return __("quota.{$this->value}");
    }

    public function limit(): int
    {
        return $this === self::Small ? 1 : config('quota.large', 5);
    }

    public function renews(): string
    {
        return now()->addDay()->toDateString();
    }
}
