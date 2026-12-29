<?php

namespace App\Models;

use App\Enums\Plan;
use Illuminate\Database\Eloquent\Concerns\HasUuids;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Workspace extends Model
{
    use HasFactory, HasUuids;

    protected $guarded = [];

    protected $attributes = ['plan' => 'free'];

    protected function casts(): array
    {
        return ['plan' => Plan::class, 'api_token' => 'encrypted', 'trial_ends_at' => 'datetime', 'settings' => 'array'];
    }

    public function projects(): HasMany
    {
        return $this->hasMany(Project::class);
    }
}
