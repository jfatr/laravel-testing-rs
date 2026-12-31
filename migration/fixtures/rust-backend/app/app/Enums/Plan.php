<?php

namespace App\Enums;

enum Plan: string
{
    case Free = 'free';
    case Team = 'team';

    public function allows(string $ability, int $seats = 1): ?string
    {
        $module = $this->module();

        return $module === null ? null : "{$ability}.{$module}.{$seats}";
    }

    private function module(): ?string
    {
        return match ($this) {
            self::Team => 'members',
            default => null,
        };
    }
}
