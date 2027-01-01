<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;

/** A stamp whose writes are in a transaction that does more. */
class Postmark extends Model
{
    protected $table = 'stamps';

    protected $guarded = [];

    public function save(array $options = []): bool
    {
        return $this->getConnection()->transaction(function () use ($options) {
            $this->color = 'black';

            return parent::save($options);
        });
    }

    public function delete(): ?bool
    {
        return $this->getConnection()->transaction(function () {
            Stamp::query()->where('name', $this->name)->delete();

            return parent::delete();
        });
    }
}
