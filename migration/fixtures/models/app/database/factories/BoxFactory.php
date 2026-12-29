<?php
namespace Database\Factories;

use App\Domain\Shipping\Parcel;
use Illuminate\Database\Eloquent\Factories\Factory;

class BoxFactory extends Factory
{
    protected $model = Parcel::class;

    public function definition(): array
    {
        return ['weight'=>7,'code'=>'BOX'];
    }
}
