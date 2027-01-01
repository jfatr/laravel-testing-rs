<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;

/** A stamp whose class counts how many times one was saved. */
class Keepsake extends Model
{
    public static array $saved = [];

    protected $table = 'stamps';

    protected $guarded = [];

    public function save(array $options = []): bool
    {
        self::$saved[spl_object_id($this)] = true;

        return parent::save($options);
    }
}
