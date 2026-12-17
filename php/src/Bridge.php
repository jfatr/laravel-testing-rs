<?php
declare(strict_types=1);
namespace TestingBridge;

use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\{Bus, Http, Mail, Queue, Storage};
require_once __DIR__.'/RecordedMail.php';

final class Bridge
{
    public static function install(Application $app, bool $recordQueue = true): void
    {
        $path = getenv('LARAVEL_TEST_EFFECTS');
        if (!$path || PHP_SAPI !== 'cli-server' || !$app->environment('testing')) {
            throw new \RuntimeException('Expected an isolated PHP testing server');
        }
        $mail = new RecordedMail($app->make('mail.manager'));
        Mail::swap($mail);
        $plan = [];
        $dir = dirname($path);
        $notifications=$dir.'/notifications.jsonl';
        if (is_file($notifications)) {
            $fake=\Illuminate\Support\Facades\Notification::fake();
            register_shutdown_function(static function () use ($fake,$notifications): void {
                // A positive assertion only needs identity, never the notification payload.
                foreach ($fake->sentNotifications() as $type=>$recipients) {
                    foreach ($recipients as $key=>$classes) {
                        foreach ($classes as $class=>$records) {
                            if (!$records) continue;
                            $line=json_encode([$type,(string)$key,$class],JSON_THROW_ON_ERROR)."\n";
                            if (file_put_contents($notifications,$line,FILE_APPEND|LOCK_EX)!==strlen($line)) {
                                throw new \RuntimeException('Cannot record notification');
                            }
                        }
                    }
                }
            });
        }
        if (is_file($dir.'/features.jsonl')) {
            foreach (file($dir.'/features.jsonl', FILE_IGNORE_NEW_LINES) as $line) {
                [$feature,$enabled] = json_decode($line,true,flags:JSON_THROW_ON_ERROR);
                if (!is_string($feature) || !is_bool($enabled)) throw new \RuntimeException('Invalid feature plan');
                \Laravel\Pennant\Feature::define($feature,static fn (): bool => $enabled);
            }
        }
        $jobs = [];
        $bus = $http = null;
        if (is_file($dir.'/browser.json')) {
            $plan = json_decode(file_get_contents($dir.'/browser.json'),true,flags:JSON_THROW_ON_ERROR);
            // RecordedMail is already a Laravel MailFake. Swapping it again
            // would disconnect the effect recorder from the application.
            if ($plan['mail'] && Mail::getFacadeRoot() !== $mail) {
                throw new \RuntimeException('Mail recorder is not active');
            }
            if ($jobs = $plan['bus'] ?? []) {
                $bus = Bus::fake($jobs);
            }
            if ($plan['http']) {
                $file=$dir.'/http-responses.json';
                if (is_file($file)) {
                    Http::preventStrayRequests();
                    $responses=json_decode(file_get_contents($file),true,flags:JSON_THROW_ON_ERROR);
                    Http::fake(array_map(static fn (array $reply)=>Http::response(...$reply),$responses));
                } else Http::fake();
                $http = Http::getFacadeRoot();
            }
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
        // A synchronous application queue must run export jobs unless the
        // case explicitly requests Queue::fake or the router records pushes.
        $queue = $recordQueue || ($plan['queue'] ?? false) ? Queue::fake() : null;
        register_shutdown_function(static function () use ($path, $mail, $queue, $bus, $jobs, $http) {
            $data = $mail->counts();
            if ($http !== null && $http === Http::getFacadeRoot()) {
                $data['http_count'] = $http->recorded()->count();
            }
            $data['pushed'] = (object) array_map('count', $queue?->pushedJobs() ?? []);
            foreach ($jobs as $job) {
                $data['bus'][$job] = $bus->dispatched($job)->count()
                    + $bus->dispatchedAfterResponse($job)->count()
                    + $bus->dispatchedSync($job)->count();
            }
            $data['status'] = http_response_code() ?: 200;
            if (file_put_contents($path, json_encode($data, JSON_THROW_ON_ERROR)."\n", FILE_APPEND | LOCK_EX) === false) {
                throw new \RuntimeException('Cannot write testing effects');
            }
        });
    }
}
