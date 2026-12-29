<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class Coded extends Model
{
    use HasFactory;
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected $casts = ['code'=>\App\Casts\CodeCast::class];
}
