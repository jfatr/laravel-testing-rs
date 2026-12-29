<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{ABare, ASeam};
use Illuminate\Database\Eloquent\Factories\Factory;

class ASeamFactory extends Factory
{
    protected $model = ASeam::class;

    public function definition(): array { return []; }

    // The label is set first: its kind is not there yet.
    public function both(): static { return $this->state(['label'=>'12','kind'=>'yen']); }

    // Another state that gives both in the same order.
    public function dinar(): static { return $this->state(['label'=>'5','kind'=>'dinar']); }

    // What it gives to another row is not of this one.
    public function beside(): static { return $this->afterCreating(function (): void { ABare::factory()->create(['kind'=>'yen']); }); }
}
