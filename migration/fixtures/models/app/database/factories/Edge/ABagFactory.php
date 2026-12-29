<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{ABag, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class ABagFactory extends Factory
{
    protected $model = ABag::class;

    public function definition(): array { return ['kind'=>'bag','label'=>'b']; }

    // It reads what is given, and is the first that asks for the other factory.
    public function packed(): static { return $this->state(fn (array $attributes) => ['slip_id'=>ZPet::factory()->loud(),'kind'=>$attributes['kind'].'!']); }
}
