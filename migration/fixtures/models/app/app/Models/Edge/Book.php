<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Factories\Factory;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class Book extends Model
{
    use HasFactory;

    protected static function newFactory(): Factory
    {
        return \Database\Factories\Edge\BookFactory::new();
    }

    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::created(function (Book $book): void {
            Trail::query()->create(['event'=>'book','about'=>'x','order_id'=>$book->id]);
            cache()->put('book', $book->id);
        });
    }
}
