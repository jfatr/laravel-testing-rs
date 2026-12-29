<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;

// Its deleted_at is a text, which SQLite allows.
class Paper extends Model
{
    use SoftDeletes;

    public $timestamps = false;
    protected $guarded = [];
}
