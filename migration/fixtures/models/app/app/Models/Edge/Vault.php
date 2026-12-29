<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;

// One that is locked is neither deleted nor restored.
class Vault extends Model
{
    use SoftDeletes;

    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::deleting(function (Vault $vault) {
            if ($vault->locked === 1) return false;
        });
        static::restoring(function (Vault $vault) {
            if ($vault->locked === 1) return false;
        });
    }
}
