<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\SoftDeletes;

// Its rows are where the one that asked for them is.
class Plot extends Model
{
    use SoftDeletes;

    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (Plot $plot): void { $plot->plants()->create(['name'=>'first']); });
        static::deleted(function (Plot $plot): void { $plot->plants()->delete(); });
    }

    public function plants(): HasMany
    {
        return $this->hasMany(Plant::class);
    }

    public function shoots(): HasMany
    {
        return $this->hasMany(Shoot::class);
    }

    // Those of a model that names the central connection are there, and the table between too.
    public function marks(): BelongsToMany
    {
        return $this->belongsToMany(Mark::class);
    }

    public function mixed(): BelongsToMany
    {
        return $this->belongsToMany(Plant::class)->withPivot('plot_id');
    }

    public function tend(): void
    {
        $this->plants()->where('name', 'first')->update(['name'=>'grown']);
        $this->plants()->firstOrCreate(['name'=>'second']);
        $this->plants()->firstOrCreate(['name'=>'second']);
        if ($this->plants()->where('name', 'second')->exists()) $this->plants()->create(['name'=>'third']);
    }

    public function join(int $mark, int $plant): void
    {
        $this->marks()->attach($mark);
        $this->mixed()->attach([$plant,7]);
        $this->mixed()->detach(7);
    }
}
