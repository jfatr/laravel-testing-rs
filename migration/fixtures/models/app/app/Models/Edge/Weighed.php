<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphTo;

// Its subject goes by a column that is no key.
class Weighed extends Model
{
    protected $table = 'reactions';
    protected $guarded = [];

    protected static function booted(): void
    {
        static::creating(function (Weighed $row): void { if ($row->subject === null) { $row->kind = 'alone'; } });
    }

    public function subject(): MorphTo
    {
        return $this->morphTo(__FUNCTION__, 'subject_type', 'subject_id', 'weight');
    }
}
