<?php
namespace Database\Factories;

use App\Models\User;
use Illuminate\Database\Eloquent\Factories\Factory;

// What the factories of what is sold have in common.
abstract class SaleFactory extends Factory
{
    public function definition(): array
    {
        return ['user_id'=>User::query()->value('id') ?? User::factory(),'price'=>10.25,'quantity'=>1,'color'=>fake()->hexColor()];
    }

    public function by(User|int $user): static
    {
        return $this->state(['user_id'=>$user instanceof User ? $user->id : $user]);
    }
}
