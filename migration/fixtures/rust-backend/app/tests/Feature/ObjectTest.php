<?php

use App\Jobs\RenameAccount;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Illuminate\Notifications\AnonymousNotifiable;
use Illuminate\Support\Facades\Facade;
use Illuminate\Support\Facades\Process;
use Illuminate\Support\Fluent;
use Laravel\Octane\Events\RequestHandled;
use Laravel\Octane\Events\RequestReceived;
use Laravel\Octane\Events\RequestTerminated;
use Symfony\Component\Process\Exception\ProcessFailedException;
use Symfony\Component\Process\Exception\ProcessTimedOutException;
use Tests\Support\Loggers;
use Tests\Support\Programs;

it('makes an object of a package that only keeps what it gets', function () {
    [$channel, $processor] = Loggers::of('mail');

    expect($channel->channel)->toBe('mail')
        ->and([$processor->channel, $processor->handler, $processor->method, $processor->priority])->toBe(['mail', null, null, 5]);
});

it('runs a program', function () {
    expect(Programs::echoes("it's"))->toBe(['before' => null, 'ran' => 3, 'output' => "it's", 'error' => 'more', 'good' => false, 'code' => 3])
        ->and(Programs::line('printf', "it's", ''))->toBe("'printf' 'it'\\''s' \"\"")
        ->and(Programs::output(['/bin/pwd'], '/'))->toBe("/\n")
        ->and(trim(Programs::output(['/bin/pwd'])))->toBe(getcwd())
        ->and(Programs::code('no-such-program-anywhere'))->toBe(127)
        ->and(Programs::shell('printf %s "$TWO" | tr a-z A-Z', ['TWO' => 'loud']))->toBe('LOUD');
});

it('gives a program the environment of the tests', function () {
    $shown = 'printf "%s %s %s" "$APP_ENV" "${DB_DATABASE%_test_*}" "$FROM_THE_TEST"';

    // The .env of the project names another database.
    expect(Programs::shell($shown, []))->toBe('testing port_testing ')
        ->and(Programs::shell($shown, ['APP_ENV' => 'other']))->toBe('other port_testing ')
        ->and(Programs::output(['php', 'artisan', 'config:show', 'database.connections.pgsql.database'], base_path()))->toContain('port_testing')
        ->and(Programs::output(['php', 'artisan', 'env'], base_path()))->toContain('[testing]');

    // Symfony takes one of the process only when $_SERVER has it, and $_ENV goes first.
    putenv('FROM_THE_TEST=process');
    $process = Programs::shell($shown, []);
    $_SERVER['FROM_THE_TEST'] = 'server';
    $server = Programs::shell($shown, []);
    $_ENV['FROM_THE_TEST'] = 'env';
    $env = Programs::shell($shown, []);
    putenv('FROM_THE_TEST');
    unset($_SERVER['FROM_THE_TEST'], $_ENV['FROM_THE_TEST']);

    expect([$process, $server, $env, Programs::shell($shown, [])])
        ->toBe(['testing port_testing ', 'testing port_testing process', 'testing port_testing env', 'testing port_testing ']);
});

it('gives the programs of the application the environment of the tests', function () {
    $this->getJson('/api/surroundings')->assertOk()->assertJsonPath('said', "testing port_testing \n");
    Process::fake(['other*' => 'none']);
    $this->getJson('/api/surroundings')->assertOk()->assertJsonPath('said', "testing port_testing \n");
});

it('gets the exception of a program that fails', function () {
    Programs::output(['/bin/sh', '-c', 'echo out; exit 1'], '/');
})->throws(ProcessFailedException::class, 'Exit Code: 1(General error)');

it('gets the exception of a program that takes too long', function () {
    Programs::output(['sleep', '5'], null, 0.2);
})->throws(ProcessTimedOutException::class, 'exceeded the timeout of 0.2 seconds');

it('keeps the attributes of a Fluent', function () {
    $fluent = new Fluent(['name' => 'one', 'inside' => new Fluent(['list' => ['a' => 1]])]);
    $fluent->more = 2;

    expect($fluent->name)->toBe('one')
        ->and($fluent->missing)->toBeNull()
        ->and($fluent->missing?->more)->toBeNull()
        ->and($fluent->inside->list)->toBe(['a' => 1])
        ->and($fluent->get('more'))->toBe(2)
        ->and($fluent->get('missing', 'other'))->toBe('other')
        ->and(isset($fluent->name))->toBeTrue()
        ->and(isset($fluent->missing))->toBeFalse()
        ->and((new Fluent(['a' => 1, 'b' => null]))->toArray())->toBe(['a' => 1, 'b' => null])
        ->and((new Fluent(['a' => 1]))->toJson())->toBe('{"a":1}');
});

it('keeps the addresses of a recipient without a model', function () {
    $recipient = (new AnonymousNotifiable)->route('mail', 'one@example.com');

    expect($recipient->routes)->toBe(['mail' => 'one@example.com'])
        ->and($recipient->routeNotificationFor('mail'))->toBe('one@example.com')
        ->and($recipient->routeNotificationFor('slack'))->toBeNull()
        ->and($recipient->getKey())->toBeNull()
        ->and(fn () => $recipient->route('database', 1))->toThrow(InvalidArgumentException::class, 'does not support on-demand');
});

it('ends a request as Octane does', function () {
    $this->getJson('/api/none');
    app('router')->getCurrentRoute()?->flushController();
    $request = Request::create('/');
    $events = [new RequestHandled(app(), $request, new Response), new RequestTerminated(app(), app(), $request, new Response), new RequestReceived(app(), app(), $request)];
    Facade::clearResolvedInstances();
    app()->forgetScopedInstances();

    expect($events[0])->toBeInstanceOf(RequestHandled::class)
        ->and($events[1] instanceof RequestReceived)->toBeFalse()
        ->and($events[2]->request)->toBe($request);
});

it('keeps the static variables of each closure', function () {
    $numbers = fn () => function () {
        static $last = 10;

        return ++$last;
    };
    [$one, $other] = [$numbers(), $numbers()];

    expect([$one(), $one(), $other()])->toBe([11, 12, 11])
        ->and(collect([3, 1, 2])->map(function (int $item) {
            static $sum = 0;

            return $sum += $item;
        })->sortDesc()->values()->all())->toBe([6, 4, 3]);
});

it('knows the folder of a class of the tests', function () {
    expect(Programs::places())->toBe([base_path('tests/Support'), base_path('tests/Support/Programs.php'), base_path(), '<?php'])
        ->and(dirname(__DIR__, 2))->toBe(base_path())
        ->and(is_file(__DIR__.'/../Pest.php'))->toBeTrue();
});

it('makes a closure of another one', function () {
    $twice = fn (int $number): int => $number * 2;

    expect(Closure::fromCallable($twice))->toBe($twice)
        ->and(Closure::fromCallable($twice)(4))->toBe(8);
});

it('copies a job', function () {
    $job = new RenameAccount(1, 'Ada');
    $copy = clone $job;
    $copy->name = 'Bob';

    expect([$job->name, $copy->name, $copy->id])->toBe(['Ada', 'Bob', 1]);
});
