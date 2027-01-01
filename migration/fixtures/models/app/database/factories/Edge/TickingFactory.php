<?php
namespace Database\Factories\Edge;

use App\Models\Edge\Ticking;
use App\Models\Tag;
use Illuminate\Database\Eloquent\Factories\Factory;

class TickingFactory extends Factory
{
    protected $model = Ticking::class;

    public function definition(): array { return ['name'=>'tick']; }

    public function tagged(): static
    {
        return $this->afterCreating(function (Ticking $row) { $row->tags()->attach(Tag::query()->create(['name'=>'ticking'])); });
    }
}
