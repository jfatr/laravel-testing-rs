<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Support\Facades\Crypt;

/** A visit with a column that nobody reads without the key. */
class Vault extends Visit
{
    protected function userAgent(): Attribute
    {
        return Attribute::make(
            get: fn (?string $value): mixed => $value ? Crypt::decrypt($value) : null,
            set: fn (mixed $value): ?string => $value ? Crypt::encrypt($value) : null,
        );
    }
}
