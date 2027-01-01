<?php

use App\Models\Draft;
use App\Models\Label;
use App\Models\Remark;
use Database\Seeders\LabelSeeder;
use Database\Seeders\MoreLabelsSeeder;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\ModelNotFoundException;
use Illuminate\Database\QueryException;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;

/** A draft for each name, with its size. */
function drafts(array $sizes): void
{
    foreach ($sizes as $name => $size) {
        Draft::create(['name' => $name, 'size' => $size, 'pages' => $size]);
    }
}

it('counts the rows that a limit would leave out', function () {
    drafts(['one' => 1, 'two' => 2, 'three' => 3]);

    expect(Draft::limit(2)->count())->toBe(3)
        ->and(Draft::limit(0)->count())->toBe(0);
});

it('asks the query inside another when that one runs', function () {
    drafts(['one' => 1, 'two' => 2, 'three' => 3]);
    $labelled = Draft::query()->whereIn('name', Label::query()->select('name'));
    $others = Draft::query()->whereNotIn('name', Label::query()->select('name'));
    $draft = Draft::firstWhere('name', 'one');
    $labels = $draft->labels();

    expect($others->count())->toBe(3);
    $draft->labels()->attach(Label::create(['name' => 'one']));
    expect($labelled->pluck('name')->all())->toBe(['one'])
        ->and($others->count())->toBe(2)
        ->and($labels->count())->toBe(1)
        ->and(Draft::whereIn('size', Draft::select('pages')->orderByDesc('pages')->limit(1))->pluck('name')->all())->toBe(['three'])
        ->and(Draft::whereIn('size', DB::table('drafts')->select('pages')->distinct())->count())->toBe(3);

    Draft::firstWhere('name', 'three')->delete();
    expect(Draft::withTrashed()->whereIn('id', Draft::select('id'))->count())->toBe(2);
});

it('looks for a text in any case', function () {
    drafts(['Ana' => 1, 'Bea' => 2]);

    expect(Draft::whereLike('name', '%ana%')->count())->toBe(1)
        ->and(Draft::where('name', 'Bea')->orWhereLike('name', '%ana%')->count())->toBe(2)
        ->and(Draft::whereLike('name', '%ana%', caseSensitive: true)->count())->toBe(0)
        ->and(Draft::where('name', 'like', '%ana%')->count())->toBe(0);
});

it('takes any of the pairs of an orWhere', function () {
    drafts(['one' => 1, 'two' => 2, 'three' => 3]);

    expect(Draft::where('name', 'none')->orWhere(['name' => 'one', 'size' => 2])->count())->toBe(2)
        ->and(Draft::query()->orWhere(['name' => 'one', 'size' => 2])->count())->toBe(2)
        ->and(Draft::query()->orWhere(['name' => 'one', 'size' => 2])->where('pages', 2)->count())->toBe(1);
});

it('misses one of the keys of a list', function () {
    drafts(['one' => 1]);
    $id = Draft::value('id');

    expect(Draft::findOrFail([$id, (string) $id]))->toHaveCount(1)
        ->and(Draft::find([$id, $id + 1]))->toHaveCount(1)
        ->and(fn () => Draft::findOrFail([$id, $id + 1]))->toThrow(ModelNotFoundException::class);
});

it('orders again by a column', function () {
    drafts(['one' => 1, 'two' => 2, 'three' => 3]);
    $query = Draft::orderBy('name');

    expect($query->clone()->reorder('id', 'DESC')->first()->name)->toBe('three')
        ->and($query->clone()->reorder('drafts.id', 'desc')->value('name'))->toBe('three')
        ->and($query->clone()->reorder('size')->value('name'))->toBe('one')
        ->and($query->clone()->reorder(null)->orderBy('id')->value('name'))->toBe('one');
});

