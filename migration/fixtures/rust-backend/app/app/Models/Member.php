<?php

namespace App\Models;

use App\Enums\Plan;
use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use LogicException;

// The accounts again, with what a model does in its own way.
class Member extends Model
{
    use HasFactory;

    protected $table = 'users';

    protected $guarded = [];

    protected $casts = ['remember_token' => Plan::class];

    // Over a column of the table: what PHP reads isn't what the column has.
    protected function name(): Attribute
    {
        return Attribute::make(get: fn (?string $value): string => trim($value.' '.($this->email === null ? '' : "<{$this->email}>")));
    }

    protected function password(): Attribute
    {
        return Attribute::make(get: fn (): Plan => Plan::Free);
    }

    public function visits(): HasMany
    {
        return $this->hasMany(Visit::class, 'user_id');
    }

    /** Those that the scope of the visits hides too. */
    public function everyVisit(): HasMany
    {
        return $this->hasMany(RecentVisit::class, 'user_id')->withoutGlobalScope('recent');
    }

    public function save(array $options = []): bool
    {
        if ($this->exists && $this->isDirty('email')) {
            throw new LogicException('An address stays as it is.');
        }

        return parent::save($options);
    }
}
