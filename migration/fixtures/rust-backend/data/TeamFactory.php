<?php

namespace Database\Factories;

use App\Models\Team;
use App\Models\User;
use Illuminate\Database\Eloquent\Factories\Factory;

class TeamFactory extends Factory
{
    public function definition(): array
    {
        // PHP and Rust don't know what the other made, and there are few words.
        return ['name' => fake()->unique()->numerify('Team ########')];
    }

    // It makes a row before it says what the rows of the team are.
    public function founded(): static
    {
        $founder = User::factory()->create();

        return $this->afterCreating(fn (Team $team) => $founder->forceFill(['team_id' => $team->id])->save());
    }
}
