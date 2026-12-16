<?php
declare(strict_types=1);
namespace TestingBridge;

use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\{Http, Mail, Queue, Storage};
require_once __DIR__.'/RecordedMail.php';

final class Bridge
{
    public static function install(Application $app): void
    {
        $path = getenv('LARAVEL_TEST_EFFECTS');
        if (!$path || PHP_SAPI !== 'cli-server' || !$app->environment('testing')) {
            throw new \RuntimeException('Expected an isolated PHP testing server');
        }
        $mail = new RecordedMail($app->make('mail.manager'));
        Mail::swap($mail);
        $queue = Queue::fake();
        $dir = dirname($path);
        if (is_file($dir.'/browser.json')) {
            $plan = json_decode(file_get_contents($dir.'/browser.json'),true,flags:JSON_THROW_ON_ERROR);
            // RecordedMail is already a Laravel MailFake. Swapping it again
            // would disconnect the effect recorder from the application.
            if ($plan['mail'] && Mail::getFacadeRoot() !== $mail) {
                throw new \RuntimeException('Mail recorder is not active');
            }
            if ($plan['http']) Http::fake();
            if ($plan['storage']) {
                $app->register(\Illuminate\Filesystem\FilesystemServiceProvider::class);
                foreach ($plan['storage'] as $disk) {
                    if (!is_string($disk) || !preg_match('/^[A-Za-z0-9_-]+$/D',$disk)) {
                        throw new \RuntimeException('Invalid fixture disk');
                    }
                    // Storage::fake() would clean the directory on each
                    // request. The runner removes this root after the case.
                    Storage::set($disk, Storage::build([
                        'driver'=>'local','root'=>$dir.'/disks/'.$disk,
                    ]));
                }
            }
            if (!touch($dir.'/browser.ready')) throw new \RuntimeException('Cannot acknowledge browser fakes');
        }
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
