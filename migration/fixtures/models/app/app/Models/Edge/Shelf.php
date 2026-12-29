<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\Factory;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Shelf extends Model
{
    use HasFactory;

    protected static function newFactory(): Factory
    {
        return \Database\Factories\Edge\ShelfFactory::new();
    }

    public $timestamps = false;
    protected $guarded = [];
    protected $table = 'shelves';

    public function books(): HasMany
    {
        return $this->hasMany(Book::class);
    }
}