it('writes a boolean in a column of another type', function () {
    $draft = Draft::create(['name' => true, 'pages' => true, 'is_open' => true]);
    DB::table('drafts')->insert(['name' => false, 'pages' => false, 'is_open' => false]);

    expect($draft->fresh()->name)->toBe('1')
        ->and($draft->fresh()->pages)->toBe(1)
        ->and($draft->fresh()->is_open)->toBeTrue()
        ->and(DB::table('drafts')->where('name', true)->where('pages', true)->where('is_open', true)->count())->toBe(1)
        ->and(DB::table('drafts')->where('name', false)->count())->toBe(1)
        ->and(Draft::whereRaw('name = ? and is_open = ?', [true, true])->count())->toBe(1);
});

it('compares a text that begins as the table', function () {
    drafts(['drafts.sample' => 1]);

    expect(DB::table('drafts')->where('name', 'drafts.sample')->exists())->toBeTrue()
        ->and(DB::table('drafts')->where('drafts.name', 'drafts.sample')->exists())->toBeTrue()
        ->and(DB::table('drafts')->where('drafts.name', 'sample')->exists())->toBeFalse();
});

it('asks the last of nested relations how many', function () {
    $labels = collect(['shared', 'alone'])->map(fn (string $name) => Label::create(['name' => $name]));
    drafts(['both' => 1, 'other' => 2, 'single' => 3, 'none' => 4]);
    Draft::firstWhere('name', 'both')->labels()->attach($labels[0]);
    Draft::firstWhere('name', 'other')->labels()->attach($labels[0]);
    Draft::firstWhere('name', 'single')->labels()->attach($labels[1]);
    $names = fn (Builder $query): array => $query->orderBy('id')->pluck('name')->all();

    expect($names(Draft::has('labels.drafts', '>=', 2)))->toBe(['both', 'other'])
        ->and($names(Draft::has('labels.drafts', '=', 1)))->toBe(['single'])
        ->and($names(Draft::has('labels.drafts', '=', 0)))->toBe([])
        ->and($names(Draft::whereHas('labels.drafts', fn (Builder $query) => $query->where('size', '<', 3), '>=', 2)))->toBe(['both', 'other'])
        ->and($names(Draft::doesntHave('labels.drafts')))->toBe(['none'])
        ->and($names(Draft::has('labels.drafts')))->toBe(['both', 'other', 'single']);
});

it('seeds the columns that a mass assignment leaves out', function () {
    $this->seed(LabelSeeder::class);

    expect(Label::orderBy('id')->pluck('level')->all())->toBe([3, 4]);

    Label::query()->delete();
    (new MoreLabelsSeeder)->run();

    expect(Label::sole()->level)->toBe(0);
});

it('adds to what the row has', function () {
    drafts(['one' => 1]);
    $draft = Draft::sole();
    DB::table('drafts')->update(['pages' => 20]);
    $draft->name = 'changed';

    expect($draft->increment('pages', 4))->toBe(1)
        ->and($draft->pages)->toBe(5)
        ->and($draft->isDirty('pages'))->toBeFalse()
        ->and($draft->isDirty('name'))->toBeTrue()
        ->and($draft->fresh()->pages)->toBe(24)
        ->and($draft->fresh()->name)->toBe('one')
        ->and($draft->decrement('pages'))->toBe(1)
        ->and($draft->fresh()->pages)->toBe(23);
});

it('tells the listeners of what it adds', function () {
    $draft = Draft::create(['name' => 'one', 'pages' => 1]);
    Draft::updated(function (Draft $draft): void {
        Label::create(['name' => "pages {$draft->pages}"]);
    });
    $draft->increment('pages', 4);

    expect(Label::pluck('name')->all())->toBe(['pages 5'])
        ->and($draft->fresh()->pages)->toBe(5);
});

it('adds to every row without a model of one', function () {
    drafts(['one' => 1, 'two' => 2]);
    (new Draft)->increment('pages');

    expect(Draft::orderBy('id')->pluck('pages')->all())->toBe([2, 3]);
});

