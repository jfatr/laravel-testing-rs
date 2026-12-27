<?php
use App\Account;
dataset('names',['first'=>['Alice'],'second'=>['Bob']]);
beforeEach(function(){ $this->user = Account::factory()->create(); });
afterEach(function(){ $this->user->delete(); });
describe('accounts',function(){
    it('shows',function(string $name){
        $this->user->update(['name'=>$name]);
        $screen = visit('/account');
        expect($screen->text('#name'))->toBe($name)->and(Account::query()->count())->toBe(1);
        $screen->assertSee($this->user->name);
        expect($this->user->fresh()->name)->toBe('seen');
    })->with('names');
});
