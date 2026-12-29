<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

// It is on the connection of the tenant, and so is what it relates to, which names none.
class Site extends Model
{
    protected $connection = 'tenant';
    protected $guarded = [];
    public $timestamps = false;

    public function plots(): HasMany
    {
        return $this->hasMany(Plot::class);
    }

    public function close(): void
    {
        $this->plots()->where('name', 'one')->update(['name'=>'closed']);
        $this->plots()->create(['name'=>'last']);
    }
}