it('updates nothing of a model without a row', function () {
    $label = new Label(['name' => 'new']);

    expect($label->updateQuietly(['name' => 'other']))->toBeFalse()
        ->and($label->update(['name' => 'other']))->toBeFalse()
        ->and(Label::count())->toBe(0);

    $label->save();

    expect($label->updateQuietly(['name' => 'other', 'level' => 9]))->toBeTrue()
        ->and($label->fresh()->name)->toBe('other')
        ->and($label->fresh()->level)->toBe(0);
});

it('keeps the whereNull of a test apart from the scope', function () {
    drafts(['here' => 1, 'gone' => 2]);
    Draft::firstWhere('name', 'gone')->delete();

    expect(Draft::whereNull('archived_at')->withTrashed()->count())->toBe(1)
        ->and(Draft::withTrashed()->whereNull('archived_at')->update(['pages' => 7]))->toBe(1)
        ->and(Draft::withTrashed()->count())->toBe(2)
        ->and(Draft::onlyTrashed()->count())->toBe(1)
        ->and(Draft::withTrashed()->withoutTrashed()->count())->toBe(1)
        ->and(Draft::where('name', 'gone')->orWhere('name', 'here')->count())->toBe(1);
});

it('deletes by the column that the model names', function () {
    drafts(['here' => 1, 'gone' => 2]);
    $gone = Draft::firstWhere('name', 'gone');
    $gone->delete();

    $this->assertSoftDeleted($gone);
    $this->assertSoftDeleted(Draft::class, ['name' => 'gone']);
    $this->assertNotSoftDeleted(Draft::class, ['name' => 'here']);
    $this->assertDatabaseHas('drafts', ['name' => 'gone', 'deleted_at' => null]);
    expect(Draft::count())->toBe(1)
        ->and($gone->trashed())->toBeTrue()
        ->and(DB::table('drafts')->whereNotNull('archived_at')->count())->toBe(1);

    $gone->restore();

    expect(Draft::count())->toBe(2)
        ->and($gone->trashed())->toBeFalse();

    Draft::factory()->trashed()->create();

    expect(Draft::onlyTrashed()->where('archived_at', '<', now()->subHours(23))->count())->toBe(1);
});

it('says what a sync changes', function () {
    $ids = collect(['a', 'b', 'c'])->map(fn (string $name) => Label::create(['name' => $name])->id)->all();
    [$a, $b, $c] = $ids;
    $draft = Draft::create(['name' => 'one']);
    $draft->labels()->attach($ids);
    DB::table('draft_label')->update(['updated_at' => '2020-01-02 03:04:05']);

    expect($draft->labels()->sync([$a => ['level' => 4], $c]))->toBe(['attached' => [], 'detached' => [1 => $b], 'updated' => [$a]])
        ->and(DB::table('draft_label')->where('label_id', $a)->value('updated_at'))->not->toBe('2020-01-02 03:04:05')
        ->and(DB::table('draft_label')->where('label_id', $c)->value('updated_at'))->toBe('2020-01-02 03:04:05')
        ->and(array_values($draft->labels()->sync([$c])['detached']))->toBe([$a])
        ->and($draft->labels()->sync([$b]))->toBe(['attached' => [$b], 'detached' => [$c], 'updated' => []])
        ->and($draft->labels()->syncWithoutDetaching([$a, $b]))->toBe(['attached' => [$a], 'detached' => [], 'updated' => []])
        ->and($draft->labels()->sync([$c], false))->toBe(['attached' => [$c], 'detached' => [], 'updated' => []]);
});

it('detaches all only when nothing is named', function () {
    $label = Label::create(['name' => 'a']);
    $draft = Draft::create(['name' => 'one']);
    $draft->labels()->attach($label);
    $draft->labels()->attach($label);

    expect($draft->labels()->detach([]))->toBe(0)
        ->and($draft->labels()->sync([]))->toBe(['attached' => [], 'detached' => [$label->id, $label->id], 'updated' => []]);

    $draft->labels()->attach($label);

    expect($draft->labels()->detach(null))->toBe(1);
});

