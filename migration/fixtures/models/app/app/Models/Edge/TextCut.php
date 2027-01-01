<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

// PHP's functions of a text: places out of it, numbers that it begins with and numbers written in it.
class TextCut extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::creating(function (TextCut $row): void {
            $row->price_text = sprintf('INV-%d/%s/%05d%%', $row->size, $row->name, $row->size, 'left');
            $row->label = substr($row->name, 0, 50);
            $row->code = substr($row->name, 1, 2).'|'.substr($row->name, -2).'|'.substr($row->name, 99).'|'.substr($row->name, 0, -1);
            $row->size = (int) str_replace('INV-', '', $row->copy);
        });
    }
}
