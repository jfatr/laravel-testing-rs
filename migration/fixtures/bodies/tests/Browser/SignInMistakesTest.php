<?php
// Each of them has to fail, in Pest and in Rust.
use App\Models\User;

it('expects another default user', function () {
    $page = visit('/');
    $this->signInThrough($page);
    $page->assertSee('Hello admin@example.test');
});
it('expects the default user and gives another', function () {
    $page = visit('/');
    $this->signInThrough($page, $this->admin())->assertSeeIn('#role', 'member');
});
it('signs in a user who is gone', function () {
    $user = $this->member();
    User::query()->delete();
    $page = visit('/');
    $this->signInThrough($page, $user);
    $page->assertDontSee('Nothing says this');
});
it('expects no more users than its own', function () {
    $this->member('ana@example.test');
    $page = visit('/');
    $this->enterAs($page);
    expect(User::query()->count())->toBe(1);
});
it('takes the default of another method', function () {
    $page = visit('/');
    $user = $this->enterSlowly($page);
    expect($user->email)->toBe('member@example.test');
});
it('expects the same browser in a second visit', function () {
    $page = visit('/');
    $this->signInThrough($page);
    $page->assertSee('Hello');
    visit('/visits')->assertSee('Known browser');
});
