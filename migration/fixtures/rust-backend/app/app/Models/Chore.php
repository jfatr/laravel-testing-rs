<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;

/** An item without observers that notes each time it is saved. */
class Chore extends Model
{
    use SoftDeletes;

    protected $table = 'items';

    protected $guarded = [];

    public function save(array $options = []): bool
    {
        $this->log = $this->log.'s';

        return parent::save($options);
    }
}