it('writes what a route leaves in its address', function () {
    $label = Label::create(['name' => 'First one', 'slug' => 'first']);

    expect(route('labels.show', ['label' => $label, 'q' => 'x y', 'on' => false, 'none' => null, 'of' => [1, 2]], false))->toBe('/labels/first?q=x%20y&on=0&of%5B0%5D=1&of%5B1%5D=2')
        ->and(route('labels.index', ['by' => $label, 'page' => 2], false))->toBe('/labels?by=first&page=2')
        ->and(route('labels.index', [$label, 'a b'], false))->toBe('/labels?first&a%20b')
        ->and(route('labels.index', ['none' => null], false))->toBe('/labels');
});

it('sums as the database does', function () {
    expect(Draft::sum('size'))->toBe(0)
        ->and(Draft::avg('pages'))->toBeNull();

    drafts(['one' => 10, 'two' => 20]);

    expect(Draft::sum('size'))->toBe('30')
        ->and(Draft::sum('pages'))->toBe(30)
        ->and(Draft::avg('pages'))->toBe('15.0000000000000000')
        ->and(Draft::limit(0)->sum('pages'))->toBe(0);
});

it('writes several rows or none', function () {
    Label::create(['name' => 'taken']);
    $write = fn () => DB::transaction(fn () => DB::table('labels')->insert([['name' => 'free'], ['name' => 'taken']]));

    expect($write)->toThrow(QueryException::class)
        ->and(Label::count())->toBe(1)
        ->and(DB::table('labels')->insertOrIgnore([['name' => 'free'], ['name' => 'taken'], ['name' => 'more']]))->toBe(2);
});

it('refuses two rows for one place', function () {
    $write = fn () => DB::transaction(fn () => Label::query()->upsert([['id' => '01', 'name' => 'a'], ['id' => '1', 'name' => 'b']], ['id'], ['name']));

    expect($write)->toThrow(QueryException::class)
        ->and(Label::count())->toBe(0);
});

it('has the relations of when they were loaded', function (string $way) {
    $draft = Draft::create(['name' => 'one']);
    $draft = match ($way) {
        'load' => $draft->load('labels'),
        'loadMissing' => $draft->loadMissing('labels.drafts'),
        'with' => Draft::with('labels')->sole(),
        'refresh' => $draft->setRelation('labels', [])->refresh(),
    };
    $label = Label::create(['name' => 'a']);
    DB::table('draft_label')->insert(['draft_id' => $draft->id, 'label_id' => $label->id]);

    expect($draft->labels)->toBeInstanceOf(Collection::class)
        ->and($draft->labels)->toBeInstanceOf(Collection::class)
        ->and($draft->labels)->toHaveCount(0)
        ->and($draft->load('labels.drafts')->labels)->toHaveCount(1)
        ->and($draft->labels[0]->relationLoaded('drafts'))->toBeTrue()
        ->and($draft->setRelation('labels', [])->labels)->toBe([]);
})->with(['load', 'loadMissing', 'with', 'refresh']);

it('reads one by one where it is asked', function () {
    drafts(['one' => 1, 'two' => 2]);
    $seen = [];
    foreach (Draft::orderBy('id')->cursor() as $draft) {
        $seen[] = $draft->name;
    }

    expect($seen)->toBe(['one', 'two'])
        ->and(Draft::query()->cursor()->count())->toBe(2)
        ->and(Draft::orderByDesc('id')->cursor()->first()->name)->toBe('two')
        ->and(Draft::orderBy('id')->cursor()->map(fn (Draft $draft) => $draft->name)->all())->toBe(['one', 'two'])
        ->and(Draft::query()->lazy()->filter(fn (Draft $draft) => $draft->size > 1)->count())->toBe(1)
        ->and(collect(Draft::query()->cursor()))->toHaveCount(2);
});

