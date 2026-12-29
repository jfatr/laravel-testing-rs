<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class Page extends Model
{
    protected $guarded = [];
    protected $touches = ['basket'];

    public function basket(): BelongsTo
    {
        return $this->belongsTo(Basket::class);
    }
}
