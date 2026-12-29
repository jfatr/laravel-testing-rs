<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ATwice;
use Illuminate\Database\Eloquent\Factories\Factory;

class ATwiceFactory extends Factory
{
    protected $model = ATwice::class;

    public function definition(): array { return ['shape'=>['cents'=>'5','kind'=>'yen'],'label'=>'12','pet_id'=>1,'second_id'=>1]; }

    public function near(): static { return $this->state(['pet_id'=>2]); }

    // Not translated: its cast writes the kind, which the one of the label reads.
    public function dear(): static { return $this->state(['shape'=>['cents'=>'9','kind'=>'dinar']]); }
}
