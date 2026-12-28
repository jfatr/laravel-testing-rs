<?php
namespace Database\Factories\Tenant;

use App\Models\Tenant\User;
use Illuminate\Database\Eloquent\Factories\Factory;

class ProjectFactory extends Factory
{
    public function definition(): array
    {
        return ['owner_id'=>User::factory(),'title'=>'A project'];
    }

    public function named(string $title): static
    {
        return $this->state(['title'=>$title]);
    }
}
