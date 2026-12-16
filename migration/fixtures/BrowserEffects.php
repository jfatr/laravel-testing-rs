<?php
use Illuminate\Support\Facades\{Bus, Mail, Queue};

it('counts deliveries across the browser and the test', function () {
    Mail::fake();
    Queue::fake();
    Bus::fake([RecordIssue::class]);
    Mail::to('other@example.org')->send($this->receipt());
    Mail::assertSent(Receipt::class, 1);
    Bus::dispatchSync($this->issue());
    Bus::assertDispatched(RecordIssue::class, 1);
    $page = visit('/');
    $page->press('Issue')->assertSee('Issued');
    Bus::assertDispatched(RecordIssue::class, 2);
    Mail::assertSent(Receipt::class, 2);
    Mail::assertQueued(Receipt::class, 1);
    Queue::assertPushed(GeneratePdf::class, 1);
});

it('keeps the application queue for mail-only cases', function () {
    Mail::fake();
    visit('/queue-mode')->assertSee('Application queue');
});

it('intercepts an explicit queue fake', function () {
    Queue::fake();
    visit('/queue-mode')->assertSee('Intercepted');
});
