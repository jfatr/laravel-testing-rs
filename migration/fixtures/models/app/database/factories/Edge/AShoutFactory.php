<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AShout;
use Illuminate\Database\Eloquent\Factories\Factory;

class AShoutFactory extends Factory
{
    protected $model = AShout::class;

    // The array has the label as it was given, whatever the mutator does with it when it is written.
    public function definition(): array { return ['label'=>'ab','kind'=>fn (array $attributes) => $attributes['label']]; }

    public function echoed(): static { return $this->state(['label'=>'cd','kind'=>'ef'])->state(fn (array $attributes) => ['kind'=>$attributes['label'].$attributes['kind']]); }
}
