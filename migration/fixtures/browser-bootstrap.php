<?php
use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\Facade;

// Laravel's MailFake uses PHPUnit for assertNothingSent and assertNothingQueued.
require_once __DIR__.'/../../baseline/vendor/autoload.php';
require __DIR__.'/../../php/vendor/autoload.php';
$app = new Application(__DIR__);
$app->instance('env','testing');
$app->instance('config',new Illuminate\Config\Repository(['mail'=>['default'=>'array'],'queue'=>['default'=>'sync']]));
$app->register(Illuminate\Mail\MailServiceProvider::class);
$app->register(Illuminate\Bus\BusServiceProvider::class);
$app->register(Illuminate\Queue\QueueServiceProvider::class);
Facade::setFacadeApplication($app);
class DemoRecipient { public function getKey(): int { return 12; } }
class Receipt extends Illuminate\Mail\Mailable {}
class GeneratePdf {}
class RecordIssue { public function handle(): void {} }
return new class {
    public function recipient(): DemoRecipient { return new DemoRecipient; }
    public function issue(): RecordIssue { return new RecordIssue; }
    public function receipt(): Receipt { return new Receipt; }

    public function processFixture(): void
    {
        Illuminate\Support\Facades\Http::preventStrayRequests();
        Illuminate\Support\Facades\Http::get('https://provider.example.test/provider/mock');
    }
};
