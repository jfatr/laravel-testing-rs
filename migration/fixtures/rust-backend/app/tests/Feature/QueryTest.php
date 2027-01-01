<?php

use App\Models\Meter;
use App\Models\Probe;
use App\Models\Reading;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletingScope;
use Illuminate\Database\Query\Builder as Rows;
use Illuminate\Support\Facades\DB;

/** A reading of a meter or of its probe. */
function readingOf(Model $owner, string $label, array $more = []): Reading
{
    $meter = $owner instanceof Probe ? $owner->meter_id : $owner->id;

    return Reading::create([
        'meter_id' => $meter, 'probe_id' => Probe::firstOrCreate(['meter_id' => $meter])->id, 'owner_id' => $owner->id, 'owner_type' => $owner::class,
        'label' => $label, 'kind' => 'paid', 'score' => 1, ...$more,
    ]);
}

it('asks for the rows whose owner of several types has something', function () {
    $first = Meter::create(['name' => 'first']);
    $second = Meter::create(['name' => 'second']);
    // Its key is that of a meter too.
    $probe = Probe::create(['id' => $second->id, 'meter_id' => $first->id]);
    readingOf($first, 'of the first');
    readingOf($second, 'of the second', ['score' => 5]);
    readingOf($probe, 'of the probe');
    $labels = fn (Builder $query) => $query->orderBy('id')->pluck('label')->all();
    $named = fn (Builder $query, string $type) => $type === Meter::class ? $query->where('name', 'second') : $query->whereNotNull('meter_id');

    expect($labels(Reading::whereHasMorph('owner', [Meter::class], fn (Builder $meter) => $meter->where('name', 'first'))))->toBe(['of the first'])
        ->and($labels(Reading::whereHasMorph('owner', Probe::class)))->toBe(['of the probe'])
        ->and($labels(Reading::whereHasMorph('owner', [Meter::class, Probe::class], $named)))->toBe(['of the second', 'of the probe'])
        ->and($labels(Reading::whereHasMorph('owner', [Meter::class, Probe::class], $named)->where('score', '<', 5)))->toBe(['of the probe'])
        ->and($labels(Reading::whereDoesntHaveMorph('owner', [Meter::class], fn (Builder $meter) => $meter->where('name', 'first'))))->toBe(['of the second'])
        ->and($labels(Reading::where('score', 5)->orWhereHasMorph('owner', Probe::class)))->toBe(['of the second', 'of the probe'])
        ->and($labels(Reading::whereMorphRelation('owner', Meter::class, 'name', 'second')))->toBe(['of the second']);
});

it('asks another table for the rows of a query, in a function', function () {
    $first = Meter::create(['name' => 'first']);
    $second = Meter::create(['name' => 'second']);
    readingOf($first, 'one', ['score' => 3]);
    readingOf($first, 'two', ['score' => 8]);
    readingOf($second, 'three', ['score' => 2]);

    $names = fn (Builder $query) => $query->orderBy('id')->pluck('name')->all();
    expect($names(Meter::whereExists(fn (Rows $rows) => $rows->select(DB::raw(1))->from('readings')->whereColumn('readings.meter_id', 'meters.id')->where('score', '>', 5))))->toBe(['first'])
        ->and($names(Meter::whereNotExists(function (Rows $rows) {
            $rows->from('readings')->whereColumn('meter_id', 'meters.id')->where('score', '>', 5);
        })))->toBe(['second'])
        ->and($names(Meter::where('name', 'none')->orWhereExists(fn (Rows $rows) => $rows->from('readings')->whereColumn('meter_id', 'meters.id')->where('label', 'three'))))->toBe(['second'])
        ->and($names(Meter::whereIn('id', fn (Rows $rows) => $rows->select('meter_id')->from('readings')->where('score', 2))))->toBe(['second'])
        ->and($names(Meter::whereNotIn('id', fn (Rows $rows) => $rows->select('readings.meter_id')->from('readings')->where('score', 2))))->toBe(['first']);
});

