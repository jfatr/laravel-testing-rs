<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;

/** A stamp whose writes are in a transaction, which changes nothing of a row. */
class Seal extends Model
{
    protected $table = 'stamps';

    protected $guarded = [];

    public function save(array $options = []): bool
    {
        return $this->getConnection()->transaction(fn () => parent::save($options));
    }
}
