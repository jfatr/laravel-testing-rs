<?php
namespace Database\Factories;

use App\Models\Booking;

class BookingFactory extends SaleFactory
{
    public function definition(): array
    {
        $kinds = array_keys(Booking::kinds());
        return [...parent::definition(),'quantity'=>2,'total'=>fn (array $attributes) => round($attributes['price'] * $attributes['quantity'], 2),'kind'=>$kinds[1],'code'=>fake()->unique()->bothify('BK-??###'),'day'=>fake()->date()];
    }

    // It reads what the definition, or the state before it, gave.
    public function enlarged(int $many): static
    {
        return $this->state(function (array $attributes) use ($many): array {
            $quantity = $attributes['quantity'] * $many;
            return ['quantity'=>$quantity,'total'=>round($attributes['price'] * $quantity, 2)];
        });
    }

    public function special(): static
    {
        return $this->state(fn (array $attributes) => ['kind'=>'special '.$attributes['kind'],'price'=>$attributes['price'] / 3]);
    }
}
