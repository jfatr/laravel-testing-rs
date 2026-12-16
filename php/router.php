<?php
declare(strict_types=1);

use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\{Facade,Mail,Queue};
use Illuminate\Config\Repository;
use TestingBridge\Bridge;

require __DIR__.'/vendor/autoload.php';
$app = new Application(__DIR__);
$app->instance('env', 'testing');
$app->instance('config', new Repository(['mail'=>['default'=>'array'],'queue'=>['default'=>'sync']]));
$app->register(Illuminate\Mail\MailServiceProvider::class);
$app->register(Illuminate\Bus\BusServiceProvider::class);
$app->register(Illuminate\Queue\QueueServiceProvider::class);
Facade::setFacadeApplication($app);
$path = parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH);
Bridge::install($app, recordQueue: $path !== '/queue-mode');

class Receipt extends Illuminate\Mail\Mailable {}
class GeneratePdf {}
class RecordIssue { public function handle(): void {} }
header('Content-Type: text/html; charset=UTF-8');
switch ($path) {
    case '/queue-mode':
        echo Queue::getFacadeRoot() instanceof Illuminate\Support\Testing\Fakes\QueueFake
            ? 'Intercepted' : 'Application queue';
        break;
    case '/':
        echo <<<'HTML'
        <button onclick="document.getElementById('result').textContent='Button Pressed'">Submit</button>
        <div id="result"></div><a href="/about">About Us</a>
        <form method="post" action="/issue"><button>Issue</button></form>
        HTML;
        break;
    case '/about':
        echo 'About Page';
        break;
    case '/api/issue':
    case '/issue':
        if ($_SERVER['REQUEST_METHOD'] !== 'POST') {http_response_code(405); break;}
        Mail::to('demo@example.org')->send(new Receipt());
        Mail::to('demo@example.org')->queue(new Receipt());
        Queue::push(new GeneratePdf());
        Illuminate\Support\Facades\Bus::dispatch(new RecordIssue());
        echo 'Issued';
        break;
    default: http_response_code(404);
}
