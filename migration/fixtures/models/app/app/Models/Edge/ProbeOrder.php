<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ProbeOrder extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::saving(function (ProbeOrder $row): void { $row->copy = $row->code; });
    }

    public function setCodeAttribute(string $value): void
    {
        $this->attributes['code'] = strtoupper($value);
    }
}
