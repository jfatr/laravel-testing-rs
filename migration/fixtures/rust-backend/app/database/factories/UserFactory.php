<?php

namespace Database\Factories;

use Illuminate\Database\Eloquent\Factories\Factory;

class UserFactory extends Factory
{
    public function definition(): array
    {
        return ['name' => fake()->name(), 'email' => fake()->unique()->safeEmail(), 'password' => 'secret'];
    }

    public function verified(): static
    {
        return $this->state(['email_verified_at' => '2026-01-02 03:04:05']);
    }
}