it('asks for the rows of its own table under another name', function () {
    $meter = Meter::create(['name' => 'first']);
    readingOf($meter, 'low', ['score' => 3]);
    readingOf($meter, 'high', ['score' => 8]);
    readingOf($meter, 'alone', ['score' => 1, 'kind' => 'free']);

    $highest = Reading::where(function (Builder $query) {
        $query->where('score', '>', 100)->orWhereNotExists(function (Rows $others) {
            $others->select(DB::raw(1))->from('readings as others')
                ->whereColumn('others.kind', 'readings.kind')
                ->whereColumn('others.score', '>', 'readings.score')
                ->whereBetween('others.score', [2, 50]);
        });
    });

    expect($highest->orderBy('id')->pluck('label')->all())->toBe(['high', 'alone'])
        ->and(DB::table('readings')->from('readings as r')->where('r.score', '>', 2)->orderBy('r.score')->pluck('label')->all())->toBe(['low', 'high'])
        ->and(DB::table('readings', 'r')->selectRaw('r.label as name')->selectRaw('r.score * 2 as twice')->where('r.score', '>', 2)->orderBy('score')->pluck('twice', 'name')->all())->toBe(['low' => 6, 'high' => 16])
        ->and(DB::connection()->table('readings', 'r')->selectRaw('r.label as name')->selectRaw('row_to_json(r, true)::text as row')->where('score', 8)->pluck('row', 'name')->keys()->all())->toBe(['high'])
        ->and(DB::table('readings', 'r')->selectRaw('row_to_json(r, true)::text as row')->where('score', 8)->value('row'))->toContain('"label":"high"');
});

it('leaves out the first rows of a query', function () {
    foreach (['a', 'b', 'c', 'd'] as $name) {
        Meter::create(['name' => $name]);
    }

    expect(Meter::orderBy('name')->skip(1)->take(2)->pluck('name')->all())->toBe(['b', 'c'])
        ->and(Meter::orderBy('name')->offset(3)->get()->pluck('name')->all())->toBe(['d'])
        ->and(Meter::orderByDesc('name')->skip(1)->first()->name)->toBe('c')
        ->and(Meter::orderBy('name')->forPage(2, 3)->pluck('name')->all())->toBe(['d'])
        ->and(Meter::orderBy('name')->skip(0)->count())->toBe(4);
});

it('says what a query and a model are of', function () {
    $meter = Meter::create(['name' => 'first']);
    $reading = readingOf($meter, 'one');

    expect(Meter::query()->getModel())->toBeInstanceOf(Meter::class)
        ->and(Meter::where('id', 1)->getModel()->getTable())->toBe('meters')
        ->and(Meter::query()->getModel()->qualifyColumn('name'))->toBe('meters.name')
        ->and(Meter::query()->qualifyColumn('other.name'))->toBe('other.name')
        ->and($meter->getQualifiedKeyName())->toBe('meters.id')
        ->and(Meter::query()->getConnection()->transaction(fn () => Meter::count()))->toBe(1)
        ->and($reading->replaced()->getRelated())->toBeInstanceOf(Reading::class)
        ->and($reading->replaced()->getForeignKeyName())->toBe('replaced_id')
        ->and($meter->allReadings()->getRelated()->getTable())->toBe('readings')
        ->and(Reading::hasGlobalScope(new SoftDeletingScope))->toBeTrue()
        ->and($reading->load('owner')->getRelation('owner')->is($meter))->toBeTrue();

    Reading::clearBootedModels();
    $reading->delete();
    expect(Reading::count())->toBe(0);
});

it('finds, makes and removes the rows of a table', function () {
    [$first, $second] = [Meter::createQuietly(['name' => 'first']), Meter::create(['name' => 'second'])];

    expect(Meter::findMany([$first->id, $second->id])->pluck('name')->sort()->values()->all())->toBe(['first', 'second'])
        ->and(Meter::findMany([]))->toHaveCount(0)
        ->and(Meter::query()->WhereNotIn('id', [$first->id])->value('name'))->toBe('second');

    DB::table('notices')->insert([['title' => '{"tags": ["new", "red"]}'], ['title' => '{"tags": ["old"]}']]);
    expect(DB::table('notices')->whereJsonContains('title->tags', 'red')->count())->toBe(1)
        ->and(DB::table('notices')->whereJsonContains('title->tags', ['new', 'red'])->count())->toBe(1)
        ->and(DB::table('notices')->whereJsonDoesntContain('title->tags', 'red')->value('title'))->toBe('{"tags": ["old"]}');

    DB::table('notices')->truncate();
    expect(DB::table('notices')->count())->toBe(0)
        ->and(DB::table('notices')->insertGetId(['title' => '{}']))->toBe(1);
});

it('keeps the items of a class', function () {
    $meter = Meter::make(['name' => 'first']);
    $items = collect([$meter, new Reading, new Probe, 'text']);

    expect($items->whereInstanceOf(Meter::class)->all())->toBe([$meter])
        ->and($items->whereInstanceOf([Reading::class, Probe::class])->keys()->all())->toBe([1, 2])
        ->and(collect(['a' => ['b' => 1, 'c' => 2]])->replaceRecursive(['a' => ['c' => 3]])->all())->toBe(['a' => ['b' => 1, 'c' => 3]]);
});
