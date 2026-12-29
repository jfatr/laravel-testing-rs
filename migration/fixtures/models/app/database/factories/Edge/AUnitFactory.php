<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AUnit;
use Illuminate\Database\Eloquent\Factories\Factory;

class AUnitFactory extends Factory
{
    protected $model = AUnit::class;

    public function definition(): array { return ['kind'=>'euro','label'=>'12']; }

    public function slipped(): static { return $this->state(['slip_id'=>4]); }

    // Not translated: the cast of the label reads the kind.
    public function yen(): static { return $this->state(['kind'=>'yen']); }
}
