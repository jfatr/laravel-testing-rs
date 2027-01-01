<?php

use App\Models\Owner;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Http;
use LaravelJsonApi\Testing\MakesJsonApiRequests;

// The builder of a JSON:API request is one object for all who have it, and has each parameter once.
uses(RefreshDatabase::class, MakesJsonApiRequests::class);

function onlyOpen($request): void
{
    $request->filter(['state' => 'open']);
}

it('keeps what a function of the test asks of a request', function () {
    $request = $this->jsonApi();
    onlyOpen($request);

    expect($request->get('/api/echo')->json('query'))->toBe('filter[state]=open');
});

it('gives two variables the same request', function () {
    $request = $this->jsonApi();
    $other = $request;
    $other->sort('-name', 'id')->withHeader('X-Said', 'hello');
    $request->includePaths('owner', 'tags');

    $response = $other->get('/api/echo');
    expect($response->json('query'))->toBe('sort=-name,id&include=owner,tags')
        ->and($response->json('header'))->toBe('hello');
});

it('sends a request twice, each with its own headers', function () {
    $request = $this->jsonApi()->page(['number' => 2]);

    expect($request->get('/api/echo', ['X-Said' => 'once'])->json('header'))->toBe('once');
    $request->sort('id');
    $second = $request->get('/api/echo');
    expect($second->json('header'))->toBeNull()
        ->and($second->json('query'))->toBe('page[number]=2&sort=id');
});

it('asks for the last filter alone', function () {
    $request = $this->jsonApi()->filter(['state' => 'open', 'kind' => 'a'])->sort('id')->sort('name');
    $request->filter(['state' => 'closed']);

    expect($request->get('/api/echo')->json('query'))->toBe('filter[state]=closed&sort=name');
});

it('joins the parameters of query() by their names', function () {
    $request = $this->jsonApi()
        ->query(['filter' => ['state' => 'open'], 'page' => ['number' => 1]])
        ->query(['page' => ['size' => 5]])
        ->sparseFields('owners', ['name', 'score'])
        ->sparseFields('tags', 'label');

    expect($request->get('/api/echo')->json('query'))
        ->toBe('filter[state]=open&page[size]=5&fields[owners]=name,score&fields[tags]=label');
});

it('filters by the key of a model', function () {
    $owner = Owner::create(['name' => 'one', 'score' => 1]);

    expect($this->jsonApi()->filter(['owner' => $owner])->get('/api/echo')->json('query'))->toBe("filter[owner]={$owner->id}");
});

it('sends the last body it was given', function (string $last) {
    $request = $this->jsonApi()->withJson(['meta' => ['first' => true]])->withData(['type' => 'owners']);
    $expected = ['data' => ['type' => 'owners']];
    if ($last === 'json') {
        $request->withJson(['meta' => ['last' => true]]);
        $expected = ['meta' => ['last' => true]];
    }
    if ($last === 'nothing') {
        $request->withData(null);
        $expected = ['data' => null];
    }

    expect($request->post('/api/echo')->json('body'))->toBe($expected);
})->with(['data', 'json', 'nothing']);

it('reads a request that was sent as often as it likes', function () {
    Http::fake(['rates.test/*' => Http::response(['eur' => 1])]);
    $this->getJson('/api/rate')->assertOk();

    Http::assertSent(function ($request) {
        $same = $request;

        return $same->url() === 'https://rates.test/today' && $request->method() === 'GET' && $request->url() === $same->url();
    });
});

it('finds a query equal to itself', function () {
    $query = DB::table('owners');
    $same = $query;
    $same->where('score', '>', 1);

    expect($query)->toEqual($same)->and($query == $same)->toBeTrue();
});
