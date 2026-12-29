<?php
namespace App\Models;

use App\Enums\Tier;
use App\Models\Billing\Invoice as Bill;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\Relations\MorphMany;
use Illuminate\Foundation\Auth\User as Authenticatable;
use Laravel\Sanctum\HasApiTokens;

class User extends Authenticatable
{
    use HasApiTokens, HasFactory;

    protected $guarded = [];
    protected $hidden = ['password'];
    protected $attributes = ['tier'=>'free'];

    protected function casts(): array
    {
        return ['tier'=>Tier::class,'settings'=>'array','password'=>'hashed','active'=>'boolean'];
    }

    public function bills(): HasMany
    {
        return $this->hasMany(Bill::class);
    }

    public function invoices(): HasMany
    {
        return $this->hasMany(Invoice::class);
    }

    public function comments(): MorphMany
    {
        return $this->morphMany(Comment::class, 'commentable');
    }

    public function reactions(): MorphMany
    {
        return $this->morphMany(Reaction::class, 'subject');
    }
}
