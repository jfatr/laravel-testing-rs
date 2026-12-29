<?php
namespace Database\Factories\Edge;

use App\Models\Edge\APriced;
use Illuminate\Database\Eloquent\Factories\Factory;

class APricedFactory extends Factory
{
    protected $model = APriced::class;

    public function definition(): array { return ['kind'=>'euro','pet_id'=>1,'second_id'=>1,'shape'=>'s']; }

    public function priced(): static { return $this->state(['label'=>'12','kind'=>'yen']); }

    // Not translated: the label of priced() is of the kind that comes last.
    public function dinar(): static { return $this->state(['kind'=>'dinar']); }
}
