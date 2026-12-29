<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{AGuest, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class AGuestFactory extends Factory
{
    protected $model = AGuest::class;

    public function definition(): array { return ['kind'=>'k','pet_id'=>1,'second_id'=>1,'shape'=>'s','label'=>'l']; }

    // Another state gives the key too: PHP takes that one, wherever it is. Told, because it may go before.
    public function by(ZPet $pet): static { return $this->for($pet, 'pet'); }

    public function firstly(): static { return $this->state(['pet_id'=>1]); }

    // The key of the state stays.
    public function both(ZPet $pet): static { return $this->state(['pet_id'=>1])->for($pet, 'pet'); }
    public function called(ZPet $pet): static { return $this->firstly()->for($pet, 'pet'); }
}