it('asks once for the rows that a relation has', function () {
    drafts(['one' => 1, 'two' => 2, 'none' => 3]);
    $ids = Draft::pluck('id', 'name');
    foreach (['one' => ['a'], 'two' => ['a', 'b']] as $name => $texts) {
        foreach ($texts as $text) {
            Remark::create(['draft_id' => $ids[$name], 'text' => $text]);
        }
    }
    Remark::create(['text' => 'a']);
    $asked = 0;
    $wanted = 'b';
    $query = Draft::whereHas('remarks', function (Builder $query) use (&$asked, &$wanted) {
        $asked++;
        $query->where('text', $wanted);
    });
    $wanted = 'a';

    expect($asked)->toBe(1)
        ->and($query->pluck('name')->all())->toBe(['two'])
        ->and($asked)->toBe(1)
        ->and(Remark::has('draft')->count())->toBe(3)
        ->and(Remark::doesntHave('draft')->count())->toBe(1);
});

it('has so many rows of a relation', function (string $operator, int $count, array $names) {
    drafts(['one' => 1, 'two' => 2, 'none' => 3]);
    $ids = Draft::pluck('id', 'name');
    Remark::create(['text' => 'of none']);
    Remark::create(['draft_id' => $ids['one']]);
    Remark::create(['draft_id' => $ids['two']]);
    Remark::create(['draft_id' => $ids['two']]);

    expect(Draft::has('remarks', $operator, $count)->orderBy('id')->pluck('name')->all())->toBe($names);
})->with([
    ['>=', 1, ['one', 'two']],
    ['>=', 2, ['two']],
    ['>', 1, ['two']],
    ['=', 1, ['one']],
    ['=', 0, ['none']],
    ['!=', 1, ['two', 'none']],
    ['<', 1, ['none']],
    ['<', 2, ['one', 'none']],
    ['<=', 0, ['none']],
    ['>=', 0, ['one', 'two', 'none']],
]);

it('leaves the limit of a function out of what it counts', function () {
    drafts(['one' => 1, 'none' => 2]);
    Remark::create(['draft_id' => Draft::value('id')]);
    Remark::create(['draft_id' => Draft::value('id')]);
    $names = fn (int $limit, string $operator, int $count) => Draft::whereHas('remarks', fn (Builder $query) => $query->limit($limit), $operator, $count)->orderBy('id')->pluck('name')->all();

    expect($names(1, '>=', 1))->toBe(['one'])
        ->and($names(1, '>=', 2))->toBe(['one'])
        ->and($names(1, '=', 0))->toBe(['none'])
        ->and($names(0, '>=', 1))->toBe([])
        ->and($names(0, '=', 0))->toBe([])
        ->and($names(0, '<', 1))->toBe(['one', 'none']);
});

it('keeps what a function asks for apart from the relation', function () {
    drafts(['one' => 1, 'two' => 2]);
    [$one, $two] = Draft::orderBy('id')->get()->all();
    Remark::create(['draft_id' => $one->id, 'text' => 'a']);
    Remark::create(['draft_id' => $two->id, 'text' => 'c']);
    $either = fn (Builder $query) => $query->where('text', 'a')->orWhere('text', 'b');

    expect(Draft::whereHas('remarks', $either)->pluck('name')->all())->toBe(['one'])
        ->and(Draft::whereDoesntHave('remarks', $either)->pluck('name')->all())->toBe(['two'])
        ->and(Draft::whereNot(fn (Builder $query) => $query->whereHas('remarks', $either))->pluck('name')->all())->toBe(['two'])
        ->and(Draft::whereRelation('remarks', 'text', 'c')->pluck('name')->all())->toBe(['two'])
        ->and(Remark::whereHas('draft.remarks', $either)->pluck('text')->all())->toBe(['a'])
        ->and(Draft::withCount(['remarks as some' => $either])->orderBy('id')->pluck('some')->all())->toBe([1, 0])
        ->and(Draft::withExists(['remarks' => $either])->orderBy('id')->pluck('remarks_exists')->all())->toBe([true, false]);
});

