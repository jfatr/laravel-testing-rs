<?php

namespace Database\Factories;

use App\Models\Member;
use App\Models\Visit;
use Illuminate\Database\Eloquent\Factories\Factory;

class VisitFactory extends Factory
{
    protected $model = Visit::class;

    public function definition(): array
    {
        return ['id' => fake()->unique()->uuid(), 'user_id' => Member::factory(), 'user_agent' => fake()->word(), 'payload' => '', 'last_activity' => 1];
    }

    public function noted(): static
    {
        return $this->state(fn (array $attributes) => ['payload' => 'with '.$attributes['user_agent']]);
    }

    // Whoever it is of, in another column too.
    public function numbered(): static
    {
        return $this->state(fn (array $attributes) => ['last_activity' => $attributes['user_id']]);
    }

    public function signed(): static
    {
        return $this->state(fn (array $attributes, ?Member $member) => ['payload' => $attributes['user_agent'].' of '.($member->email ?? 'nobody')]);
    }
}
