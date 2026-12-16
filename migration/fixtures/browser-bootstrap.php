<?php
use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\Facade;

require __DIR__.'/../../php/vendor/autoload.php';
$app = new Application(__DIR__);
$app->instance('env','testing');
$app->instance('config',new Illuminate\Config\Repository(['mail'=>['default'=>'array'],'queue'=>['default'=>'sync']]));
$app->register(Illuminate\Mail\MailServiceProvider::class);
$app->register(Illuminate\Bus\BusServiceProvider::class);
$app->register(Illuminate\Queue\QueueServiceProvider::class);
Facade::setFacadeApplication($app);
class Receipt extends Illuminate\Mail\Mailable {}
class GeneratePdf {}
class RecordIssue { public function handle(): void {} }
return new class { public function issue(): RecordIssue { return new RecordIssue; } public function receipt(): Receipt { return new Receipt; } };
