<?php
namespace Database\Factories;

use App\Models\User;
use Illuminate\Database\Eloquent\Factories\Factory;

class MembershipFactory extends Factory
{
    public function definition(): array
    {
        return ['user_id'=>User::factory(),'team'=>'blue','level'=>'member'];
    }
}
