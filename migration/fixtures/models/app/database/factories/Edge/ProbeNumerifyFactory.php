<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

class ProbeNumerifyFactory extends Factory
{
    public function definition(): array
    {
        return ['code'=>fake()->numerify('%##')];
    }
}
