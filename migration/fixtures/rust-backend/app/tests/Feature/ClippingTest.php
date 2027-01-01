<?php

use App\Models\Clippings\Clipping;
use App\Models\Clippings\Referenced;
use App\Models\Clippings\Source;
use App\Models\Draft;
use App\Models\Pass;
use Illuminate\Foundation\Testing\RefreshDatabase;

uses(RefreshDatabase::class);

it('knows which models the database gives their key', function () {
    expect((new Draft)->getIncrementing())->toBeTrue();
    expect((new Referenced)->getIncrementing())->toBeTrue();
    expect((new Source)->getIncrementing())->toBeFalse();
    expect((new Pass)->getIncrementing())->toBeFalse();
});

it('finds the owner of a polymorphic relation by a key of any type', function () {
    $draft = Draft::create(['name' => 'one', 'pages' => 3]);
    $source = Source::create(['name' => 'press']);

    foreach ([$draft, $source] as $about) {
        $clipping = new Clipping(['text' => 'cut']);
        $clipping->about()->associate($about);
        $clipping->save();

        expect($clipping->refresh()->about_id)->toBe((string) $about->getKey());
        expect($clipping->about->is($about))->toBeTrue();
        expect(Clipping::query()->whereMorphedTo('about', $about)->count())->toBe(1);
        expect(Clipping::with('about')->find($clipping->id)->about->name)->toBe($about->name);
        $this->assertDatabaseHas('clippings', ['about_type' => $about::class, 'about_id' => $about->getKey()]);
    }
    expect($source->clippings()->create(['text' => 'more'])->about_id)->toBe($source->id);
    expect($source->clippings()->count())->toBe(2);
    expect(Clipping::query()->whereHasMorph('about', [Source::class], fn ($query) => $query->where('name', 'press'))->count())->toBe(2);
});
