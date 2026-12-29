<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{AKin, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class AKinFactory extends Factory
{
    protected $model = AKin::class;

    public function definition(): array { return ['kind'=>'k','label'=>ZPet::factory()->create()->label]; }
}
