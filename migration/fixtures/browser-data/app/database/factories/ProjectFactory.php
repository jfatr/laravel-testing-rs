<?php

namespace Database\Factories;

use App\Enums\Status;
use App\Models\User;
use App\Models\Workspace;
use Illuminate\Database\Eloquent\Factories\Factory;

class ProjectFactory extends Factory
{
    public function definition(): array
    {
        return [
            'workspace_id' => Workspace::factory(),
            'owner_id' => User::factory(),
            'name' => fake()->words(2, true),
            'starts_on' => '2026-03-29',
        ];
    }

    public function active(): static
    {
        return $this->state(['status' => Status::Active]);
    }

    public function named(string $name): static
    {
        return $this->state(['name' => $name]);
    }
}
