<?php
namespace App\Models\Edge;

use App\Enums\Tier;
use Illuminate\Database\Eloquent\Model;

// Variables that get another value, and methods that use the same names as whoever calls them.
class Tally extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    private function put(string $what, int $n): void { Tally::query()->create(['name'=>$what,'size'=>$n]); }

    public function plus(int $n): void { $n += 2; $this->put('plus', $n); }
    public function next(int $n): void { $n++; $this->put('next', $n); }
    public function inIf(int $n, bool $does): void { if ($does) { $n++; } $this->put('inIf', $n); }
    public function setIf(int $n, bool $does): void { if ($does) { $n = 5; } $this->put('setIf', $n); }
    public function maybe(?int $n): void { if ($n === null) return; $n += 2; $this->put('maybe', $n); }
    public function orElse(?int $n): void { $n ??= 4; $this->put('orElse', $n); }
    public function local(bool $does): void { $n = 1; if ($does) { $n++; } $this->put('local', $n); }
    public function word(string $word, bool $does): void { if ($does) { $word = 'x'; } $this->update(['name'=>$word]); }

    // The number that it gives to its parameter is not for whoever calls it.
    public function gives(int $n): void { $this->given($n); $this->given($n + 1); $this->given(3); $this->put('gives', $n); }
    private function given(int $n): void { $n += 10; $this->put('given', $n); }
    public function catches(int $n, ?int $k): void { $this->caught($n); $this->caughtMaybe($k, $n); }
    private function caught(int $m): void { $n = $this->id + 1; $this->put('caught', $m * 10 + $n); }
    private function caughtMaybe(?int $n, int $m): void { if ($n === null) return; $this->put('maybe', $m * 10 + $n); }
    public function named(): void { $row = Tally::query()->create(['name'=>'other']); $row->update(['size'=>2]); $this->update(['name'=>'named']); }
    public function twice(): void { $one = Tally::query()->where('name', 'plus')->first(); $this->both($one, $one); }
    private function both(?Tally $a, ?Tally $b): void { if ($a === null) return; if ($b === null) return; $b->update(['size'=>3]); }

    public function sum(int $n): int { $n += 2; return $n; }
    public function sumIf(int $n, bool $does): int { if ($does) { $n = 5; } return $n; }
    public function localIf(bool $does): int { $n = 1; if ($does) { $n = 5; } return $n; }
    public function wordIf(string $word, bool $does): string { if ($does) { $word = 'b'; } return $word; }
    public function sumMaybe(?int $n, bool $does): int { if ($n === null) return 0; if ($does) { $n = 7; } return $n; }
    public function less(?int $a, ?int $b): int { if ($a === null) return 0; if ($b === null) return 1; return $a - $b; }
    public function asks(int $n): int { return $this->sum($n) * 100 + $n; }
    public function asksCaught(int $n): int { return $this->caughtValue($n) + $n; }
    private function caughtValue(int $m): int { $n = $this->id + 1; return $m * 10 + $n; }
    public function swap(int $a, int $b): int { $c = $a; $a = $b; $b = $c; return $a * 10 + $b; }
    // It would be a text in PHP and a number in Rust.
    public function kindIf(int $n, bool $does): string { if ($does) { $n = 'b'; } return (string) $n; }

    // What an if gives to a variable is for the query that follows it.
    public function scopeCapped($query, int $n): void { if ($n > 3) { $n = 3; } $query->where('id', $n); }
    public function scopeFive($query, ?int $n = null): void { if ($n === null) { $n = 5; } $query->where('id', $n); }
    public function scopeMore($query, ?int $n): void { if ($n !== null) { $n = $n + 1; } $query->where('id', $n); }
    public function scopeDeep($query, ?int $n): void { if ($n !== null) { if ($n > 3) { $n = 3; } } $query->where('id', $n); }
    public function scopeUsing($query, int $n): void { $query->when($n > 2, function ($q) use ($n) { $n = $n + 1; $q->where('id', $n); }); $query->where('id', '>', $n); }
    // One that a closure takes by reference changes for the query after it too.
    public function scopeRefs($query, int $n): void { $query->when($n > 2, function ($q) use (&$n) { $n = $n + 1; $q->where('id', '<=', $n); }); $query->where('id', '>=', $n); }
    // And so does the value that when() gives to it, with its name or with another.
    public function scopeTested($query, int $n): void { $query->when($n, function ($q, $n) { $n = $n + 1; $q->where('id', '<=', $n); }); $query->where('id', '>=', $n); }
    public function scopeRetold($query, int $n): void { $query->when($n, function ($q, $m) { $m = $m + 1; $q->where('id', '<=', $m); }); $query->where('id', '>=', $n); }
    public function scopeSearch($query, ?string $s): void { $query->when($s, function ($q, $s) { $s = '%'.$s.'%'; $q->where('name', 'like', $s); }); }
    public function scopeNumeric($query, ?int $n): void { if (is_numeric($n)) { $n = 5; } $query->where('id', $n); }
    // What it gives to the case that it received is not for whoever calls it.
    public function tiers(Tier $x, Tier $y, bool $does): void { $this->tier($x, $y, $does); Tally::query()->create(['name'=>$x->value]); }
    private function tier(Tier $x, Tier $y, bool $does): void { if ($does) { $x = $y; } Tally::query()->create(['name'=>$x->value]); }
    // What the closure of each() gives to a name is of that turn, unless it takes it by reference.
    public function turns(int $size, int $n): void
    {
        $name = 'mine'; $many = 0;
        Knob::query()->orderBy('id')->get()->each(function (Knob $r) { $name = 'theirs'; $size = $r->id + 1; $r->update(['name'=>$name.$size]); });
        Knob::query()->orderBy('id')->get()->each(function (Knob $r) use ($n) { if ($r->id > 1) { $n = 0; } $n = $n + 1; Tally::query()->create(['name'=>'turn','size'=>$n]); });
        Knob::query()->orderBy('id')->get()->each(function (Knob $r) use (&$many) { $many = $many + 2; });
        Tally::query()->create(['name'=>$name,'size'=>$size]);
        Tally::query()->create(['name'=>'many','size'=>$many + $n]);
    }
    // It changes what its caller has.
    public function bumps(int $n): void { $this->bump($n); $this->put('bumps', $n); }
    public function bumpAndRead(int &$n): int { $n = $n + 1; return $n; }
    private function bump(int &$n): void { $n = $n + 1; }
    // The condition of withTrashed(false) is where it is called.
    public function among(int $id): void { Tally::query()->create(['name'=>'among','size'=>Binned::query()->withTrashed(false)->orWhere('id', $id)->count()]); }
    public function scopeEarly($query, ?int $n): void { if ($n === null) return; $n = $n + 1; $query->where('id', $n); }
    public function defaults(): void { $this->own(); $this->own(7); $this->ownRow(); }
    private function own(?int $n = null): void { $n ??= 4; $this->put('own', $n); }
    private function ownRow(?Undead $o = null): void { $o = $o ?? Undead::query()->where('name', 'tale')->first(); $o?->update(['size'=>30]); }
    public function fills(?int $n, bool $does): void { if ($does) { $n = 9; } Tally::query()->create(['name'=>'fills','size'=>$n]); }
    // A row that is made for the call is made once.
    public function rowGiven(): void { $this->rowTwice(Undead::query()->create(['name'=>'given'])); }
    private function rowTwice(?Undead $o = null): void { $o->update(['size'=>11]); $o->update(['size'=>12]); $o = Undead::query()->where('name', 'tale')->first(); $o?->update(['size'=>13]); }
}
