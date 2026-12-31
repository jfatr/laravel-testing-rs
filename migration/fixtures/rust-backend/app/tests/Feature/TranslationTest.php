<?php

use App\Models\Notice;
use App\Models\PlainNotice;
use App\Models\WrappedNotice;
use Illuminate\Foundation\Testing\RefreshDatabase;

uses(RefreshDatabase::class);

it('reads a column with a text for each language', function () {
    $notice = Notice::create(['title' => ['es' => 'Aviso', 'fr' => 'Avis']])->fresh();

    expect($notice->title)->toBe('Aviso')
        ->and($notice->getTranslation('title', 'fr'))->toBe('Avis')
        ->and($notice->getTranslations('title'))->toBe(['es' => 'Aviso', 'fr' => 'Avis']);
});

it('reads one whose columns another trait reads', function () {
    $notice = PlainNotice::create(['title' => ['es' => 'Aviso', 'fr' => 'Avis']])->fresh();

    expect($notice->title)->toBe(['es' => 'Aviso', 'fr' => 'Avis'])
        ->and($notice->getTranslation('title', 'es'))->toBe('Aviso')
        ->and($notice->getTranslation('title', 'fr'))->toBe('Avis')
        ->and($notice->getTranslations('title'))->toBe(['es' => 'Aviso', 'fr' => 'Avis']);

    $notice->update(['title' => 'Nota']);
    expect($notice->fresh()->title)->toBe(['es' => 'Nota', 'fr' => 'Avis']);
});

it('reads one with a method of its own that gives the text of the language', function () {
    $notice = WrappedNotice::create(['title' => ['es' => 'Aviso', 'fr' => 'Avis']])->fresh();

    expect($notice->title)->toBe('Aviso')
        ->and($notice->getTranslation('title', 'fr'))->toBe('Avis');
});
