<?php

namespace Database\Factories;

use Illuminate\Database\Eloquent\Factories\Factory;

class UserFactory extends Factory
{
    use ReusesAddress;

    public function definition(): array
    {
        return ['name' => fake()->name(), 'email' => fake()->unique()->safeEmail(), 'password' => 'secret'];
    }

    public function verified(): static
    {
        return $this->state(['email_verified_at' => '2026-01-02 03:04:05']);
    }

    public function titled(): static
    {
        return $this->state(fn (array $attributes) => ['name' => 'Dr. '.$attributes['name']]);
    }

    // The password as the test gives it, which the model hashes later.
    public function hinted(): static
    {
        return $this->state(fn (array $attributes) => ['remember_token' => 'like '.$attributes['password']]);
    }
}
