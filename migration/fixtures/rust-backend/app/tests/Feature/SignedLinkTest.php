<?php

use Illuminate\Support\Facades\Storage;

// The links that the test signs in the place of the disk.
it('signs the links of an upload as the test says', function () {
    Storage::fake();
    Storage::disk()->buildTemporaryUploadUrlsUsing(fn (string $path): array => [
        'url' => "https://upload.test/{$path}",
        'headers' => ['Content-Type' => 'text/plain'],
    ]);

    $link = $this->postJson('/api/links/upload')->assertOk();
    expect($link->json('url'))->toBe('https://upload.test/notes/one two.txt')
        ->and($link->json('headers'))->toBe(['Content-Type' => 'text/plain']);
});

it('signs the links of an upload and of a download apart', function () {
    Storage::fake();
    Storage::disk()->buildTemporaryUploadUrlsUsing(fn (string $path) => ['url' => "https://upload.test/{$path}", 'headers' => []]);
    Storage::disk()->buildTemporaryUrlsUsing(fn (string $path) => "https://files.test/{$path}");

    expect($this->postJson('/api/links/upload')->json('url'))->toBe('https://upload.test/notes/one two.txt')
        ->and($this->postJson('/api/links/download')->json('url'))->toBe('https://files.test/notes/one two.txt');
});

it('travels for as long as a function runs', function () {
    $then = now()->setDate(2020, 1, 2)->startOfDay();

    expect($this->travelTo($then, fn () => now()->year))->toBe(2020)
        ->and($this->travelTo($then, fn ($date) => $date->toDateString()))->toBe('2020-01-02')
        ->and(now()->year)->toBeGreaterThan(2020);
});
