<?php

use App\Models\Gauge;
use App\Models\Member;
use App\Models\Probe;
use App\Models\Reading;
use App\Models\RecentVisit;
use App\Models\Sample;
use App\Models\Visit;
use Illuminate\Foundation\Testing\RefreshDatabase;

uses(RefreshDatabase::class);

it('reads a relation that a provider gives a model', function () {
    $member = Member::create(['name' => 'Ada', 'email' => 'ada@example.com', 'password' => 'x', 'created_at' => now()->addHour()]);
    foreach (['c' => 9, 'a' => 7, 'b' => 5] as $id => $moment) {
        Visit::create(['id' => $id, 'user_id' => $member->id, 'payload' => '', 'last_activity' => $moment]);
    }

    expect($member->lateVisits()->pluck('id')->all())->toBe(['a', 'c'])
        ->and($member->lateVisits->first()->id)->toBe('a')
        ->and($member->accountsSoFar()->count())->toBe(0);

    $this->travel(2)->hours();
    expect($member->accountsSoFar()->count())->toBe(1);
});

it('reads the rows that a scope hides from a relation that leaves it out', function () {
    $member = Member::create(['name' => 'Ada', 'email' => 'ada@example.com', 'password' => 'x']);
    foreach (['c' => 9, 'a' => 7, 'b' => 5] as $id => $moment) {
        Visit::create(['id' => $id, 'user_id' => $member->id, 'payload' => '', 'last_activity' => $moment]);
    }

    expect(RecentVisit::where('user_id', $member->id)->count())->toBe(2)
        ->and($member->everyVisit()->count())->toBe(3)
        ->and($member->allVisits->pluck('id')->all())->toBe(['a', 'b', 'c'])
        ->and(RecentVisit::find('a')->guest->email)->toBe($member->email);
});

function gauge(string $name, int $readings): Gauge
{
    $gauge = Gauge::create(['name' => $name]);
    foreach (range(1, $readings) as $number) {
        Reading::create([
            'meter_id' => $gauge->id, 'probe_id' => Probe::create(['meter_id' => $gauge->id])->id, 'owner_id' => $gauge->id, 'owner_type' => Gauge::class,
            'label' => "{$name}{$number}", 'kind' => 'free', 'score' => 10 - $number, 'taken_on' => "2026-01-0{$number}",
        ]);
    }

    return $gauge;
}

it('leaves the limit of a relation out of what counts it', function () {
    $gauge = gauge('a', 5);
    gauge('b', 2);

    expect($gauge->latestReadings->pluck('label')->all())->toBe(['a5', 'a4', 'a3'])
        ->and($gauge->latestReadings()->where('label', '!=', 'a5')->pluck('label')->all())->toBe(['a4', 'a3', 'a2'])
        ->and($gauge->latestReadings()->count())->toBe(5)
        ->and($gauge->probed()->count())->toBe(5)
        ->and($gauge->probed)->toHaveCount(2)
        ->and($gauge->scores->pluck('label')->sort()->values()->all())->toBe(['a1', 'a2', 'a3', 'a4', 'a5'])
        ->and(Gauge::withCount('latestReadings')->orderBy('id')->pluck('latest_readings_count')->all())->toBe([5, 2])
        ->and(Gauge::has('latestReadings', '>=', 4)->pluck('name')->all())->toBe(['a'])
        ->and(Gauge::with('latestReadings')->orderBy('id')->get()->map(fn (Gauge $gauge) => $gauge->latestReadings->pluck('label')->all())->all())
        ->toBe([['a5', 'a4', 'a3'], ['b2', 'b1']])
        ->and(Reading::query()->limit(3)->count())->toBe(7);
});

it('asks for a relation by another column of its model', function () {
    $gauge = gauge('a', 3);
    gauge('b', 2);
    Reading::query()->where('label', '!=', 'b2')->update(['label' => 'a']);
    Reading::query()->where('score', 7)->update(['kind' => 'void']);

    expect($gauge->namedReadings()->pluck('score')->all())->toBe([8, 9])
        ->and($gauge->namedReadings()->where('score', '>', 8)->count())->toBe(1)
        ->and(Gauge::find($gauge->id + 1)->namedReadings()->exists())->toBeFalse();
    $gauge->name = 'b2';
    expect($gauge->namedReadings()->count())->toBe(0);
});

it('gives a relation the clock that another method reads', function () {
    $gauge = gauge('a', 4);

    $this->travelTo('2026-01-02 12:00:00');
    expect($gauge->latestPastReadings()->pluck('label')->all())->toBe(['a2', 'a1'])
        ->and($gauge->pastReadings()->count())->toBe(2);
    $this->travelTo('2026-01-03 12:00:00');
    expect($gauge->latestPastReadings()->pluck('label')->all())->toBe(['a3', 'a2', 'a1']);
});

it('makes the model that a relation gives for none', function () {
    $gauge = gauge('a', 1);
    $other = Gauge::create(['name' => 'b']);

    expect($gauge->freeReading->label)->toBe('a1')
        ->and($gauge->paidReading->label)->toBe('none yet')
        ->and($gauge->paidReading->score)->toBe(3)
        ->and($gauge->paidReading->exists)->toBeFalse()
        ->and($gauge->paidReading->meter_id)->toBe($gauge->id)
        ->and($gauge->paidReading()->first())->toBeNull()
        ->and($other->freeReading->label)->toBeNull()
        ->and($other->freeReading->meter_id)->toBe($other->id)
        ->and($other->load('freeReading')->freeReading->exists)->toBeFalse()
        ->and(Sample::first()->gauge->name)->toBe('Guest')
        ->and(Sample::with('gauge')->first()->gauge->exists)->toBeFalse();
});

it('says which columns join a relation', function () {
    $guest = (new Visit)->member();
    expect($guest->getRelated())->toBeInstanceOf(Member::class)
        ->and($guest->getForeignKeyName())->toBe('user_id')
        ->and($guest->getOwnerKeyName())->toBe('id')
        ->and($guest->getRelationName())->toBe('member');

    $visits = (new Member)->visits();
    expect($visits->getRelated()->getTable())->toBe((new Visit)->getTable())
        ->and($visits->getForeignKeyName())->toBe('user_id')
        ->and($visits->getLocalKeyName())->toBe('id');
});
