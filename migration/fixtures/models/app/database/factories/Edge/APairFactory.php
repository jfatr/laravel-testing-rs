<?php
namespace Database\Factories\Edge;

use App\Models\Edge\APair;
use Illuminate\Database\Eloquent\Factories\Factory;

class APairFactory extends Factory
{
    protected $model = APair::class;

    public function definition(): array { return ['kind'=>'k','label'=>'l']; }

    // Not translated either.
    public function copied(): static { return $this->state(['kind'=>'n','label'=>'m'])->state(function (array $attributes) { return ['born'=>$attributes['label']==='m' ? null : null]; }); }

    public function labelled(): static { return $this->state(['label'=>'x']); }

    public function both(): static { return $this->state(['kind'=>'z','label'=>'y']); }

    public function born(): static { return $this->state(['born'=>null]); }

    // Not translated: the cast of the label, which PHP sets after it, writes the kind.
    public function kinded(): static { return $this->state(['kind'=>'z']); }
}
