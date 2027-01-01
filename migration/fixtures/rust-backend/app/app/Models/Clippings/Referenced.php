<?php

namespace App\Models\Clippings;

use Illuminate\Database\Eloquent\Concerns\HasUuids;
use Illuminate\Database\Eloquent\Model;

/** The class makes its reference, and the database its key. */
class Referenced extends Model
{
    use HasUuids;

    protected $table = 'clippings';

    /** @return list<string> */
    public function uniqueIds(): array
    {
        return ['reference'];
    }
}
