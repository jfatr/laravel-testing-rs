<?php

namespace Database\Factories;

use App\Models\Alias;
use Illuminate\Database\Eloquent\Factories\Factory;

/** @extends Factory<Alias> */
class AliasFactory extends Factory
{
    protected $model = Alias::class;

    public function definition(): array
    {
        return [
            'name' => (string) fake()->name(),
            'email' => (string) fake()->unique()->randomNumber(9, true),
        ];
    }
}
