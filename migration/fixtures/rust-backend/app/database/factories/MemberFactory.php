<?php

namespace Database\Factories;

use App\Models\Member;
use Illuminate\Database\Eloquent\Factories\Factory;

class MemberFactory extends Factory
{
    private const array TITLES = ['Ms', 'Mx'];

    protected $model = Member::class;

    public function configure(): static
    {
        return $this->state(['remember_token' => 'team']);
    }

    public function definition(): array
    {
        return ['name' => 'Ada', 'email' => fake()->unique()->safeEmail(), 'password' => 'secret-'.self::TITLES[array_rand(self::TITLES)]];
    }
}
