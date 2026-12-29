<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{AFold, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class AFoldFactory extends Factory
{
    protected $model = AFold::class;

    public function definition(): array { return ['kind'=>fake()->randomElement(\App\Enums\Tier::cases())->name,'label'=>collect([1, 2])->map(fn () => ZPet::factory()->create()->label)->join(' ')]; }
}
