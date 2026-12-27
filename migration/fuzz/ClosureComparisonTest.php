<?php

use App\Fz\Jobs;

test('closure locals', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect($f)->toEqual($g);
});
test('closure arrays', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect([[$f]])->toEqual([[$g]]);
});

test('toContainEqual', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect([$f])->toContainEqual($g);
});
test('toMatchObject', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect(new Jobs($f))->toMatchObject(["task"=>$g]);
});
test('toHaveProperty', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect(new Jobs($f))->toHaveProperty("task",$g);
});
test('toHaveProperties', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect(new Jobs($f))->toHaveProperties(["task"=>$g]);
});
test('toMatchArray', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect(["task"=>$f])->toMatchArray(["task"=>$g]);
});
test('assertEquals', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    $this->assertEquals($g,$f);
});
test('assertNotEquals', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    $this->assertNotEquals($g,$f);
});
test('mixed', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect(Jobs::make())->toEqual($g);
});
test('explicit equality constraint', function () {
    $f = fn () => 1;
    $g = fn () => 2;
    expect($f)->toMatchConstraint(new \PHPUnit\Framework\Constraint\IsEqual($g));
});
