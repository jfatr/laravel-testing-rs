<?php

namespace Database\Factories;

use App\Models\Project;
use Illuminate\Database\Eloquent\Factories\Factory;

class TaskFactory extends Factory
{
    public function definition(): array
    {
        return [
            'project_id' => Project::factory(),
            'title' => fake()->sentence(3),
            'estimate' => '1.50',
            'due_at' => '2026-01-15 18:45:00',
        ];
    }

    public function done(): static
    {
        return $this->state(['done' => true]);
    }
}
