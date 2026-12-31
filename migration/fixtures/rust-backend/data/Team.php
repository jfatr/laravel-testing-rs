<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\Relations\HasManyThrough;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Support\Facades\DB;

class Team extends Model
{
    use HasFactory;

    /** How many rows the model has begun, in this process. */
    public static int $begun = 0;

    /** How many rows the queries wrote since the application began to watch them. */
    public static int $written = 0;

    protected $guarded = [];

    protected static function booted(): void
    {
        static::creating(function (Team $team): void {
            self::$begun++;
            $team->slug ??= strtolower($team->name);
        });
    }

    protected function casts(): array
    {
        return ['meta' => 'array'];
    }

    public function users(): HasMany
    {
        return $this->hasMany(User::class);
    }

    /** The team itself while Ada is in it: its condition is of the table in between. */
    public function ofAda(): HasManyThrough
    {
        return $this->hasManyThrough(self::class, User::class, 'team_id', 'id', 'id', 'team_id')->where('users.name', 'Ada');
    }

    /** What an application does that forgets what it knows of a table when the table changes. */
    public static function watch(): void
    {
        self::$written = 0;
        DB::listen(function (QueryExecuted $query): void {
            if (str_starts_with($query->sql, 'insert into "teams" (')) self::$written++;
        });
    }
}
