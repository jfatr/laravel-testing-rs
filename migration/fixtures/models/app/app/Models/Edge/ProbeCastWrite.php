<?php
namespace App\Models\Edge;

use App\Models\Listing;
use Illuminate\Database\Eloquent\Model;

class ProbeCastWrite extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (ProbeCastWrite $row): void {
            Listing::query()->where('id', $row->size)->first()?->update(['code'=>'ab-1']);
        });
    }
}
