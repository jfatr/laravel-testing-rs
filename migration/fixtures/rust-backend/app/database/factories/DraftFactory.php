<?php

namespace Database\Factories;

use App\Models\Draft;
use Illuminate\Database\Eloquent\Factories\Factory;

/** @extends Factory<Draft> */
class DraftFactory extends Factory
{
    protected $model = Draft::class;

    public function definition(): array
    {
        return ['name' => 'draft'];
    }
}
