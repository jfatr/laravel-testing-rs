<?php

use App\Enums\Plan;
use App\Enums\Quota;
use App\Models\Member;
use App\Models\Pass;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

function plansOf(string $name): array
{
    return Member::query()->where('email', 'like', "%@{$name}.org")->orderBy('email')->pluck('remember_token')
        ->map(fn (?Plan $plan) => $plan?->value)->values()->all();
}

it('keeps the cases of an enum in a column', function () {
    $pass = Pass::create(['id' => 'a', 'last_activity' => 1, 'payload' => [Plan::Free, 'team']]);
    expect(DB::table('sessions')->value('payload'))->toBe('["free","team"]')
        ->and($pass->payload->contains(Plan::Team))->toBeTrue()
        ->and($pass->payload->count())->toBe(2)
        ->and($pass->fresh()->payload->first())->toBe(Plan::Free)
        ->and($pass->fresh()->payload->last())->toBe(Plan::Team);

    $pass->update(['payload' => collect([Plan::Team])]);
    expect(Pass::query()->findOrFail('a')->payload->map(fn (Plan $plan) => $plan->value)->all())->toBe(['team']);

    $pass->payload = ['team'];
    expect($pass->isDirty())->toBeFalse();
});

it('lists the values of the cases that a query finds', function () {
    foreach (['a' => Plan::Team, 'b' => null, 'c' => Plan::Free] as $name => $plan) {
        Member::create(['name' => $name, 'password' => 'x', 'email' => "{$name}@lab.org", 'remember_token' => $plan]);
    }

    expect(Member::query()->where('email', 'a@lab.org')->sole()->remember_token)->toBe(Plan::Team)
        ->and(plansOf('lab'))->toBe(['team', null, 'free'])
        ->and(Member::query()->whereNotNull('remember_token')->orderBy('email')->pluck('remember_token')->map(fn (Plan $plan): string => $plan->value)->sort()->values()->all())->toBe(['free', 'team']);
});

it('asks a case what the application has at that moment', function () {
    expect(Quota::Small->limit())->toBe(1)
        ->and(Quota::Large->limit())->toBe(5)
        ->and(Quota::Large->label())->toBe('Grande');

    config(['quota.large' => 9]);
    expect(Quota::Large->limit())->toBe(9);

    $this->travelTo('2026-03-01 10:00:00');
    expect(Quota::Small->renews())->toBe('2026-03-02');
    $this->travelTo('2026-04-01 10:00:00');
    expect(Quota::Small->renews())->toBe('2026-04-02');
});
