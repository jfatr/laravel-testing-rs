<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{APaired, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class APairedFactory extends Factory
{
    protected $model = APaired::class;

    // The second pet is the first one, until a for() gives it.
    public function definition(): array { return ['kind'=>'k','pet_id'=>ZPet::factory(),'second_id'=>fn (array $attributes) => $attributes['pet_id'],'shape'=>'s','label'=>'l']; }

    public function by(ZPet $pet): static { return $this->for($pet, 'pet'); }

    public function both(ZPet $one, ZPet $two): static { return $this->by($one)->for($two, 'second'); }
}
