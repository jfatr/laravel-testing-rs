<?php
namespace Database\Factories\Edge;

use App\Models\Edge\AMarked;
use Illuminate\Database\Eloquent\Factories\Factory;

class AMarkedFactory extends Factory
{
    protected $model = AMarked::class;

    public function definition(): array { return ['kind'=>'euro','label'=>'12']; }

    public function slipped(): static { return $this->state(['slip_id'=>4]); }

    public function yen(): static { return $this->state(['kind'=>'yen']); }
}
