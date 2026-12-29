<?php
use App\Member;

beforeEach(function () {
    $this->guest=new Member('Ivo');
    $this->roles[]='reader';
});

it('gives a protected member to a protected method', function () {
    $this->actingAs($this->member);
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML="<p>Hello Ada the reader!</p>"; true');
    $page->assertSee($this->greeting());
    expect($this->member->nickname)->toBe('Ada the reader');
});

it('writes and counts', function () {
    $this->visits=4;
    $this->visits++;
    $this->member=new Member('Eva');
    $this->member->nickname='E';
    $this->roles['main']='admin';
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML="<p>Eva 5 E admin</p>"; true');
    $page->assertSee("{$this->member->name} {$this->visits} {$this->member->nickname} {$this->roles['main']}");
    expect($this->roles[1])->toBe('reader');
});

it('reads what can be null', function () {
    $name=$this->guest?->name;
    $this->guest=null;
    $none=$this->guest?->name ?? 'nobody';
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML="<p>Ivo, nobody</p>"; true');
    $page->assertSee($name.', '.$none);
    expect(isset($this->guest))->toBeFalse();
    expect(empty($this->roles))->toBeFalse();
});

it('reaches the private members of its traits', function () {
    $this->jot('one');
    $count=$this->jot('two');
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML="<p>2 two</p>"; true');
    $page->assertSee($count.' '.$this->notes[1]);
});

it('takes them in closures', function () {
    $sign=fn (string $end): string => $this->greeting($end).$this->visits;
    $this->actingAs($this->guest,'author');
    $this->member=$this->guest;
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML="<p>Hello Ivo the author?1</p>"; true');
    $page->assertSee($sign('?'));
});
