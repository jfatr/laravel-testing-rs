<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

// A key whose value is null is there.
class ConfiguredFactory extends Factory
{
    public function definition(): array
    {
        return ['label'=>config('shop.label', 'fallback'),'code'=>config('shop.none', 'fallback'),'name'=>config('shop.name', 'fallback')];
    }
}
