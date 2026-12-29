<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ALooked;
use Illuminate\Database\Eloquent\Factories\Factory;

class ALookedFactory extends Factory
{
    protected $model = ALooked::class;

    public function definition(): array { return ['born'=>null,'label'=>'12']; }

    // Not translated: the kind that the label asks for is computed from it.
    public function late(): static { return $this->state(['born'=>null]); }
}
