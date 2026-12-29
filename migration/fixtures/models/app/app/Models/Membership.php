<?php
namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\Relations\Pivot;

class Membership extends Pivot
{
    use HasFactory;

    public $timestamps = false;
    protected $table = 'memberships';

    public function user(): BelongsTo
    {
        return $this->belongsTo(User::class);
    }
}
