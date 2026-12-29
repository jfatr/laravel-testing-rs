<?php
// Sign-ins with a user that may be left out. All of them pass.
use App\Models\User;

it('signs in the default user of the method', function () {
    $page = visit('/');
    $this->signInThrough($page);
    $page->assertSee('Hello member@example.test')->assertSeeIn('#role', 'member');
    expect(User::query()->count())->toBe(1);
});
it('signs in the user of the test', function () {
    $user = $this->admin();
    $page = visit('/');
    $this->signInThrough($page, $user)->assertSeeIn('#role', 'admin');
    expect(User::query()->count())->toBe(1);
});
it('signs in the default user that the names say', function () {
    $page = visit('/');
    $user = $this->enterAs($page, null);
    expect($user->role)->toBe('admin');
    $page->assertSee('Hello '.$user->email)->assertSeeIn('#role', 'admin');
});
it('signs in with the page that it opens', function () {
    $page = $this->signInThrough(user: $this->member('ana@example.test'), page: visit('/'));
    $page->assertSee('Hello ana@example.test');
});
it('signs in through a method that the adapter does not have', function () {
    $page = visit('/');
    $user = $this->enterSlowly($page);
    $page->assertSee('Hello slow@example.test');
    expect($user->email)->toBe('slow@example.test');
});
it('is another browser in a second visit', function () {
    $page = visit('/');
    $this->signInThrough($page);
    $page->assertSee('Hello');
    $other = visit('/visits');
    $other->assertSee('New browser');
    $other->navigate('/visits')->assertSee('Known browser');
});
it('signs in and looks in one method', function () {
    expect($this->signsAndSees(visit('/'), $this->member()))->toBe('member');
});
it('signs in and looks in the same method', function () {
    expect($this->signsAndSees(visit('/'), $this->admin()))->toBe('admin');
});
it('looks in the same method with two pages', function () {
    $user = $this->admin();
    $page = visit('/');
    $this->signsAndSees($page, $user);
    $other = visit('/visits');
    $other->assertSee('New browser');
});
