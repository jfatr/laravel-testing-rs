<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AHem;
use Illuminate\Database\Eloquent\Factories\Factory;

class AHemFactory extends Factory
{
    protected $model = AHem::class;

    public function definition(): array { return ['kind'=>'euro','label'=>'12']; }

    private function base(): array { return ['kind'=>'euro','label'=>'12']; }

    // Not translated: the label is of the kind that the array gives last, in the place of the first.
    public function spread(): static { return $this->state([...$this->base(),'kind'=>'yen']); }

    // The array that it unpacks gives both, and nothing twice.
    public function edged(): static { return $this->state([...$this->base(),'born'=>null]); }

    public function plainly(): static { return $this->state(['kind'=>'dinar','label'=>'7']); }
}
