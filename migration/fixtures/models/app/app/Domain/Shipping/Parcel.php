<?php
namespace App\Domain\Shipping;

use Database\Factories\BoxFactory;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class Parcel extends Model
{
    use HasFactory;

    protected $guarded = [];

    protected static function newFactory(): BoxFactory
    {
        return BoxFactory::new();
    }
}
