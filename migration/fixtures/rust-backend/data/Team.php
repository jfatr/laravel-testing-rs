<?php

namespace App\Models;

use App\Casts\Moment;
use Carbon\CarbonInterface;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\Relations\HasManyThrough;
use Illuminate\Database\Eloquent\Relations\HasOne;
use Illuminate\Database\Eloquent\Relations\MorphTo;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Support\Facades\DB;
use Staudenmeir\EloquentJsonRelations\HasJsonRelationships;
use Staudenmeir\EloquentJsonRelations\Relations\BelongsToJson;

class Team extends Model
{
    use HasFactory, HasJsonRelationships;

    /** How many rows the model has begun, in this process. */
    public static int $begun = 0;

    /** How many rows the queries wrote since the application began to watch them. */
    public static int $written = 0;

    protected $guarded = [];

    protected static function booted(): void
    {
        static::creating(function (Team $team): ?bool {
            self::$begun++;
            $team->slug ??= strtolower($team->name);
            if ($team->name === 'Unpriced') {
                unset($team->price);
            }

            return $team->name === 'Refused' ? false : null;
        });
    }

    protected function casts(): array
    {
        return ['meta' => 'array', 'created_at' => 'datetime', 'opens_at' => Moment::class];
    }

    public function users(): HasMany
    {
        return $this->hasMany(User::class);
    }

    public function lastByCode(): HasOne
    {
        return $this->hasOne(User::class)->ofMany('code', 'max');
    }

    public function newestUser(): HasOne
    {
        return $this->hasOne(User::class)->latestOfMany();
    }

    /** @return array<string, bool> Whether each one gives a date, by its name. */
    public function datesAmong(string ...$columns): array
    {
        $found = [];
        foreach ($columns as $column) {
            $found[$column] = $this->{$column} instanceof CarbonInterface;
        }

        return $found;
    }

    public function opensOnADate(): bool
    {
        return $this->opens_at instanceof CarbonInterface;
    }

    /** The team itself while Ada is in it: its condition is of the table in between. */
    public function ofAda(): HasManyThrough
    {
        return $this->hasManyThrough(self::class, User::class, 'team_id', 'id', 'id', 'team_id')->where('users.name', 'Ada');
    }

    public function owner(): MorphTo
    {
        return $this->morphTo();
    }

    /** One of the project's own, as those that choose the column of the owner. */
    protected function newMorphTo(Builder $query, Model $parent, $foreignKey, $ownerKey, $type, $relation): MorphTo
    {
        return new class($query, $parent, $foreignKey, $ownerKey, $type, $relation) extends MorphTo
        {
            public function addConstraints(): void
            {
                parent::addConstraints();
            }
        };
    }

    /** A number for a column of text, which the database takes as one. */
    public function ofSeven(): HasManyThrough
    {
        return $this->hasManyThrough(self::class, User::class, 'team_id', 'id', 'id', 'team_id')->where('users.code', 7);
    }

    /** The teams of the users of this one, whose class the caller says. */
    public function teamsThrough(string $class, string $email): HasManyThrough
    {
        return $this->hasManyThrough(self::class, $class, 'team_id', 'owner_id', 'id', 'id')->where('email', $email);
    }

    /** The teams of its users. */
    public function ofUsers(): HasManyThrough
    {
        return $this->hasManyThrough(self::class, User::class, 'team_id', 'owner_id')->where('price', '>', 1);
    }

    /** @return array<string, bool> The columns whose cast is a class, and whether that is a date. */
    public function castClasses(): array
    {
        $found = [];
        foreach ($this->getCasts() as $column => $cast) {
            if (class_exists($cast)) {
                $found[$column] = is_subclass_of($cast, \DateTimeInterface::class);
            }
        }

        return $found;
    }

    public function guests(): BelongsToJson
    {
        return $this->belongsToJson(User::class, 'meta->guests[]');
    }

    public function host(): BelongsToJson
    {
        return $this->belongsToJson(User::class, 'meta->host');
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
