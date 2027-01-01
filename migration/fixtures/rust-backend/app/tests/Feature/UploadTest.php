<?php

use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\Storage;

it('stores an uploaded file with a name', function () {
    Storage::fake('local');
    Storage::fake('public');

    expect(UploadedFile::fake()->create('logo.png', 2, 'image/png')->storeAs('/brand', 'own.png', 'public'))->toBe('brand/own.png')
        ->and(UploadedFile::fake()->createWithContent('notes.txt', 'read me')->storeAs('', 'notes.txt'))->toBe('notes.txt')
        ->and(Storage::disk('public')->size('brand/own.png'))->toBe(0)
        ->and(Storage::get('notes.txt'))->toBe('read me')
        ->and(UploadedFile::fake()->createWithContent('big.txt', 'short')->size(3)->storeAs('', 'big.txt', 'local'))->toBe('big.txt')
        ->and(Storage::get('big.txt'))->toBe('short');
    Storage::disk('local')->assertMissing('brand/own.png');
});

it('reads what an uploaded file has, and the extension of its type', function () {
    expect(UploadedFile::fake()->create('scan.pdf', 10)->get())->toBe('')
        ->and(UploadedFile::fake()->createWithContent('notes.txt', 'read me')->getContent())->toBe('read me')
        ->and(UploadedFile::fake()->create('photo.jpeg')->extension())->toBe('jpg')
        ->and(UploadedFile::fake()->create('photo.jpeg')->getClientOriginalExtension())->toBe('jpeg')
        ->and(UploadedFile::fake()->create('scan.pdf', 10, 'image/png')->extension())->toBe('png');
});
