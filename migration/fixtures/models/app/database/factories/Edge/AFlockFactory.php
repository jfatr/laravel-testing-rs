<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AFlock;

class AFlockFactory extends AFoldFactory
{
    protected $model = AFlock::class;

    // Not translated: map() runs its closure, and PHP creates two pets.
    public function definition(): array { return [...parent::definition(),'kind'=>'own','label'=>'mine']; }

}
