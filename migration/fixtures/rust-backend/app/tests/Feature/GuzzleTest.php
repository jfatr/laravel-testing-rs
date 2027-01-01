<?php

use App\Services\Exchange;
use GuzzleHttp\Client;
use GuzzleHttp\Exception\ConnectException;
use GuzzleHttp\Handler\MockHandler;
use GuzzleHttp\HandlerStack;
use GuzzleHttp\Middleware;
use GuzzleHttp\Promise\Create;
use GuzzleHttp\Promise\PromiseInterface;
use GuzzleHttp\Psr7\Request;
use GuzzleHttp\Psr7\Response;

beforeEach(function () {
    $this->answering = fn (array $queue): Exchange => new Exchange(new Client(['handler' => HandlerStack::create(new MockHandler($queue))]));
});

it('gives a service a client that answers', function () {
    $exchange = ($this->answering)([new Response(200, [], json_encode(['eur' => 2])), new Response(200, [], '{"eur":3}')]);

    expect($exchange->euros())->toBe(2)
        ->and($exchange->euros())->toBe(3);
});

it('gives a service a client that does not connect', function () {
    $exchange = ($this->answering)([new ConnectException('no', new Request('GET', 'https://rates.test/today')), new Response(200, [], '{"eur":4}')]);

    expect($exchange->euros())->toBeNull()
        ->and($exchange->euros())->toBe(4);
});

it('answers each request of a client with a function', function () {
    $body = '{"eur":5}';
    $exchange = new Exchange(new Client(['handler' => HandlerStack::create(fn (): PromiseInterface => Create::promiseFor(new Response(200, [], $body)))]));

    expect($exchange->euros())->toBe(5)
        ->and($exchange->euros('tomorrow'))->toBe(5);
});

it('reads what a client sent', function () {
    $history = new ArrayObject;
    $stack = HandlerStack::create(new MockHandler([new Response(200, [], '{"eur":6}')]));
    $stack->push(Middleware::history($history));
    $exchange = new Exchange(new Client(['handler' => $stack]));

    expect($exchange->euros())->toBe(6)
        ->and($history)->toHaveCount(1)
        ->and($history[0]['request']->getMethod())->toBe('GET')
        ->and((string) $history[0]['request']->getUri())->toBe('https://rates.test/today?base=usd')
        ->and($history[0]['error'])->toBeNull();
});
