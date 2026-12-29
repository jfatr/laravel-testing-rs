<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ProbeCasted extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected $casts = ['code'=>\App\Casts\CodeCast::class];
}
