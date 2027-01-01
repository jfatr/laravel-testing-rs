<?php

use App\Models\Dial;
use App\Models\Meter;
use App\Models\Probe;
use App\Models\Reading;

/** A meter with ties, nulls and a deleted one, another with only nulls, and those of only a deleted one and of none. */
function meters(): void
{
    $rows = [
        'A' => [
            ['one', 'paid', 5, '2026-01-03'], ['two', 'free', 9, '2026-01-02'], ['three', 'free', 9, '2026-01-02'], ['four', 'paid', 7, null],
            ['five', 'paid', null, '2026-01-01'], ['six', 'paid', 99, '2026-02-01', true], ['seven', 'paid', 5, '2026-01-04'],
            ['eight', 'free', 9, '2026-01-04'], ['nine', 'free', 1, '2026-01-01'],
        ],
        'B' => [['ten', 'paid', null, null], ['eleven', 'free', null, null]],
        'C' => [['twelve', 'free', 3, '2026-01-01', true]],
        'D' => [],
    ];
    foreach ($rows as $name => $readings) {
        $meter = Meter::create(['name' => $name]);
        foreach ($readings as $row) {
            [$label, $kind, $score, $day] = $row;
            $reading = Reading::create([
                'meter_id' => $meter->id, 'probe_id' => Probe::create(['meter_id' => $meter->id])->id, 'owner_id' => $meter->id, 'owner_type' => Meter::class,
                'label' => $label, 'kind' => $kind, 'score' => $score, 'taken_on' => $day,
            ]);
            if ($row[4] ?? false) {
                $reading->delete();
            }
        }
    }
}

it('finds the one of many of each model', function (string $relation, array $labels) {
    meters();
    $meters = Meter::orderBy('id')->get();
    $read = $meters->map(fn (Meter $meter) => $meter->{$relation}?->label)->all();
    $eager = Meter::with($relation)->orderBy('id')->get()->map(fn (Meter $meter) => $meter->{$relation}?->label)->all();
    $counts = $meters->map(fn (Meter $meter) => $meter->{$relation}()->count())->all();
    $having = Meter::has($relation)->orderBy('id')->pluck('name')->all();

    expect($read)->toBe($labels)
        ->and($eager)->toBe($labels)
        ->and($counts)->toBe(array_map(fn (?string $label) => $label === null ? 0 : 1, $labels))
        ->and($having)->toBe(array_values(array_filter(['A', 'B', 'C', 'D'], fn (string $name) => $labels[ord($name) - 65] !== null)));
})->with([
    'the last of those that tie' => ['topReading', ['eight', null, null, null]],
    'the first one' => ['lowReading', ['nine', null, null, null]],
    'the last day' => ['latestReading', ['eight', null, null, null]],
    'the first of two columns' => ['oldestReading', ['nine', null, null, null]],
    'columns with ends of their own' => ['dearReading', ['three', null, null, null]],
    'a function' => ['topPaidReading', ['seven', null, null, null]],
    'a condition after it' => ['topIfPaid', [null, null, null, null]],
    'with the deleted' => ['topOfAll', ['six', null, 'twelve', null]],
    'only the deleted' => ['topDeleted', ['six', null, 'twelve', null]],
    'polymorphic' => ['topOwned', ['eight', null, null, null]],
    'through another' => ['probeReading', ['nine', 'eleven', null, null]],
]);

it('asks for the one of many with a condition', function () {
    meters();
    $names = fn ($query) => $query->orderBy('id')->pluck('name')->all();

    expect($names(Meter::whereHas('topReading', fn ($query) => $query->where('kind', 'free'))))->toBe(['A'])
        ->and($names(Meter::whereHas('topReading', fn ($query) => $query->where('score', '<', 9))))->toBe([])
        ->and($names(Meter::whereRelation('topOfAll', 'score', '>', 5)))->toBe(['A'])
        ->and($names(Meter::whereDoesntHave('probeReading')))->toBe(['C', 'D'])
        ->and(Meter::withCount('topDeleted')->orderBy('id')->pluck('top_deleted_count')->all())->toBe([1, 0, 1, 0])
        ->and(Meter::first()->topReading()->where('kind', 'paid')->exists())->toBeFalse()
        ->and(Meter::with(['topReading' => fn ($query) => $query->where('kind', 'paid')])->first()->topReading)->toBeNull()
        ->and(Dial::first()->newestReading->label)->toBe('nine');
});

it('has the deleted rows of a relation that asks for them', function () {
    meters();
    $deleted = Reading::onlyTrashed()->where('label', 'six')->first();
    $reading = Reading::where('label', 'one')->first();
    $reading->update(['replaced_id' => $deleted->id]);

    expect($reading->replaced->label)->toBe('six')
        ->and($reading->replaced()->exists())->toBeTrue()
        ->and(Reading::whereHas('replaced')->pluck('label')->all())->toBe(['one'])
        ->and(Meter::first()->allReadings()->orderBy('id')->pluck('label')->all())->toBe(['one', 'two', 'three', 'four', 'six', 'seven', 'eight'])
        ->and(Meter::withCount('allReadings')->orderBy('id')->pluck('all_readings_count')->all())->toBe([7, 0, 1, 0]);
});

it('finds the one of many in its own table', function () {
    meters();
    $one = Reading::where('label', 'one')->first();
    Reading::whereIn('label', ['two', 'four'])->update(['replaced_id' => $one->id]);
    Reading::withTrashed()->where('label', 'six')->update(['replaced_id' => $one->id]);
    $labels = fn ($query) => $query->orderBy('id')->pluck('label')->all();

    expect($one->replacement->label)->toBe('four')
        ->and($labels(Reading::has('replacement')))->toBe(['one'])
        ->and($labels(Reading::whereHas('replacement', fn ($query) => $query->where('kind', 'paid'))))->toBe(['one'])
        ->and($labels(Reading::whereHas('replacement', fn ($query) => $query->where('kind', 'free'))))->toBe([])
        ->and(Reading::withCount('replacement')->where('meter_id', $one->meter_id)->orderBy('id')->pluck('replacement_count')->all())->toBe([1, 0, 0, 0, 0, 0, 0, 0]);
});
