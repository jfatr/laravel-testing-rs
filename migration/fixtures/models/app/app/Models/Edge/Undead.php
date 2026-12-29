<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;

class Undead extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::updated(function (Undead $row): void { Trail::query()->create(['event'=>'undead','about'=>'x','order_id'=>$row->id]); });
        static::deleted(function (Undead $row): void { $row->update(['size'=>2]); });
    }

    public function finish(): void
    {
        $this->delete();
        $this->update(['size'=>9]);
    }

    public function keeps(): void
    {
        $this->delete();
        $ok = $this->update(['size'=>9]);
    }

    public function follow(): void
    {
        $other = $this;
        $this->delete();
        $other->update(['size'=>8]);
        $other = Undead::query()->create(['name'=>'next']);
        $other->update(['size'=>7]);
    }

    public function choose(bool $ends): void
    {
        if ($ends) {
            $this->delete();
        } else {
            $this->update(['size'=>6]);
        }
    }

    public function leave(bool $ends): void
    {
        if ($ends) {
            $this->delete();
            return;
        }
        $this->update(['size'=>5]);
    }

    public function doubt(bool $ends): void
    {
        if ($ends) $this->delete();
        $this->update(['size'=>4]);
    }

    public function stamp(?string $by): void
    {
        $this->code = trim((string)$by);
    }

    public function close(): void
    {
        $this->stamp('ana');
        $this->save();
    }

    public function again(): void
    {
        $other = Undead::query()->where('name', 'again')->first();
        $other?->update(['size'=>9,'copy'=>$other->name,'code'=>'other.paid']);
        Undead::query()->create(['name'=>'read','size'=>$other?->size]);
        $this->raise($other);
    }

    private function raise(?Undead $one): void
    {
        $one?->update(['copy'=>'raised']);
    }

    public function caught(bool $ends): void
    {
        $other = Undead::query()->create(['name'=>'caught']);
        if ($ends) {
            $other->delete();
            try { Undead::query()->create(['name'=>'tried']); } catch (\Throwable) {}
        }
        $other->update(['size'=>9]);
    }

    // It only reads the row that it receives.
    public function tell(?Undead $one): void
    {
        $one?->say();
    }

    // The row that a method changes is its caller's too.
    public function grown(): void
    {
        $one = Undead::query()->where('name', 'grows')->first();
        if ($one === null) return;
        $one->update(['size'=>7]);
        $other = Undead::query()->where('name', 'grows')->first();
        $this->grow($other);
        Undead::query()->create(['name'=>'grew','size'=>$other?->size]);
    }

    private function grow(?Undead $one): void
    {
        if ($one === null) return;
        $one->update(['size'=>8]);
    }

    public function number(?int $n): void
    {
        if ($n === null) return;
        if ($n === 3) { $n = 4; }
        Undead::query()->create(['name'=>'number','size'=>$n]);
    }

    public function purged(): void
    {
        $other = Undead::query()->where('name', 'grows')->first();
        $this->purge($other);
        $other?->update(['size'=>9]);
    }

    private function purge(?Undead $one): void
    {
        if ($one === null) return;
        $one->delete();
    }

    public function say(): void
    {
        Trail::query()->create(['event'=>'said','about'=>$this->name ?? 'x','order_id'=>$this->size]);
    }

    public function sweep(): void
    {
        foreach (Undead::query()->where('name', 'swept')->get() as $one) {
            $this->update(['size'=>3]);
            $this->delete();
        }
    }
}
