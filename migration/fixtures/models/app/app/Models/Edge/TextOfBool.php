<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class TextOfBool extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['active'=>'boolean'];

    protected static function booted(): void
    {
        static::creating(function (TextOfBool $row): void { $row->label = sprintf('%s', $row->active); });
    }
}
