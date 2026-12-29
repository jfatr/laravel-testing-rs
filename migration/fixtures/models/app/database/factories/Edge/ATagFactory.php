<?php
namespace Database\Factories\Edge;

use App\Enums\Tier;
use App\Models\Edge\ATag;
use Illuminate\Database\Eloquent\Factories\Factory;

class ATagFactory extends Factory
{
    protected $model = ATag::class;

    public function definition(): array { return ['kind'=>Tier::Free,'label'=>'a']; }

    public function slipped(): static { return $this->state(['slip_id'=>4]); }

    // Not translated: the cast of the label reads the kind.
    public function paid(): static { return $this->state(['kind'=>Tier::Paid]); }
}
