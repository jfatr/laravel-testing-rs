<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{AHost, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class AHostFactory extends Factory
{
    protected $model = AHost::class;

    // The shape follows the pet, whoever gives it.
    public function definition(): array { return ['kind'=>'k','pet_id'=>ZPet::factory(),'second_id'=>1,'shape'=>fn (array $attributes) => ZPet::find($attributes['pet_id'])->label,'label'=>'l']; }

    public function by(ZPet $pet): static { return $this->for($pet, 'pet')->state(fn (array $attributes) => ['second_id'=>$attributes['pet_id']]); }

    // PHP gives the key of for() before every state.
    public function late(ZPet $pet): static { return $this->state(fn (array $attributes) => ['second_id'=>$attributes['pet_id']])->for($pet, 'pet'); }

    // The last for() wins, also after a state that has one.
    public function moved(ZPet $one, ZPet $two): static { return $this->plainly($one)->for($two, 'pet'); }
    // Not translated: that state reads the key too, and PHP gives it the last one.
    public function turned(ZPet $one, ZPet $two): static { return $this->by($one)->for($two, 'pet'); }

    // The parent is a local of the state.
    public function owned(): static { $pet = ZPet::factory()->create(['label'=>'its own']); return $this->for($pet, 'pet'); }
    public function kept(): static { $pet = ZPet::factory()->create(['label'=>'its own']); return $this->state(['pet_id'=>1])->for($pet, 'pet'); }

    // A random local goes in the only state([...]) that PHP has.
    public function worded(ZPet $pet): static { $word = fake()->word(); return $this->for($pet, 'pet')->state(['label'=>$word]); }

    public function plainly(ZPet $pet): static { return $this->for($pet, 'pet'); }

    public function seconded(): static { return $this->state(fn (array $attributes) => ['second_id'=>$attributes['pet_id']]); }
}
