<?php

use App\Models\Draft;
use App\Models\Remark;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

beforeEach(function () {
    $this->draft = Draft::create(['name' => 'one', 'pages' => 3]);
    Draft::create(['name' => 'two', 'pages' => 9])->delete();
    $this->draft->remarks()->create(['text' => 'first']);
    $this->draft->remarks()->create(['text' => 'second']);
    Remark::create(['text' => 'third']);
});

it('asks the query of a model for its rows, without its scopes', function () {
    expect(Draft::query()->count())->toBe(1);
    expect(Draft::query()->getQuery()->count())->toBe(2);
    expect(Draft::query()->where('pages', '>', 5)->getQuery()->value('name'))->toBe('two');
    expect(Draft::query()->orderByDesc('id')->getQuery()->pluck('name')->all())->toBe(['two', 'one']);
    expect(Draft::withTrashed()->where('pages', 3)->getQuery()->count())->toBe(1);
    expect(Draft::withTrashed()->whereNull('archived_at')->getQuery()->count())->toBe(1);
    expect(Draft::where('pages', 1)->orWhere('size', 0)->getQuery()->count())->toBe(2);
    expect(Draft::query()->getQuery()->orderByDesc('id')->first()->name)->toBe('two');
    expect(Draft::query()->getQuery()->where('pages', 9)->update(['size' => 4]))->toBe(1);
    expect(DB::table('drafts')->orderBy('id')->pluck('size')->all())->toBe([0, 4]);
});

it('shares the conditions with the query that it is of', function () {
    $query = Remark::query();
    $query->getQuery()->where('text', 'first');

    expect($query->count())->toBe(1);
    expect($query->first())->toBeInstanceOf(Remark::class);
});

it('asks a relation for the query of its models', function () {
    expect($this->draft->remarks()->getQuery()->first())->toBeInstanceOf(Remark::class);
    expect($this->draft->remarks()->getQuery()->where('text', 'second')->count())->toBe(1);
    expect($this->draft->remarks()->where('text', 'second')->getQuery()->getQuery()->first()->text)->toBe('second');
    expect(Remark::first()->draft()->getQuery()->first())->toBeInstanceOf(Draft::class);
    expect(Remark::first()->draft()->getQuery()->getQuery()->value('name'))->toBe('one');
    // The query of the models gives a new row no owner.
    expect($this->draft->remarks()->getQuery()->create(['text' => 'fourth'])->draft_id)->toBeNull();
});

it('asks the query that a function of whereHas() gets', function () {
    expect(Draft::whereHas('remarks', fn ($query) => $query->getQuery()->where('text', 'first'))->count())->toBe(1);
    expect(Draft::whereHas('remarks', fn ($query) => $query->getQuery()->where('text', 'third'))->count())->toBe(0);
});
