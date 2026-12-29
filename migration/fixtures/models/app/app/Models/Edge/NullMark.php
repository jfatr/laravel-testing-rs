<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class NullMark extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    public function mark(?NullMark $other): void
    {
        $other?->update(['size'=>5]);
    }
}
