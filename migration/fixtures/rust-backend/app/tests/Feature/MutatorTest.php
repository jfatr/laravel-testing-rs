<?php

use App\Models\Alias;
use App\Models\Vault;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

function keptAlias(Alias $alias): array
{
    return (array) DB::table('users')->where('id', $alias->id)->first(['name', 'email', 'password', 'remember_token']);
}

it('stores what the mutator of a column leaves', function () {
    $alias = Alias::create(['name' => ' ana ñ ', 'email' => 'Ana@Example.com']);

    expect($alias->name)->toBe('ANA Ñ')
        ->and($alias->email)->toBe('<ana@example.com>')
        ->and(keptAlias($alias))->toBe(['name' => 'ANA Ñ', 'email' => 'ana@example.com', 'password' => 'none', 'remember_token' => null]);
});

it('gives a mutator the text that a factory makes of a number', function () {
    $alias = Alias::factory()->create();
    $kept = keptAlias($alias);

    expect($kept['email'])->toMatch('/^[1-9][0-9]{8}$/')
        ->and($alias->email)->toBe("<{$kept['email']}>")
        ->and($kept['name'])->toBe(mb_strtoupper($kept['name']));
});

it('changes a column by its mutator each time that it is given', function () {
    $alias = Alias::create(['name' => 'ana', 'email' => 'ana@example.com']);
    $alias->name = ' eva';
    expect($alias->isDirty('name'))->toBeTrue();
    $alias->update(['email' => 'EVA@example.com']);
    expect(keptAlias($alias))->toMatchArray(['name' => 'EVA', 'email' => 'eva@example.com']);

    expect($alias->fill(['name' => 'Eva'])->isDirty())->toBeFalse();

    $alias->forceFill(['name' => null])->save();
    expect($alias->fresh()->name)->toBe('nobody');
});

it('lets a mutator write other columns', function () {
    $alias = Alias::create(['secret' => 'abc', 'name' => 'ana', 'email' => 'ana@example.com']);
    expect(keptAlias($alias))->toMatchArray(['name' => 'ANA', 'password' => 'cba', 'remember_token' => 'none']);

    $alias->secret = 'xyz';
    $alias->save();
    expect(keptAlias($alias))->toMatchArray(['password' => 'zyx', 'remember_token' => 'ANA']);
});

it('gives a mutator the type that it takes, as Laravel calls it', function () {
    $alias = Alias::create(['name' => 12, 'email' => 3]);
    expect(keptAlias($alias))->toMatchArray(['name' => '12', 'email' => '3']);

    $alias->name = true;
    expect($alias->name)->toBe('1');
});

it('leaves a query without the mutators', function () {
    $alias = Alias::create(['name' => 'ana', 'email' => 'ana@example.com']);
    Alias::query()->whereKey($alias->id)->update(['name' => 'low']);

    expect(keptAlias($alias)['name'])->toBe('low');
});

it('encrypts a column with its mutator', function () {
    $vault = Vault::create(['id' => 'a', 'payload' => '', 'last_activity' => 1, 'user_agent' => 'ñ secret']);
    $kept = DB::table('sessions')->where('id', 'a')->value('user_agent');

    expect($kept)->not->toContain('secret')
        ->and(Crypt::decryptString($kept))->toBe(serialize('ñ secret'))
        ->and($vault->user_agent)->toBe('ñ secret')
        ->and(Vault::find('a')->user_agent)->toBe('ñ secret');

    $vault->update(['user_agent' => null]);
    expect(DB::table('sessions')->where('id', 'a')->value('user_agent'))->toBeNull()
        ->and(Crypt::decrypt(Crypt::encrypt(['a' => 1, 'b' => [true, null]])))->toBe(['a' => 1, 'b' => [true, null]])
        ->and(Crypt::encrypt('plain', false))->not->toBe('plain')
        ->and(Crypt::decrypt(Crypt::encrypt('plain', false), false))->toBe('plain');
});
