<?php
namespace Database\Factories;

use App\Enums\Tier;
use App\Values\Money;
use Illuminate\Database\Eloquent\Factories\Factory;

class ListingFactory extends Factory
{
    public function definition(): array
    {
        return ['price'=>new Money(1250, 'EUR'),'title'=>'A flat','code'=>'ab-1','shape'=>['width'=>fake()->numberBetween(1, 999999)],'secret'=>['pin'=>1234],'tiers'=>[Tier::Free,Tier::Paid]];
    }

    public function cheap(): static
    {
        return $this->state(['price'=>new Money(100, 'USD'),'title'=>fake()->sentence()]);
    }
}
