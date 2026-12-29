<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AEcho;
use Illuminate\Database\Eloquent\Factories\Factory;

class AEchoFactory extends Factory
{
    protected $model = AEcho::class;

    // Not translated: the closure has the label as it is here, and the row as its cast stored it.
    public function definition(): array { return ['label'=>'12','kind'=>fn (array $attributes) => $attributes['label']]; }
}
