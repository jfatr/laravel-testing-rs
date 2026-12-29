<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{ALodger, ARenamed};
use Illuminate\Database\Eloquent\Factories\Factory;

class ALodgerFactory extends Factory
{
    protected $model = ALodger::class;

    // The owner key is a column that Rust calls another way.
    public function definition(): array { return ['kind'=>'k','pet_id'=>1,'second_id'=>1,'shape'=>'home','label'=>fn (array $attributes) => 'in '.$attributes['shape']]; }

    public function by(ARenamed $home): static { return $this->for($home, 'home'); }
}
