<?php

use App\Models\Traveller;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

function abroad(string $column): string
{
    return DB::table('users')->value($column);
}

it('reads a time with the clock of the machine, in the zone that it says', function () {
    $this->travelTo('2030-01-01 00:00:00');

    expect(date('Y', strtotime('now')))->toBe(date('Y'))->not->toBe('2030')
        ->and(strtotime('2026-01-15 00:00:00 UTC'))->toBe(1768435200);
});

it('keeps the timestamps of a model as its own cast does', function () {
    $this->travelTo(now()->setDate(2026, 1, 2)->setTime(3, 4, 5));
    $start = now();
    $told = fn (Carbon $time): string => $time->copy()->setTimezone('Asia/Tokyo')->toDateTimeString();
    $user = Traveller::create(['name' => 'Ada', 'email' => 'ada@example.org', 'password' => 'secret']);

    expect(abroad('created_at'))->toBe($told($start))
        ->and(abroad('updated_at'))->toBe($told($start))
        ->and($user->created_at->equalTo($start))->toBeTrue()
        ->and($user->fresh()->updated_at->equalTo($start))->toBeTrue();

    $this->travelTo($start->copy()->addHour());
    $user->update(['name' => 'Grace']);
    expect(abroad('created_at'))->toBe($told($start))
        ->and(abroad('updated_at'))->toBe($told($start->copy()->addHour()))
        ->and($user->updated_at->equalTo(now()))->toBeTrue();

    $this->travelTo($start->copy()->addHours(2));
    Traveller::query()->whereKey($user->id)->update(['name' => 'Joan']);
    expect(abroad('updated_at'))->toBe($told($start->copy()->addHours(2)))
        ->and($user->fresh()->updated_at->equalTo(now()))->toBeTrue();

    $user->fresh()->forceFill(['created_at' => $start->copy()->subDay()])->save();
    expect(abroad('created_at'))->toBe($told($start->copy()->subDay()));
});
