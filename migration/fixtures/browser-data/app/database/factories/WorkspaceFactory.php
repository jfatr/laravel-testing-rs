<?php

namespace Database\Factories;

use App\Enums\Plan;
use Illuminate\Database\Eloquent\Factories\Factory;

class WorkspaceFactory extends Factory
{
    public function definition(): array
    {
        return [
            'name' => fake()->company(),
            'api_token' => 'token-of-the-factory',
            'trial_ends_at' => '2026-07-15 09:30:00',
            'settings' => ['locale' => 'es', 'week' => [1, 5]],
        ];
    }

    public function pro(): static
    {
        return $this->state(['plan' => Plan::Pro, 'trial_ends_at' => null]);
    }
}
