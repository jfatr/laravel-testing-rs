<?php

uses(Tests\TestCase::class, Illuminate\Foundation\Testing\RefreshDatabase::class)->in('Feature');

uses()
    ->beforeEach(function () {
        $this->opened = [...($this->opened ?? []), 'Feature'];
    })
    ->in('Feature');

// Of no file here.
uses()->beforeEach(fn () => $this->opened = ['Featured'])->in('Featured');
