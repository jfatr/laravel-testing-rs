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

    public function called(string $greeting): string
    {
        return "{$greeting}, {$this->name}";
    }

    /** @return list<self> */
    public static function withModule(): array
    {
        return array_values(array_filter(self::cases(), fn (self $plan): bool => $plan->module() !== null));
    }

    private function module(): ?string
    {
        return match ($this) {
            self::Team => 'members',
            default => null,
        };
    }
}
