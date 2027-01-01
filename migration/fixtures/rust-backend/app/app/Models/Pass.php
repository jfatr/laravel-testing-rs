<?php

namespace App\Models;

use App\Enums\Plan;
use Illuminate\Database\Eloquent\Casts\AsEnumCollection;
use Illuminate\Database\Eloquent\Model;

/** A session that keeps several cases of an enum in one column. */
class Pass extends Model
{
    public $incrementing = false;

    public $timestamps = false;

    protected $table = 'sessions';

    protected $keyType = 'string';

    protected $guarded = [];

    protected function casts(): array
    {
        return ['payload' => AsEnumCollection::of(Plan::class)];
    }
}
