<?php
// Each of them has to fail, on both engines.
use Illuminate\Support\Facades\DB;

it('takes a user who changed for another',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    DB::table('users')->update(['email'=>'other@example.test']);
    $screen->refresh()->assertSee('Hello member@example.test');
});
it('keeps the session of a user who is gone',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    DB::table('users')->delete();
    $screen->refresh()->assertSee('Hello');
});
it('takes the session of another case',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsStranger($screen);
    $screen->assertDontSee('Nothing says this');
});
it('signs in somebody who does not exist',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'nobody@example.test');
    $screen->assertDontSee('Nothing says this');
});
it('opens the row of another identifier',function(){
    $id=DB::table('notes')->insertGetId(['text'=>'Bread']);
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    DB::table('notes')->delete();
    $screen->refresh()->assertVisible('#row-'.$id);
});
it('has more than an identifier in a selector',function(){
    DB::table('notes')->insert(['text'=>'Bread h1']);
    $name=DB::table('notes')->value('text');
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    $screen->assertVisible('#row-'.$name);
});
