<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ATagged;
use Illuminate\Database\Eloquent\Factories\Factory;

class ATaggedFactory extends Factory
{
    protected $model = ATagged::class;

    public function definition(): array { return ['kind'=>'1','label'=>'x']; }

    // Not translated: the tag that the label asks for is computed from it.
    public function noted(): static { return $this->state(['kind'=>'2']); }
}
