<?php

use Illuminate\Http\JsonResponse;
use Illuminate\Support\Carbon;

it('sends a header until it is taken out', function () {
    $this->withHeader('X-Team', 'blue');
    $this->getJson('/api/team')->assertExactJson(['team' => 'blue']);
    $this->withoutHeader('X-Team')->getJson('/api/team')->assertExactJson(['team' => null]);
    $this->withHeaders(['X-Team' => 'red', 'X-Other' => '1'])->withoutHeaders(['X-Other', 'X-Team'])->getJson('/api/team')->assertExactJson(['team' => null]);
});

it('finds the error of a field', function () {
    $this->postJson('/api/accounts', ['name' => 'Ada'])
        ->assertJsonValidationErrorFor('email')
        ->assertJsonValidationErrorFor('email', 'errors');
});

it('signs in bytes', function () {
    expect(base64_encode(hash_hmac('sha256', 'message', 'key', true)))->toBe('bp7ym3X//Ft6uuUn1Y/a2y/kLnIZARl2kXNDBl9Y7Uo=')
        ->and(hash_hmac('sha256', 'message', 'key', false))->toBe(bin2hex(hash_hmac('sha256', 'message', 'key', true)));
});

it('writes dates in the language of the application', function () {
    app()->setLocale('es');
    Carbon::setLocale('es');

    expect(app()->getLocale())->toBe('es')
        ->and(Carbon::getLocale())->toBe('es');
});

it('makes an answer in JSON', function () {
    $answer = new JsonResponse(['name' => 'Ada/é', 'tags' => []], 201);

    expect($answer->getStatusCode())->toBe(201)
        ->and($answer->getContent())->toBe('{"name":"Ada\\/\\u00e9","tags":[]}')
        ->and($answer->getData(true))->toBe(['name' => 'Ada/é', 'tags' => []])
        ->and($answer->getData()->name)->toBe('Ada/é')
        ->and((new JsonResponse)->getContent())->toBe('{}');
});
