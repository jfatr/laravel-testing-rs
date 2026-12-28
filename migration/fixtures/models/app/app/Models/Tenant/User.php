<?php
namespace App\Models\Tenant;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

// The tenant's `users`, with columns that the central one does not have.
class User extends Model
{
    use HasFactory;

    protected $connection = 'tenant';
    protected $guarded = [];

    public function projects(): HasMany
    {
        return $this->hasMany(Project::class, 'owner_id');
    }
}
