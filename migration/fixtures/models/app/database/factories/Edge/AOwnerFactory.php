<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{AOwner, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class AOwnerFactory extends Factory
{
    protected $model = AOwner::class;

    public function definition(): array
    {
        return ['kind'=>'mine','pet_id'=>ZPet::factory()->loud(),'second_id'=>ZPet::factory()->owned(),'shape'=>'round','label'=>fn (array $attributes) => 'o-'.$attributes['kind']];
    }

    // The definition asks for a state of another factory, which asks for this one.
    public function late(): static { return $this->state(['kind'=>'late','shape'=>'square']); }

    // Not translated: the cast of the shape reads the kind.
    public function kinded(): static { return $this->state(['kind'=>'other']); }
    public function shaped(): static { return $this->state(['shape'=>'flat']); }

    public function by(?ZPet $pet = null): static
    {
        $mine = $pet ?? ZPet::factory()->create();
        return $this->state(['pet_id'=>$mine->id]);
    }
}
