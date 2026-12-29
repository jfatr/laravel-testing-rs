<?php
namespace App\Models\Edge;

use App\Casts\ChildCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class AChild extends Model
{
    use HasFactory;

    protected $table = 'pets';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>ChildCast::class];
}
