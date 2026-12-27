<?php
declare(strict_types=1);
beforeEach(function(){ $this->amount = 2; });
describe('numbers', function(){
    it('sums', function(int $n): void {
        $x = $this->amount + $n;
        expect($x)->toBe(4)->and($x)->not->toBe(3);
        expect($x > 0)->toBeTrue();
        expect([$x])->toHaveCount(1);
    })->with([2]);
});
it('second',function(){
   expect(false)->toBeFalse();
   expect(null)->toBeNull();
   expect('abc')->toBe('abc');
});
it('preserves fallback',function(){
    $a = new stdClass;
    expect($a)->toBe($a)->and([2])->toBe([2]);
    $fake = new class {
        public function assertStatus(int $n): self { expect($n)->toBe(201); return $this; }
    };
    $fake->assertStatus(201);
});
it('propagates exceptions', function(){
    throw new DomainException('expected');
})->throws(DomainException::class);
it('tests collections',function(){
    expect([1, 2])->toContain(2)->and('abc')->toContain('bc');
    expect('0')->toBeEmpty()->and(3)->toBeGreaterThan(2);
    expect(['x'])->not->toContain('y');
});
it('checks exceptions and keys',function(){
    expect(fn()=>throw new DomainException('expected'))->toThrow(LogicException::class);
    expect(['x'=>null])->toHaveKey('x');
    expect(new DomainException)->toBeInstanceOf(Throwable::class);
    expect(1)->toEqual(1);
});
it('runs branches',function(){
    foreach ([1,2,3] as $i) {
        if ($i === 2) expect($i)->toBe(2);
        else expect($i)->not->toBe(2);
    }
});
it('evaluates strings and exception messages',function(){
    $this->assertStringContainsString('ñ','España');
    $this->assertStringNotContainsString('z','España');
    expect(fn()=>throw new DomainException('the expected message'))->toThrow(LogicException::class,'expected');
});
