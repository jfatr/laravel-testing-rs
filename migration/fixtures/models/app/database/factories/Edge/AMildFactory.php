<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{AMild, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class AMildFactory extends Factory
{
    protected $model = AMild::class;

    protected function word(): string { $word = 'w'; return strtolower($word); }

    public function definition(): array { return ['kind'=>ucwords(config('app.locale').fake()->randomElement(\App\Enums\Tier::cases())->name),'label'=>$this->word(),'born'=>ZPet::query()->where('id', 0)->first()?->id]; }
}
