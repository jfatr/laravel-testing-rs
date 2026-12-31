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
        return ['id' => fake()->unique()->uuid(), 'user_id' => Member::factory(), 'payload' => '', 'last_activity' => 1];
    }
}
