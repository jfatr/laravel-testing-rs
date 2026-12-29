<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Concerns\HasUuids;
use Illuminate\Database\Eloquent\Model;

class Coin extends Model
{
    use HasUuids;

    public $timestamps = false;
    protected $guarded = [];
    public function uniqueIds(): array
    {
        return ['uid'];
    }
}
