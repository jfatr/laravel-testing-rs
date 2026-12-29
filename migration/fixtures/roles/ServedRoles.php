<?php
// Each case serves its own application, and signs in there with the user that it made.
use Illuminate\Support\Facades\DB;

it('signs in the user of its own transaction',function(){
    $screen = visit($this->frontendUrl('/open'));
    $user=$this->browsingAsMember($screen);
    expect($user->email)->toBe('member@example.test');
    $screen->assertSee('Hello member@example.test');
    expect(DB::table('users')->count())->toBe(1);
});
it('finds nobody of the case before',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsAdmin(null,$screen);
    $screen->assertSee('Hello admin@example.test');
    expect(DB::table('users')->count())->toBe(1);
});
it('sees what the test changes while it is signed in',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsEditor($screen,'ivo@example.test');
    DB::table('users')->update(['role'=>'reviewer']);
    $screen->refresh()->assertSee('reviewer')->assertSee('Hello ivo@example.test');
});
it('changes from one user to another',function(){
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen,'ada@example.test');
    $this->browsingAsAdmin('root@example.test',$screen);
    $screen->assertSee('Hello root@example.test')->assertDontSee('ada@example.test');
    expect(DB::table('users')->count())->toBe(2);
});
it('reads each row that it made',function(){
    foreach (['Bread','Milk'] as $text) DB::table('notes')->insert(['text'=>$text]);
    $notes=DB::table('notes')->get();
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    foreach ($notes as $note) $screen->assertSee($note->text);
});
it('opens the row of an identifier',function(){
    $first=DB::table('notes')->insertGetId(['text'=>'Bread']);
    $second=DB::table('notes')->insertGetId(['text'=>'Milk']);
    $screen = visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    $screen->click('#row-'.$second.' button')->assertSee('Read')->assertVisible('#row-'.$first.' button')->assertMissing('#row-'.$second.' button');
});
