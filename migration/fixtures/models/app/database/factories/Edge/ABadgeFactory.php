<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ABadge;
use Illuminate\Database\Eloquent\Factories\Factory;

class ABadgeFactory extends Factory
{
    protected $model = ABadge::class;

    public function definition(): array { return ['kind'=>'free','label'=>'a']; }

    public function slipped(): static { return $this->state(['slip_id'=>4]); }

    // Not translated: the cast of the label reads the kind.
    public function paid(): static { return $this->state(['kind'=>'paid']); }
}
