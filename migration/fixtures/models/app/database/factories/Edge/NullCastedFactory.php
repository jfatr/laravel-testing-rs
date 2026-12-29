<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

class NullCastedFactory extends Factory
{
    public function definition(): array
    {
        return ['code'=>null];
    }
}
