<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ShoutConstant extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (ShoutConstant $row): void { Shout::query()->create(['name'=>'constant','code'=>'abc']); });
    }
}
