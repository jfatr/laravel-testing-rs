<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Safe extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::deleting(function (Safe $safe) {
            if ($safe->locked === 1) return false;
        });
    }
}
