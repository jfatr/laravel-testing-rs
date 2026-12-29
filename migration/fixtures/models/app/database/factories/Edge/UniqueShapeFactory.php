<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

class UniqueShapeFactory extends Factory
{
    public function definition(): array
    {
        return ['code'=>fake()->unique()->numerify('%###'),'label'=>fake()->unique()->bothify('*?#%')];
    }
}
