<?php
namespace Database\Factories\Billing;

use App\Models\User;
use Illuminate\Database\Eloquent\Factories\Factory;

class InvoiceFactory extends Factory
{
    public function definition(): array
    {
        return ['user_id'=>User::factory()->paid(),'number'=>'B-1','total'=>'12.50'];
    }

    public function settled(): static
    {
        return $this->state(['settled'=>true]);
    }
}
