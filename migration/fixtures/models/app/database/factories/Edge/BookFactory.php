<?php
namespace Database\Factories\Edge;

use App\Models\Edge\Book;
use Illuminate\Database\Eloquent\Factories\Factory;

class BookFactory extends Factory
{
    protected $model = Book::class;

    public function definition(): array
    {
        return ['title'=>'A book'];
    }
}
