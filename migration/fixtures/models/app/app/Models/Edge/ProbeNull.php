<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ProbeNull extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    public array $options = ['label'=>null];

    protected static function booted(): void
    {
        static::creating(function (ProbeNull $row): void { $row->label = $row->options['label'] ?? 'draft'; });
    }
}
