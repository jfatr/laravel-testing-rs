<?php

use App\Jobs\RenameAccount;
use App\Listeners\HearDraft;
use App\Models\Draft;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Queue\Events\JobAttempted;
use Illuminate\Queue\Events\JobFailed;
use Illuminate\Queue\Events\JobProcessed;
use Illuminate\Queue\Events\JobProcessing;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Queue;

uses(RefreshDatabase::class);

it('gives a model to a double that listens', function (?bool $answer, int $rows) {
    $listener = Mockery::mock(HearDraft::class);
    $listener->shouldReceive('handle')->once()->withArgs(fn (Draft $draft) => $draft->name === 'one' && ! $draft->exists)->andReturn($answer);
    Draft::creating([$listener, 'handle']);
    Draft::create(['name' => 'one', 'pages' => 3]);

    expect(Draft::count())->toBe($rows);
})->with([[null, 1], [false, 0]]);

it('asks the container for the double of a class', function () {
    $this->mock(HearDraft::class)->shouldReceive('handle')->times(3);
    Draft::creating(HearDraft::class);
    Draft::created(HearDraft::class.'@handle');
    Draft::created([HearDraft::class, 'handle']);
    Draft::create(['name' => 'one', 'pages' => 3]);

    expect(Draft::count())->toBe(1);
});

it('tells a spy of the events of a model', function () {
    $listener = Mockery::spy(HearDraft::class);
    Event::listen('eloquent.created: '.Draft::class, [$listener, 'handle']);
    $listener->shouldNotHaveReceived('handle');
    Draft::create(['name' => 'one', 'pages' => 3]);

    $listener->shouldHaveReceived('handle');
});

it('hears a job before it runs and after it', function () {
    $user = User::factory()->create(['name' => 'Ada']);
    $heard = [];
    Event::listen(JobProcessing::class, function (JobProcessing $event) use (&$heard, $user): void {
        $heard[] = ['before', $event->job->resolveName(), $user->fresh()->name];
    });
    Event::listen(JobProcessed::class, function (JobProcessed $event) use (&$heard, $user): void {
        $heard[] = ['after', $event->connectionName, $user->fresh()->name];
    });
    Event::listen(JobAttempted::class, function (JobAttempted $event) use (&$heard): void {
        $heard[] = $event->successful();
    });
    Event::listen(JobFailed::class, function () use (&$heard): void {
        $heard[] = 'failed';
    });
    RenameAccount::dispatch($user->id, 'Grace');

    expect($heard)->toBe([['before', RenameAccount::class, 'Ada'], ['after', 'sync', 'Grace'], true]);
});

it('hears a job by the queue', function () {
    $heard = [];
    Queue::before(function () use (&$heard): void {
        $heard[] = 'before';
    });
    Queue::after(function () use (&$heard): void {
        $heard[] = 'after';
    });
    RenameAccount::dispatch(User::factory()->create()->id, 'Grace');

    expect($heard)->toBe(['before', 'after']);
});
