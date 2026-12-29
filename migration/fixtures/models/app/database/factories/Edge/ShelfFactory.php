<?php
namespace Database\Factories\Edge;

use App\Models\Edge\Book;
use App\Models\Edge\Shelf;
use Illuminate\Database\Eloquent\Factories\Factory;

class ShelfFactory extends Factory
{
    protected $model = Shelf::class;

    public function definition(): array
    {
        return ['title'=>'A shelf'];
    }

    public function configure(): static
    {
        return $this->afterCreating(function (Shelf $shelf) {
            if ($shelf->books()->doesntExist()) {
                $shelf->books()->save(Book::factory()->make());
            }
        });
    }
}
