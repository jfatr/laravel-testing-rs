<?php
namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class Booking extends Model
{
    use HasFactory;

    protected $guarded = [];

    // A static method that a factory calls.
    public static function kinds(): array
    {
        return ['room'=>'A room','car'=>'A car'];
    }
}
