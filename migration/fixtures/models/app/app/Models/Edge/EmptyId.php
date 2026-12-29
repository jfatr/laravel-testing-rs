<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Concerns\HasUuids;
use Illuminate\Database\Eloquent\Model;

class EmptyId extends Model
{
    use HasUuids;
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    public $incrementing = true;

    public function uniqueIds(): array
    {
        return ['uid'];
    }
}
