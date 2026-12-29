<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ABorn;
use Illuminate\Database\Eloquent\Factories\Factory;

class ABornFactory extends Factory
{
    protected $model = ABorn::class;

    public function definition(): array { return ['kind'=>'k','label'=>'a']; }

    // A `datetime` is no class of the application: its cast reads that column alone.
    public function kinded(): static { return $this->state(['kind'=>'z']); }
}
