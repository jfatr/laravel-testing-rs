<?php

use App\Models\Letter;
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

it('reads a language without a text', function () {
    $letter = Letter::create(['title' => ['fr' => 'Salut', 'de' => '']])->fresh();

    expect($letter->title)->toBe('')
        ->and($letter->getTranslation('title', 'de'))->toBe('')
        ->and($letter->getTranslation('title', 'es', false))->toBe('')
        ->and(Letter::create(['owner_id' => null])->fresh()->title)->toBeNull();
});

it('reads a text with the marks of its direction', function () {
    expect(__('quota.up_to', ['count' => 3]))->toBe("Hasta \u{2068}3\u{2069} cuentas");
});
