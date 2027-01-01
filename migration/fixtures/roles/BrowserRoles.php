<?php
// Tests that sign in as one or several roles. All of them pass.
it('signs a member in through the form',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'ada@example.test',['reports']);
    $screen->assertSee('Hello ada@example.test')->assertSee('Reports')->assertDontSee('Invoices');
});
it('signs an editor in with a request that shares the cookies',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsEditor($screen);
    $screen->assertSee('Hello ivo@example.test')->navigate($this->frontendUrl('/panel'))->assertSee('editor');
});
it('signs an admin in with the cookie of the application',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsAdmin('root@example.test',$screen);
    $screen->navigate($this->frontendUrl('/admin'))->assertSee('Users')->assertSee('Eva');
});
it('forbids a member what only an admin sees',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    $screen->navigate($this->frontendUrl('/admin'))->assertSee('Forbidden')->assertDontSee('Users');
});
it('changes from one role to another',function(){
    $screen = visit($this->frontendUrl('/open'));
    // Another email than the case whose session ends: an adapter can share a session between cases.
    $this->browsingAsMember($screen,'ada@example.test',['invoices']);
    $screen->assertSee('Invoices')->navigate($this->frontendUrl('/admin'))->assertSee('Forbidden');
    $this->browsingAsAdmin('root@example.test',$screen);
    $screen->assertDontSee('Invoices')->navigate($this->frontendUrl('/admin'))->assertSee('Users');
});
it('goes back to a role whose session it kept',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'ada@example.test',['reports']);
    $this->browsingAsEditor($screen);
    $screen->assertSee('editor');
    $this->browsingAsMember($screen,'ada@example.test',['reports']);
    $screen->assertSee('Reports')->assertSeeIn('#theme','member')->navigate($this->frontendUrl('/admin'))->assertSee('Forbidden');
});
it('signs in again when the session that it kept ended',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'eva@example.test',['invoices']);
    $screen->navigate($this->frontendUrl('/expire'))->assertSee('Expired')->navigate($this->frontendUrl('/panel'))->assertSee('Password');
    $this->browsingAsMember($screen,'eva@example.test',['invoices']);
    $screen->assertSee('Hello eva@example.test')->assertSee('Invoices');
});
it('reads the account of the role',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'ada@example.test',['reports']);
    expect($this->frontendSession($screen)['kind'] ?? null)->toBe('member');
    $account=$this->frontendAccount($screen);
    expect($account['email'])->toBe('ada@example.test');
    $this->browsingAsAdmin('root@example.test',$screen);
    expect($this->frontendSession($screen)['kind'] ?? null)->toBe('admin');
});
