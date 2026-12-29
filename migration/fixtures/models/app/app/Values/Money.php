<?php
namespace App\Values;

final class Money
{
    public function __construct(public readonly int $cents, public readonly string $currency) {}
}
