<?php

namespace App\Support;

class Teller
{
    public const DESK = 'front';

    protected string $kind = 'clerk';

    private string $secret;

    public function __construct(protected string $name, protected int $shift = 1, ?string $secret = null)
    {
        $this->secret = $secret ?? 'none';
    }

    public function name(): string
    {
        return $this->name;
    }
}
