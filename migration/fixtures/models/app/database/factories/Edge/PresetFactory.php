<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

class PresetFactory extends Factory
{
    // It has one, which ??= leaves as it is.
    protected static ?string $label = 'ready';
    protected static ?string $code = null;

    public function definition(): array
    {
        return ['label'=>static::$label ??= 'draft','code'=>static::$code ??= 'abc'];
    }
}
