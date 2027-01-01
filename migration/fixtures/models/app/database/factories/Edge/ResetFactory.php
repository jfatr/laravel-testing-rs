<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

class ResetFactory extends Factory
{
    protected static ?string $label = null;

    // Not translated: another method sets the property.
    public function definition(): array
    {
        return ['label'=>static::$label ??= 'draft','code'=>'abc'];
    }

    public function renamed(): static { self::$label = 'ready'; return $this; }
}
