<?php
namespace Database\Factories\Edge;

use App\Models\Edge\ASum;
use Illuminate\Database\Eloquent\Factories\Factory;

class ASumFactory extends Factory
{
    protected $model = ASum::class;

    public function definition(): array { return ['shape'=>['cents'=>'5','kind'=>'eur'],'pet_id'=>1,'second_id'=>1,'label'=>' five ']; }

    public function dear(): static { return $this->state(['shape'=>['cents'=>'9','kind'=>'usd']]); }

    public function named(): static { return $this->state(['label'=>' nine ']); }
}
