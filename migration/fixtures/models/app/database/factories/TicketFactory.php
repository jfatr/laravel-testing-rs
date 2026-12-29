<?php
namespace Database\Factories;

use App\Enums\Tier;
use Illuminate\Database\Eloquent\Factories\Factory;

class TicketFactory extends Factory
{
    public function definition(): array
    {
        return ['title'=>' A Broken Lamp ','code'=>'x-9','tier'=>Tier::Paid,'hits'=>1];
    }
}
