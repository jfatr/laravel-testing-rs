<?php

namespace Database\Factories;

use Illuminate\Database\Eloquent\Factories\Factory;

class BundleFactory extends Factory
{
    /** It has a value, which ??= leaves as it is. */
    protected static ?string $status = 'ready';

    protected static ?int $score = null;

    public function definition(): array
    {
        $name = 'First';
        $label = $name;
        $name = 'Second';
        $weight = 2.3456;
        $weight = round($weight, 2);

        return ['name' => $name, 'log' => "{$label} {$weight}", 'status' => static::$status ??= 'draft', 'score' => static::$score ??= 7];
    }
}
