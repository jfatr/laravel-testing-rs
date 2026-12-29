<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AHeir;

class AHeirFactory extends AKinFactory
{
    protected $model = AHeir::class;

    // Not translated: PHP creates the pet of its parent all the same.
    public function definition(): array { return [...parent::definition(),'label'=>'own']; }
}
