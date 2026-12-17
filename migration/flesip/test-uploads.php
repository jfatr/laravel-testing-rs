<?php
declare(strict_types=1);

use Illuminate\Foundation\Application;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\{Facade,Queue,Route,Storage};
use Tests\Browser\Support\Expenses\ExpenseSeeding;
use Tests\Support\Fakes\Expense\FakeVaporUploads;

[, $backend,$lab,$phase,$port]=$argv;
require $backend.'/vendor/autoload.php';
require __DIR__.'/uploads.php';
putenv('PEST_FRONTEND_URL=http://localhost:3000');
putenv('REDIS_PORT='.$port);
$app=new Application($lab);
$app->instance('config',new Illuminate\Config\Repository([
    'view'=>['paths'=>[$lab],'compiled'=>$lab],
    'filesystems'=>['disks'=>['s3'=>['driver'=>'local']]],
    'database'=>['redis'=>['client'=>'phpredis','default'=>['host'=>'127.0.0.1','port'=>(int)$port,'database'=>2]]],
    'queue'=>['default'=>'sync','connections'=>['redis'=>['driver'=>'redis','connection'=>'default','queue'=>'default']]],
]));
$app->instance('request',Request::create('/'));
Facade::setFacadeApplication($app);
$app->register(Illuminate\View\ViewServiceProvider::class);
$app->register(Illuminate\Filesystem\FilesystemServiceProvider::class);
$app->register(Illuminate\Queue\QueueServiceProvider::class);
$app->register(Illuminate\Bus\BusServiceProvider::class);
$app->register(Illuminate\Redis\RedisServiceProvider::class);
if (str_starts_with($phase,'download-')) {
    $disk=Storage::persistentFake('s3');
    $path='nested/invoice.pdf';
    $bytes="%PDF-1.4\nfixture\n%%EOF";
    if ($phase==='download-export') {
        if (is_file($lab.'/browser-s3')) throw new RuntimeException('Unexpected explicit download route');
        putenv('FLESIP_TEST_GROUP=Exports');
        $path='nested/export.dat';
        $bytes='example accounting export';
        $disk->put($path,$bytes);
    }
    if ($phase==='download-cli') {
        publishBrowserDownloads($lab);
        if (is_file($lab.'/browser-s3')) throw new RuntimeException('Unexpected download fixture');
        Tests\Browser\Support\BrowserS3Downloads::serveThroughFrontend();
        $disk->put($path,$bytes);
        publishBrowserDownloads($lab);
        exit;
    }
    installBrowserDownloads($lab);
    $url=$disk->temporaryUrl($path,new DateTimeImmutable('+5 minutes'));
    if ($url!=='http://localhost:3000/flesip/api/__browser-s3/'.$path) {
        throw new RuntimeException('Incorrect frontend route for fake disk');
    }
    $request=Request::create(substr(parse_url($url,PHP_URL_PATH),strlen('/flesip')));
    $app->instance('request',$request);
    $response=Route::dispatch($request);
    if ($response->getStatusCode()!==200 || $response->getContent()!==$bytes ||
        ($phase==='download-http' && $response->headers->get('Content-Type')!=='application/pdf')) {
        throw new RuntimeException('Invalid browser file response');
    }
    exit;
}
if ($phase==='payroll-cli') {
    Tests\Browser\Support\Payrolls\PayrollsSeeding::prepareOcrEnvironment();
    publishBrowserUploads($lab);
    exit;
}
if ($phase==='cli') {
    try {
        configureBrowserOcrQueue('unrelated:');
        throw new RuntimeException('Unexpected acceptance of an unrelated queue');
    } catch (RuntimeException $error) {
        if ($error->getMessage()!=='Expected an isolated OCR test queue') throw $error;
    }
    publishBrowserUploads($lab);
    if (is_file($lab.'/uploads.json')) throw new RuntimeException('Unexpected upload fixture');
    ExpenseSeeding::prepareOcrEnvironment();
    ExpenseSeeding::fakeExpenseJobs();
    publishBrowserUploads($lab);
    Queue::pushRaw('{"job":"fixture","id":"one","attempts":0}','ocr-fixture');
    exit;
}
installBrowserUploads($lab,$lab.'/http-uploads.php');
if (config('queue.default')!=='redis' || !Illuminate\Support\Facades\Bus::isFake()) {
    throw new RuntimeException('Missing OCR queue or job fake');
}
$converter=App\Services\General\File\Pdf\PdfToImageConverterService::class;
if ($phase==='payroll-http') {
    $jobs=(new ReflectionProperty(Illuminate\Support\Facades\Bus::getFacadeRoot(),'jobsToFake'))
        ->getValue(Illuminate\Support\Facades\Bus::getFacadeRoot());
    if (!app()->resolved($converter) || app($converter)->detectPdfTotalPages('sample.pdf')!==3 ||
        $jobs!==[App\Jobs\OcrProcessedDocument\AttachMediaToOcrDocumentJob::class] ||
        Queue::size('ocr-fixture')!==0) throw new RuntimeException('Invalid payroll OCR fixture');
    exit;
}
if (app()->resolved($converter)) throw new RuntimeException('Payroll converter leaked into expense uploads');
if (Queue::size('ocr-fixture')!==($phase==='upload' ? 1 : 2)) {
    throw new RuntimeException('Unexpected fixture queue size');
}
$key=FakeVaporUploads::KEY_PREFIX.'fixture.pdf';
$disk=Storage::disk('s3');
if ($phase==='upload') {
    Queue::pushRaw('{"job":"fixture","id":"two","attempts":0}','ocr-fixture');
    $target=$disk->temporaryUploadUrl($key,new DateTimeImmutable('+5 minutes'));
    $parts=parse_url($target['url']);
    if ($parts['host']!=='localhost' || $parts['path']!==FakeVaporUploads::UPLOAD_PATH) {
        throw new RuntimeException('Invalid fixture target');
    }
    $request=Request::create(substr($parts['path'],strlen('/flesip')).'?'.$parts['query'],'PUT',content:'example');
    $app->instance('request',$request);
    if (Route::dispatch($request)->getStatusCode()!==204) throw new RuntimeException('Upload failed');
} elseif ($disk->get($key)!=='example') throw new RuntimeException('Upload was discarded');
