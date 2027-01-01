<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

// What is empty is the value that its cast gives, and not what the row stores.
class ShapeAsked extends Model
{
    protected $table = 'shapes';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>'encrypted'];

    protected static function booted(): void
    {
        static::creating(function (ShapeAsked $row): void { if (blank($row->label)) { $row->name = 'blank'; } });
    }
}
