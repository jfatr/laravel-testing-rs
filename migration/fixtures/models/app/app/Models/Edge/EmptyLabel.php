<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

// An empty text and "0" are there, and PHP takes them for nothing.
class EmptyLabel extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::creating(function (EmptyLabel $row): void { if (empty($row->label)) { $row->label = 'given'; } });
    }
}
