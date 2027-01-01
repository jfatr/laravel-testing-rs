<?php

// What Pennant keeps in its store `array`: the application in Rust reads what the test activates, and the other way round.
use App\Features\NewDashboard;
use App\Features\OldReports;
use App\Models\User;
use Laravel\Pennant\Feature;

beforeEach(function () {
    Feature::flushCache();
    $this->user = User::factory()->create(['email' => 'ada@example.com']);
});

it('reads in the application what the test activates', function () {
    Feature::for($this->user)->activate(NewDashboard::class);
    Feature::for($this->user)->activate('beta-search');

    $this->getJson("/api/accounts/{$this->user->id}/features")->assertExactJson(['dashboard' => true, 'search' => true, 'color' => 'blue']);
});

it('leaves the features of everyone else', function () {
    $other = User::factory()->create(['email' => 'staff@example.com']);
    Feature::for($this->user)->activate(['beta-search', NewDashboard::class]);

    $this->getJson("/api/accounts/{$other->id}/features")->assertExactJson(['dashboard' => true, 'search' => false, 'color' => 'blue']);
});

it('turns off what the application has on', function () {
    $staff = User::factory()->create(['email' => 'staff@example.com']);
    Feature::for($staff)->deactivate(NewDashboard::class);

    $this->getJson("/api/accounts/{$staff->id}/features")->assertJson(['dashboard' => false]);
    expect(Feature::for($staff)->active(NewDashboard::class))->toBeFalse()
        ->and(Feature::for($staff)->inactive(NewDashboard::class))->toBeTrue();
});

it('gives a value that is not only on or off', function () {
    Feature::for($this->user)->activate('plan-color', 'green');

    $this->getJson("/api/accounts/{$this->user->id}/features")->assertJson(['color' => 'green']);
    expect(Feature::for($this->user)->value('plan-color'))->toBe('green');
});

it('reads what the application activates', function () {
    Feature::for($this->user)->activate(NewDashboard::class);
    $this->postJson("/api/accounts/{$this->user->id}/features")->assertOk();

    expect(Feature::for($this->user)->active('beta-search'))->toBeTrue()
        ->and(Feature::for($this->user)->active(NewDashboard::class))->toBeFalse();
});

it('reads what the application found out', function () {
    $staff = User::factory()->create(['email' => 'staff@example.com']);
    $this->getJson("/api/accounts/{$staff->id}/features")->assertOk();

    expect(Feature::for($staff)->active(NewDashboard::class))->toBeTrue();
});

it('forgets every value with the cache of the store', function () {
    Feature::for($this->user)->activate('beta-search');
    Feature::flushCache();

    $this->getJson("/api/accounts/{$this->user->id}/features")->assertJson(['search' => false]);
});

it('forgets one feature', function () {
    Feature::for($this->user)->activate(['beta-search', NewDashboard::class]);
    Feature::for($this->user)->forget('beta-search');

    $this->getJson("/api/accounts/{$this->user->id}/features")->assertJson(['search' => false, 'dashboard' => true]);
});

it('purges one feature', function () {
    Feature::for($this->user)->activate(['beta-search', NewDashboard::class]);
    Feature::purge(NewDashboard::class);

    $this->getJson("/api/accounts/{$this->user->id}/features")->assertJson(['search' => true, 'dashboard' => false]);
});

it('changes for everyone who has a value, and for nobody else', function () {
    $other = User::factory()->create();
    Feature::for($this->user)->deactivate('beta-search');
    Feature::activateForEveryone('beta-search');

    $this->getJson("/api/accounts/{$this->user->id}/features")->assertJson(['search' => true]);
    $this->getJson("/api/accounts/{$other->id}/features")->assertJson(['search' => false]);
});

it('activates for nobody in particular', function () {
    Feature::activate('beta-search');

    $this->getJson('/api/features')->assertExactJson(['search' => true]);
    $this->getJson("/api/accounts/{$this->user->id}/features")->assertJson(['search' => false]);
    expect(Feature::active('beta-search'))->toBeTrue()->and(Feature::for($this->user)->value('plan-color'))->toBe('blue');
});

it('answers in the application with what the test defines', function () {
    $other = User::factory()->create(['name' => 'Grace']);
    Feature::define('beta-search', fn (User $user) => $user->name === 'Grace');

    $this->getJson("/api/accounts/{$other->id}/features")->assertJson(['search' => true]);
    $this->getJson("/api/accounts/{$this->user->id}/features")->assertJson(['search' => false]);
    $this->getJson('/api/features')->assertJson(['search' => false]);
    expect(Feature::active('beta-search'))->toBeFalse();
});

it('has off what nothing defines', function () {
    expect(Feature::for($this->user)->active('no-such-feature'))->toBeFalse()
        ->and(Feature::for($this->user)->values(['no-such-feature', 'plan-color']))->toBe(['no-such-feature' => false, 'plan-color' => 'blue']);
    Feature::for($this->user)->activate('no-such-feature', null);
    expect(Feature::for($this->user)->active('no-such-feature'))->toBeTrue()
        ->and(Feature::for($this->user)->when('no-such-feature', fn ($value) => $value ?? 'on', fn () => 'off'))->toBe('on')
        ->and(Feature::for($this->user)->unless('no-such-feature', fn () => 'off'))->toBeNull();
});

it('asks for several at once', function () {
    $other = User::factory()->create();
    Feature::for([$this->user, $other])->activate('one');
    Feature::for($other)->activate('two');

    expect(Feature::for([$this->user, $other])->active('one'))->toBeTrue()
        ->and(Feature::for([$this->user, $other])->active('two'))->toBeFalse()
        ->and(Feature::for([$this->user, $other])->inactive('two'))->toBeFalse()
        ->and(Feature::for([$this->user, $other])->someAreActive(['one', 'two']))->toBeTrue()
        ->and(Feature::for($this->user)->someAreInactive(['one', 'two']))->toBeTrue()
        ->and(Feature::for($other)->allAreActive(['one', 'two']))->toBeTrue();
});

it('keeps a feature that the application lacks for the test alone', function () {
    Feature::for($this->user)->activate(OldReports::class);

    expect(Feature::for($this->user)->active(OldReports::class))->toBeTrue();
});

it('goes on after a job with what PHP forgets', function () {
    Feature::for($this->user)->deactivate('beta-search');
    $this->postJson("/api/accounts/{$this->user->id}/rename")->assertOk();

    expect($this->user->refresh()->name)->toBe('renamed');
});
