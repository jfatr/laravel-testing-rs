<?php

use App\Jobs\SignAccount;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

it('runs the jobs of a batch and leaves its row', function () {
    $user = User::factory()->create(['name' => 'Ada']);

    $batch = Bus::batch([new SignAccount($user->id, '!'), new SignAccount($user->id, '?')])->name('signs')->allowFailures()->onQueue('high')->dispatch();

    expect($user->refresh()->name)->toBe('Ada!?');
    expect($batch->name)->toBe('signs')
        ->and($batch->totalJobs)->toBe(2)
        ->and($batch->pendingJobs)->toBe(0)
        ->and($batch->processedJobs())->toBe(2)
        ->and($batch->progress())->toBe(100)
        ->and($batch->finished())->toBeTrue()
        ->and($batch->hasFailures())->toBeFalse()
        ->and($batch->allowsFailures())->toBeTrue()
        ->and($batch->cancelledAt)->toBeNull();

    $row = (array) DB::table('job_batches')->first();
    expect($row['id'])->toBe($batch->id)
        ->and($row['finished_at'])->toBe($batch->finishedAt->timestamp)
        ->and($row['created_at'])->toBe($batch->createdAt->timestamp);
    unset($row['id'], $row['created_at'], $row['finished_at']);
    expect($row)->toBe([
        'name' => 'signs', 'total_jobs' => 2, 'pending_jobs' => 0, 'failed_jobs' => 0, 'failed_job_ids' => '[]',
        'options' => base64_encode('a:2:{s:13:"allowFailures";b:1;s:5:"queue";s:4:"high";}'), 'cancelled_at' => null,
    ]);
});

it('runs a batch without a name', function () {
    $user = User::factory()->create(['name' => 'Ada']);
    Bus::batch(new SignAccount($user->id, '!'))->dispatch();

    expect(User::value('name'))->toBe('Ada!');
    $this->assertDatabaseHas('job_batches', ['name' => '', 'total_jobs' => 1, 'options' => base64_encode('a:0:{}')]);
});
