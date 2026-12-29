<?php
namespace Database\Factories\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;

class ProbeUniqidFactory extends Factory
{
    public function definition(): array
    {
        return ['name'=>uniqid()];
    }
}
