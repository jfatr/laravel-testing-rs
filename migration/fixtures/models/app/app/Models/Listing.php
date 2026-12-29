<?php
namespace App\Models;

use App\Casts\{CodeCast, MoneyCast, ShapeCast};
use App\Concerns\Translates;
use App\Enums\Tier;
use Illuminate\Database\Eloquent\Casts\AsEnumCollection;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class Listing extends Model
{
    use HasFactory, Translates;

    public array $translatable = ['title'];
    protected $guarded = [];

    protected function casts(): array
    {
        return ['price'=>MoneyCast::class,'shape'=>ShapeCast::class,'code'=>CodeCast::class,'title'=>'array','secret'=>'encrypted:array','tiers'=>AsEnumCollection::of(Tier::class)];
    }
}
