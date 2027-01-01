<?php

// What a test asks of PHP and of Laravel themselves, besides the application.
use App\Models\User;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Password;

it('keeps the token of a broker by its name', function () {
    $user = User::factory()->create();
    $token = Password::broker('users')->createToken($user);
    $tokens = Password::broker('users')->getRepository();

    expect($tokens->exists($user, $token))->toBeTrue()
        ->and($tokens->exists($user, 'another'))->toBeFalse()
        ->and($tokens->exists(User::factory()->create(), $token))->toBeFalse();

    $this->travel(61)->minutes();

    expect(Password::broker()->getRepository()->exists($user, $token))->toBeFalse();
});

it('hears what the application writes to its log', function () {
    $user = User::factory()->create();
    Log::shouldReceive('info')->andReturnNull();
    Log::shouldReceive('warning')->once()->with('The account is late.', Mockery::on(fn (array $context): bool => $context['id'] === $user->id));

    $this->postJson("/api/accounts/{$user->id}/warn")->assertOk();
});

it('hears what the test writes to the log', function () {
    Log::shouldReceive('error')->twice()->withArgs(fn (string $message, array $context = []): bool => $message === 'Broken.');

    Log::error('Broken.');
    Log::error('Broken.', ['by' => 'the test']);
});

it('asks what a log does not get', function () {
    Log::shouldReceive('warning')->never();

    $this->getJson('/api/accounts')->assertOk();
});

it('reads and writes the environment of the process', function () {
    putenv('NAME_OF_THIS_TEST=one');
    expect(getenv('NAME_OF_THIS_TEST'))->toBe('one');

    putenv('NAME_OF_THIS_TEST');
    expect(getenv('NAME_OF_THIS_TEST'))->toBeFalse();
});

it('lists a folder of its own', function () {
    $folder = sys_get_temp_dir().'/listed-'.uniqid();
    mkdir($folder);
    file_put_contents($folder.'/b.txt', 'b');
    file_put_contents($folder.'/a.txt', 'a');
    chmod($folder.'/a.txt', 0600);

    expect(scandir($folder))->toBe(['.', '..', 'a.txt', 'b.txt'])
        ->and(array_values(array_diff(scandir($folder, SCANDIR_SORT_DESCENDING), ['.', '..'])))->toBe(['b.txt', 'a.txt'])
        ->and(is_readable($folder.'/a.txt'))->toBeTrue()
        ->and(strip_tags('<p>Say <b>hello</b></p>'))->toBe('Say hello');

    unlink($folder.'/a.txt');
    unlink($folder.'/b.txt');
    rmdir($folder);
});

it('counts and adds up in groups', function () {
    User::factory()->count(2)->create(['name' => 'Ann']);
    $bob = User::factory()->create(['name' => 'Bob']);

    $byName = User::query()->selectRaw('users.name, count(*) as total')->groupBy('users.name')->orderBy('name')->pluck('total', 'name');
    $several = DB::table('users')->selectRaw('name, sum(id) as added, count(*) as total')->groupBy('name')->havingRaw('count(*) > ?', [1])->get();

    expect($byName->all())->toBe(['Ann' => 2, 'Bob' => 1])
        ->and($several)->toHaveCount(1)
        ->and($several[0]->name)->toBe('Ann')
        ->and($several[0]->total)->toBe(2)
        ->and($several[0]->added)->toBeString()
        ->and(DB::table('users')->selectRaw('sum(id) as added')->where('name', 'Bob')->first()->added)->toBe((string) $bob->id);
});

it('runs what it leaves for the end', function () {
    $manager = DB::getFacadeRoot();
    $this->beforeApplicationDestroyed(fn () => DB::swap($manager));
    $this->beforeApplicationDestroyed(function () {
        expect(app()->environment())->toBe('testing');
    });

    expect(User::factory()->create()->exists)->toBeTrue();
});

it('asks for a facade again, and keeps the language of the dates', function () {
    Illuminate\Support\Facades\Facade::clearResolvedInstance('db');
    $locale = Carbon\Carbon::getLocale();
    Carbon\Carbon::setLocale($locale);

    expect($locale)->toBe(app()->getLocale())
        ->and(DB::table('users')->count())->toBe(0);
});
