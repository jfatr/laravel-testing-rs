<?php
declare(strict_types=1);

namespace Tests\Concerns;

use App\Models\User;
use RuntimeException;

// The frontend of the shop: another server, at a port of its own. Its URL and its sign-in are methods of the project.
trait HasFrontend
{
    /** @var resource|null */
    private static $frontend = null;
    private static int $frontendPort = 0;

    protected function frontendUrl(string $path = '/'): string
    {
        if (self::$frontend === null) {
            $free = stream_socket_server('tcp://127.0.0.1:0') ?: throw new RuntimeException('no port for the frontend');
            self::$frontendPort = (int) substr(strrchr((string) stream_socket_get_name($free, false), ':'), 1);
            fclose($free);
            $nothing = ['file', '/dev/null', 'w'];
            self::$frontend = proc_open([PHP_BINARY, '-S', '127.0.0.1:'.self::$frontendPort, dirname(__DIR__).'/Support/frontend.php'], [1 => $nothing, 2 => $nothing], $pipes);
            $server = self::$frontend;
            register_shutdown_function(static fn () => proc_terminate($server));
            for ($turn = 0; $turn < 200 && ! ($open = @fsockopen('127.0.0.1', self::$frontendPort)); $turn++) {
                usleep(20000);
            }
        }

        return 'http://front.localhost:'.self::$frontendPort.'/'.ltrim($path, '/');
    }

    protected function signInThroughFrontend(object $page, ?User $user = null): object
    {
        $user ??= $this->member();
        $answer = $page->script('fetch("/session", {method: "POST", body: '.json_encode($user->email).'}).then(response => response.status)');
        if ($answer !== 200) {
            throw new RuntimeException("the frontend answered $answer");
        }

        return $page;
    }
}
