<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AHeed;

class AHeedFactory extends AMildFactory
{
    protected $model = AHeed::class;

    // Nothing of its parent did more than give a value.
    public function definition(): array { return [...parent::definition(),'kind'=>'own','label'=>'mine','born'=>null]; }
}
