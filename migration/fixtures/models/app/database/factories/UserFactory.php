<?php
namespace Database\Factories;

use App\Enums\Tier;
use Illuminate\Database\Eloquent\Factories\Factory;

class UserFactory extends Factory
{
    public function definition(): array
    {
        return ['name'=>fake()->name(),'email'=>fake()->unique()->safeEmail(),'password'=>'secret','settings'=>['theme'=>'dark']];
    }

    public function paid(): static
    {
        return $this->state(['tier'=>Tier::Paid]);
    }
}
