<?php

namespace Database\Factories;

use Carbon\CarbonInterface;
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

    public static function addressOf(string $name, string $domain = 'example.org'): string
    {
        return strtolower($name).'@'.$domain;
    }

    public function verifiedOn(CarbonInterface|string $day): static
    {
        return $this->state(fn () => [
            'email_verified_at' => $day instanceof CarbonInterface ? $day->copy()->endOfDay() : $day.' 08:00:00',
        ]);
    }

    // The password as the test gives it, which the model hashes later.
    public function hinted(): static
    {
        return $this->state(fn (array $attributes) => ['remember_token' => 'like '.$attributes['password']]);
    }
}
