<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ABlank;
use Illuminate\Database\Eloquent\Factories\Factory;

class ABlankFactory extends Factory
{
    protected $model = ABlank::class;

    // The label finds a kind that is null.
    public function definition(): array { return ['kind'=>null,'label'=>'12']; }
}
