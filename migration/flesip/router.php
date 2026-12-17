<?php
declare(strict_types=1);

use Illuminate\Contracts\Http\Kernel;
use Illuminate\Http\Request;

if (require __DIR__.'/bank-logos.php') return;

$base=getcwd();
require $base.'/vendor/autoload.php';
$app=require $base.'/bootstrap/app.php';
$kernel=$app->make(Kernel::class);
$kernel->bootstrap();
require __DIR__.'/guard.php';
// Keep FACe traffic in the application test double even when its Pennant
// feature is enabled. Never use the SOAP adapter in a disposable browser run.
require_once __DIR__.'/face-http.php';
// Each request must see the same local export disk as the CLI fixture.
// Repeating Storage::fake here would erase the previous request's files.
if (getenv('FLESIP_TEST_ROW')!==false) {
    Illuminate\Support\Facades\Storage::persistentFake('s3');
    if (is_file(dirname(getenv('LARAVEL_TEST_EFFECTS')).'/pennant-database')) {
        Tests\Browser\Support\PlatformGovernance\FeatureFlagsSeeding::usePersistentStore();
    }
}
// The original group hook defines this Pennant feature in memory. HTTP
// requests boot a new application, separate from the CLI fixture process.
if (getenv('FLESIP_TEST_GROUP')==='Projects') {
    Laravel\Pennant\Feature::define(App\FeatureFlags\Project\Projects::class, fn (): true => true);
}
require dirname(__DIR__,2).'/php/src/Bridge.php';
TestingBridge\Bridge::install($app, recordQueue: false);
require_once __DIR__.'/ChatFixture.php';
ChatFixture::restore(dirname(getenv('LARAVEL_TEST_EFFECTS')));
// The bridge may replace the default S3 fake with a per-case disk.
if (getenv('FLESIP_TEST_ROW')!==false) {
    Illuminate\Support\Facades\Storage::disk('s3')->buildTemporaryUrlsUsing(
        fn (string $path): string => 'http://127.0.0.1/pest-fake-s3/'.$path,
    );
}
if (getenv('FLESIP_TEST_ROW')!==false) {
    require_once __DIR__.'/RegistrationMail.php';
    (new RegistrationMail(dirname(getenv('LARAVEL_TEST_EFFECTS'))))->attach($app);
    require_once __DIR__.'/TelescopeFixture.php';
    TelescopeFixture::restore(dirname(getenv('LARAVEL_TEST_EFFECTS')));
    require_once __DIR__.'/UserFeatures.php';
    UserFeatures::restore(dirname(getenv('LARAVEL_TEST_EFFECTS')));
    require_once __DIR__.'/uploads.php';
    installBrowserUploads(dirname(getenv('LARAVEL_TEST_EFFECTS')),dirname(getenv('FLESIP_TEST_PGDATA')).'/http-uploads.php');
    installBrowserDownloads(dirname(getenv('LARAVEL_TEST_EFFECTS')));
}
require_once __DIR__.'/CensusExchange.php';
$census=new CensusExchange(dirname(getenv('LARAVEL_TEST_EFFECTS')));
$censusFake=$census->attach($app);
$request=Request::capture();
require_once __DIR__.'/NumberingExchange.php';
$numbering=new NumberingExchange(dirname(getenv('LARAVEL_TEST_EFFECTS')));
require_once __DIR__.'/ExportRequest.php';
$exports=new ExportRequest(dirname(getenv('LARAVEL_TEST_EFFECTS')));
$response=$exports->dispatch($request->method(),$request->path(),
    static fn ()=>$numbering->request(static fn ()=>$kernel->handle($request)));
$census->record($censusFake);
$event=['row'=>getenv('FLESIP_TEST_ROW'),'method'=>$request->method(),'route'=>$request->route()?->uri(),'status'=>$response->getStatusCode()];
$event['origin']=parse_url($request->header('origin',''),PHP_URL_HOST);
$event['port']=parse_url($request->header('origin',''),PHP_URL_PORT);
$event['type']=$response->headers->get('Content-Type');
if ($response->getStatusCode()>=400) {
    $event['exception']=isset($response->exception) ? get_class($response->exception) : null;
    $event['fields']=array_keys(json_decode($response->getContent(),true)['errors'] ?? []);
}
file_put_contents(dirname(getenv('FLESIP_TEST_PGDATA')).'/http.jsonl',json_encode($event)."\n",FILE_APPEND|LOCK_EX);
$response->send();
$kernel->terminate($request,$response);
