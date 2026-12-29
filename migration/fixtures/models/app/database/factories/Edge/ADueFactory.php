<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ADue;
use Illuminate\Database\Eloquent\Factories\Factory;

class ADueFactory extends Factory
{
    protected $model = ADue::class;

    public function definition(): array { return ['born'=>null,'label'=>'12']; }

    // Not translated: the label is of the kind that the cast of born wrote before.
    public function relabelled(): static { return $this->state(['label'=>'8']); }

    // Not translated: PHP sets this kind after the label, which finds the other one.
    public function paired(): static { return $this->state(['label'=>'8','kind'=>'euro']); }

    public function kinded(): static { return $this->state(['kind'=>'euro']); }
}
