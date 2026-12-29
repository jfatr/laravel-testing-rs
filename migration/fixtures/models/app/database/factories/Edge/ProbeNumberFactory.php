<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

class ProbeNumberFactory extends Factory
{
    public function definition(): array
    {
        return ['price_text'=>number_format(1234.5 * fake()->numberBetween(1, 1), 2)];
    }
}
