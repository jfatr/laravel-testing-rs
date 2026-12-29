<?php
namespace App\Models\Edge;

use App\Casts\Marked;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class AMarked extends Model
{
    use HasFactory;

    protected $table = 'pets';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>Marked::class];
}
