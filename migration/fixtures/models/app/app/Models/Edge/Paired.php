<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Paired extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected $casts = ['code'=>\App\Casts\PairCast::class];

    public function setCopyAttribute(?string $value): void
    {
        $this->attributes['copy'] = strtoupper((string)$value);
    }
}
