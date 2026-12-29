<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ARenamed;
use Illuminate\Database\Eloquent\Factories\Factory;

class ARenamedFactory extends Factory
{
    protected $model = ARenamed::class;

    public function definition(): array { return ['refresh'=>'home']; }
}
