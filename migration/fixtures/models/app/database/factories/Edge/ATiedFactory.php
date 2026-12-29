<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{ATied, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class ATiedFactory extends Factory
{
    protected $model = ATied::class;

    public function definition(): array { return ['kind'=>'k','pet_id'=>1,'second_id'=>1,'shape'=>'s','label'=>'l']; }

    // Not translated: the label reads the key that for() gives.
    public function by(ZPet $pet): static { return $this->for($pet, 'pet'); }
}
