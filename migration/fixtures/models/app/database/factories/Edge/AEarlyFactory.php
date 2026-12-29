<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AEarly;
use Illuminate\Database\Eloquent\Factories\Factory;

class AEarlyFactory extends Factory
{
    protected $model = AEarly::class;

    public function definition(): array { return ['label'=>'12','kind'=>'euro']; }

    // PHP sets the label first, wherever the state gives it.
    public function both(): static { return $this->state(['kind'=>'yen','label'=>'7']); }

    // Not translated: the array has the label as it was given, and the row as its cast stored it.
    public function echoed(): static { return $this->state(fn ($attributes) => ['kind'=>$attributes['label']]); }

    public function yen(): static { return $this->state(['kind'=>'yen']); }
}
