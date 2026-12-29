<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

abstract class ProbeBaseFactory extends Factory
{
    public function definition(): array
    {
        return ['label'=>'draft','size'=>10];
    }
}
