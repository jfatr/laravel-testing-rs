<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class NullCasted extends Model
{
    use HasFactory;
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected $casts = ['code'=>\App\Casts\NullCast::class];
}
