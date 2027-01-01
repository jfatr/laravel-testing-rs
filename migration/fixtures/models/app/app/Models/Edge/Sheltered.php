<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

// PHP gives a basket where there is none, and the query of the relation does not.
class Sheltered extends Model
{
    protected $table = 'eggs';
    protected $guarded = [];
    public $timestamps = false;

    public function basket(): BelongsTo
    {
        return $this->belongsTo(Basket::class)->withDefault(['name'=>'none']);
    }

    public function shelter(): ?string
    {
        return $this->basket->name;
    }

    public function real(): bool
    {
        return $this->basket()->exists();
    }
}
