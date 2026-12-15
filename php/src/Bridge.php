<?php
declare(strict_types=1);
namespace TestingBridge;

use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\{Mail, Queue};
use Illuminate\Support\Testing\Fakes\MailFake;

final class Bridge
{
    public static function install(Application $app): void
    {
        $path = getenv('LARAVEL_TEST_EFFECTS');
        if (!$path || PHP_SAPI !== 'cli-server' || !$app->environment('testing')) {
            throw new \RuntimeException('Expected an isolated PHP testing server');
        }
        $mail = new class($app->make('mail.manager')) extends MailFake {
            public function counts(): array {
                return [
                    'sent' => (object) array_count_values(array_map('get_class', $this->mailables)),
                    'queued' => (object) array_count_values(array_map('get_class', $this->queuedMailables)),
                ];
            }
        };
        Mail::swap($mail);
        $queue = Queue::fake();
        register_shutdown_function(static function () use ($path, $mail, $queue) {
            $data = $mail->counts();
            $data['pushed'] = (object) array_map('count', $queue->pushedJobs());
            $data['status'] = http_response_code() ?: 200;
            if (file_put_contents($path, json_encode($data, JSON_THROW_ON_ERROR)."\n", FILE_APPEND | LOCK_EX) === false) {
                throw new \RuntimeException('Cannot write testing effects');
            }
        });
    }
}
