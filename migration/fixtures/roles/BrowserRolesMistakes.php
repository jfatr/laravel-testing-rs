<?php
// Tests that sign in, and have to fail on every engine.
it('gives a member the page of an admin',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    $screen->navigate($this->frontendUrl('/admin'))->assertSee('Users');
});
it('keeps an admin after changing to a member',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsAdmin('root@example.test',$screen);
    $this->browsingAsMember($screen);
    $screen->navigate($this->frontendUrl('/admin'))->assertSee('Users');
});
it('takes a session that ended',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsEditor($screen);
    $screen->navigate($this->frontendUrl('/expire'))->navigate($this->frontendUrl('/panel'))->assertSee('Hello ivo@example.test');
});
it('takes the session of another case',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsStranger($screen);
    // True on any page: only the sign-in can fail.
    $screen->assertDontSee('Nothing says this');
});
it('takes a user of another role',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsEditor($screen,'ada@example.test');
    // True on any page: only the sign-in can fail.
    $screen->assertDontSee('Nothing says this');
});
it('signs in a user who does not exist',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'nobody@example.test');
    // True on any page: only the sign-in can fail.
    $screen->assertDontSee('Nothing says this');
});
it('signs in as a role that the adapter does not have',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsAuditor($screen);
    // True on any page: only the sign-in can fail.
    $screen->assertDontSee('Nothing says this');
});
it('gives a member the links of another',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'ada@example.test',['reports']);
    $this->browsingAsMember($screen,'eva@example.test',['invoices']);
    $screen->assertSee('Reports');
});
it('reads the kind of the role before',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    $this->browsingAsAdmin('root@example.test',$screen);
    expect($this->frontendSession($screen)['kind'] ?? null)->toBe('member');
});
it('opens the panel without a role',function(){
    $screen = visit($this->frontendUrl('/panel'));
    $screen->assertSee('Hello');
});