it('finds a row that is attached twice', function () {
    drafts(['twice' => 1, 'once' => 2]);
    [$twice, $once] = Draft::orderBy('id')->get()->all();
    $label = Label::create(['name' => 'a', 'slug' => 'first']);
    $twice->labels()->attach([$label->id]);
    $twice->labels()->attach([$label->id]);
    $once->labels()->attach([$label->id]);

    expect(Draft::has('labels', '>=', 2)->pluck('name')->all())->toBe(['twice'])
        ->and(Draft::whereHas('labels', fn (Builder $query) => $query->where('name', 'a'), '=', 1)->pluck('name')->all())->toBe(['once'])
        ->and(Draft::withExists('labels')->orderBy('id')->pluck('labels_exists')->all())->toBe([true, true])
        ->and($twice->labels()->exists())->toBeTrue()
        ->and($twice->labels()->first()->is($label))->toBeTrue()
        ->and($twice->labels()->find($label->id)->is($label))->toBeTrue()
        ->and($twice->labels()->firstWhere('name', '=', 'a')->is($label))->toBeTrue()
        ->and($twice->labels()->firstOrCreate(['name' => 'a'])->is($label))->toBeTrue()
        ->and($twice->labels()->where('slug', 'first')->value('name'))->toBe('a');
});

it('asks each class that a row is about', function () {
    drafts(['one' => 1, 'two' => 2]);
    $label = Label::create(['name' => 'one']);
    foreach (Draft::orderBy('id')->get() as $draft) {
        Remark::create(['text' => $draft->name, 'about_type' => Draft::class, 'about_id' => $draft->id]);
    }
    Remark::create(['text' => 'label', 'about_type' => Label::class, 'about_id' => $label->id]);
    Remark::create(['text' => 'nothing']);
    $classes = [];
    $found = Remark::whereHas('about', function (Builder $query, string $class) use (&$classes) {
        $classes[] = $class;
        $query->where('name', 'one');
    });
    sort($classes);

    expect($found->orderBy('id')->pluck('text')->all())->toBe(['one', 'label'])
        ->and($classes)->toBe([Draft::class, Label::class])
        ->and(Remark::has('about')->count())->toBe(3)
        ->and(Remark::doesntHave('about')->pluck('text')->all())->toBe(['nothing']);
});

it('has no row of a relation of any class when there is none', function () {
    Remark::create(['text' => 'nothing']);

    expect(Remark::has('about')->count())->toBe(0)
        ->and(Remark::doesntHave('about')->count())->toBe(1);
});

it('leaves a value once', function () {
    DB::table('remarks')->insert([['text' => 'a', 'about_id' => 1], ['text' => 'a', 'about_id' => 2], ['text' => 'a', 'about_id' => 2], ['text' => null, 'about_id' => 1]]);
    $once = DB::table('remarks')->distinct();

    expect($once->clone()->orderBy('text')->pluck('text')->all())->toBe(['a', null])
        ->and($once->clone()->count('text'))->toBe(1)
        ->and($once->clone()->count())->toBe(4)
        ->and($once->clone()->select('text', 'about_id')->orderBy('about_id')->orderBy('text')->pluck('text')->all())->toBe(['a', null, 'a'])
        ->and($once->clone()->select(['text', 'about_id'])->get())->toHaveCount(3)
        ->and($once->clone()->get(['text']))->toHaveCount(2)
        ->and(Remark::distinct()->whereNotNull('text')->pluck('text')->all())->toBe(['a']);
});

it('reads again a model without a row', function () {
    drafts(['one' => 1]);
    $label = Label::create(['name' => 'a']);
    $label->delete();
    $taken = (new Draft)->forceFill(['id' => Draft::value('id')]);
    $gone = Label::create(['name' => 'b']);
    Label::where('name', 'b')->delete();

    expect($label->refresh())->toBe($label)
        ->and($label->fresh())->toBeNull()
        ->and($label->fresh('drafts'))->toBeNull()
        ->and($taken->fresh())->toBeNull()
        ->and($gone->fresh())->toBeNull();
    $this->assertModelMissing($label);
});
