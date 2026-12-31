<?php

namespace Database\Factories;

use App\Models\User;
use Carbon\CarbonInterface;
use Illuminate\Database\Eloquent\Factories\Factory;
use Illuminate\Support\Facades\Hash;

class UserFactory extends Factory
{
    protected static ?string $password = null;

    // Rust has no form for this: PHP completes each row before Rust inserts it.
    public function configure(): static
    {
        return $this->afterMaking(function (User $user): void {
            $user->remember_token ??= app('encrypter')->getKey() === '' ? 'none' : 'completed';
        });
    }

    public function definition(): array
    {
        return ['name' => fake()->name(), 'email' => fake()->unique()->safeEmail(), 'password' => static::$password ??= Hash::make('secret')];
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
        return $this->state(fn (array $attributes) => ['code' => $attributes['password']]);
    }

    // PHP says what it gives, and Rust makes the row.
    public function verifiedOn(CarbonInterface|string $day): static
    {
        return $this->state(fn (): array => ['email_verified_at' => $day instanceof CarbonInterface ? $day->copy()->startOfDay() : $day]);
    }

    // The rows of this one are PHP's.
    public function welcomed(): static
    {
        return $this->afterCreating(fn (User $user) => cache()->put("welcomed-{$user->id}", true));
    }
}
