<?php
// Each of these has to fail, in Pest and in Rust.
it('calls a method that does not exist', function () {
    $this->signOut($this->member);
    visit($this->base.'/')->assertSee('Submit');
});

it('reads a property that does not exist', function () {
    $page = visit($this->base.'/');
    $page->assertSee('Submit');
    expect($this->members)->toBeArray();
});

it('passes a property that does not exist', function () {
    $this->actingAs($this->members);
    visit($this->base.'/')->assertSee('Submit');
});

it('calls a private method of the parent', function () {
    $said=$this->whisper();
    $page = visit($this->base.'/');
    $page->assertSee('Submit');
    expect($said)->toBe('of the parent');
});

it('reads a private property of the parent', function () {
    $page = visit($this->base.'/');
    $page->assertSee('Submit');
    expect($this->secret)->toBe('of the parent');
});

it('reads a protected property of another class', function () {
    $pin=$this->member->pin;
    $page = visit($this->base.'/');
    $page->assertSee('Submit');
    expect($pin)->toBe(7);
});

it('writes what is only for reading', function () {
    $this->token='t-2';
    visit($this->base.'/')->assertSee('Submit');
});

it('gives a protected member another type', function () {
    $this->member='Ada';
    visit($this->base.'/')->assertSee('Submit');
});

it('compares with another value', function () {
    $this->visits=2;
    $page = visit($this->base.'/');
    $page->assertSee('Submit');
    expect($this->visits)->toBe(3);
});
