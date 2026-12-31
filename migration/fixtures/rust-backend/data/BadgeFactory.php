<?php

namespace Database\Factories;

use App\Models\Badge;
use App\Models\Team;
use Illuminate\Database\Eloquent\Factories\Factory;

class BadgeFactory extends Factory
{
    protected $model = Badge::class;

    public function definition(): array
    {
        return ['team_id' => Team::factory(), 'label' => fake()->word(), 'price' => 1, 'given_at' => now()];
    }

    public function repeated(): static
    {
        return $this->state(fn (array $attributes) => ['first_team_id' => $attributes['team_id']]);
    }

    public function counted(): static
    {
        return $this->state(fn (array $attributes) => ['counted_from' => $attributes['given_at']]);
    }

    // The number and the date as the test wrote them.
    public function dearer(): static
    {
        return $this->state(fn (array $attributes) => ['label' => $attributes['price'].' at '.$attributes['given_at'], 'price' => $attributes['price'] * 3]);
    }
}
