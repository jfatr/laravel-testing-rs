<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Support\Facades\DB;

/** An owner that notes each time it is saved, and whose chores go with it. */
class Keeper extends Model
{
    use HasFactory;

    protected $table = 'owners';

    protected $guarded = [];

    public function chores(): HasMany
    {
        return $this->hasMany(Chore::class, 'owner_id');
    }

    public function save(array $options = []): bool
    {
        $this->log = $this->log.'s';

        return parent::save($options);
    }

    public function delete(): ?bool
    {
        return DB::transaction(function () {
            $this->chores()->forceDelete();

            return parent::delete();
        });
    }
}
