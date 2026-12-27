<?php

function panelRecord(bool $removed): \App\Enums\PanelRecord
{
    return new \App\Enums\PanelRecord($removed);
}

expect()->extend('toBeRemoved', function (): object {
    expect($this->value->trashed())->toBeTrue('Expected a removed record');
    return $this;
});

function showPanel(\Tests\Pages\BrowserPanel $view, string $selector): int
{
    $view->clickControl($selector);
    return $view->waitForBackend(fn (): int => 7, 'visible panel', 1.0);
}

function buttonText($screen): string
{
    return $screen->script('document.querySelector("button").textContent');
}

function waitForButton(\Pest\Browser\Api\PendingAwaitablePage $tab, float $seconds=2.0): string
{
    $deadline=microtime(true)+$seconds;
    do {
        $text=$tab->script('window.attempts++; window.attempts===1 ? "" : "ready"');
        if ($text==='ready') return $text;
        $tab->wait(0.02);
    } while (microtime(true)<$deadline);
    throw new RuntimeException('Button timeout');
}

function waitForReadyRow(\Pest\Browser\Api\PendingAwaitablePage $tab, float $seconds=2.0): array
{
    $deadline=microtime(true)+$seconds;
    do {
        $rows=$tab->script('window.attempts++; window.attempts===1 ? [] : [{ready:true, count:0}]');
        if (($rows[0]['ready'] ?? false)===true) return (array)$rows[0];
        $tab->wait(0.02);
    } while (microtime(true)<$deadline);
    throw new RuntimeException('Row timeout');
}
