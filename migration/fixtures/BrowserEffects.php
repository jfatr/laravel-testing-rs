<?php
use Illuminate\Support\Facades\{Notification, Bus, Http, Mail, Queue};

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
    $target='demo@example.org';
    Mail::assertQueued(Receipt::class, fn (Receipt $mail): bool => $mail->hasTo($target));
    Mail::assertSent(Receipt::class, fn (Receipt $mail): bool => $mail->hasTo('other@example.org'));
    Queue::assertPushed(GeneratePdf::class, 1);
});

it('keeps the application queue for mail-only cases', function () {
    Mail::fake();
    visit('/queue-mode')->assertSee('Application queue');
    Mail::assertNothingSent();
    Mail::assertNothingQueued();
});

it('intercepts an explicit queue fake', function () {
    Queue::fake();
    visit('/queue-mode')->assertSee('Intercepted');
});

it('checks a provider request recorded by the local fixture after a visit', function () {
    Http::fake();
    $page=visit('/');
    $page->assertSee('Submit');
    Http::assertNothingSent();
    $this->processFixture();
    Http::assertSentCount(1);
    Http::assertSent(fn ($request): bool => str_contains($request->url(), '/provider/mock'));
});

it('replays ordered HTTP responses in the CLI and the isolated browser server', function () {
    Http::fake([
        'provider.example.test/provider/*'=>Http::response(['scopes'=>[]],202),
        '*'=>Http::response('fallback'),
    ]);
    expect(Http::get('https://provider.example.test/provider/mock')->status())->toBe(202);
    $page=visit('/provider-reply');
    $page->assertSee('Matched fixture replies');
    Http::assertSentCount(3);
    expect(Http::get('https://provider.example.test/other')->body())->toBe('fallback');
});

it('matches a recorded notification by recipient and class', function () {
    Notification::fake();
    $recipient=$this->recipient();
    visit('/notify')->assertSee('Notice recorded');
    Notification::assertSentTo($recipient,DemoNotice::class);
});
