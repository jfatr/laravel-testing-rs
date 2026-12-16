<?php
declare(strict_types=1);

use App\Jobs\OcrProcessedDocument\AttachMediaToOcrDocumentJob;
use App\Services\General\File\Pdf\PdfToImageConverterService;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Testing\Fakes\BusFake;
use Tests\Browser\Support\Expenses\ExpenseSeeding;
use Tests\Browser\Support\Payrolls\PayrollsSeeding;
use Tests\Support\Fakes\Expense\FakeVaporUploads;
use Tests\Support\Fakes\General\File\FakePdfToImageConverterService;

// BrowserS3Downloads registers its route in the process running the test.
// Mirror that opt-in on subsequent requests, after the final disk is mounted.
function publishBrowserDownloads(string $directory): void
{
    $marker=$directory.'/browser-s3';
    if (is_file($marker)) return;
    $routes=app('router')->getRoutes()->getRoutesByMethod();
    if (isset($routes['GET']['api/__browser-s3/{path}']) && !touch($marker)) {
        throw new RuntimeException('Cannot share browser download fixture');
    }
}

function installBrowserDownloads(string $directory): void
{
    // Accounting exports fetch the signed URL before rendering success.
    // The test disk must be reachable through the same local proxy.
    if (getenv('FLESIP_TEST_GROUP')==='Exports' || is_file($directory.'/browser-s3')) {
        Tests\Browser\Support\BrowserS3Downloads::serveThroughFrontend();
    }
}

// The CLI owns the lifetime of the fake disk. The HTTP copy of the
// fixture installs its original signing callbacks and route on that disk.
function configureBrowserOcrQueue(string $prefix): void
{
    if (!preg_match('/^pest-browser:[1-9][0-9]*:[a-f0-9]{12}:$/D',$prefix) ||
        !getenv('REDIS_PORT') || config('database.redis.default.url') ||
        config('database.redis.default.host')!=='127.0.0.1' ||
        (int)config('database.redis.default.port')!==(int)getenv('REDIS_PORT') ||
        config('queue.connections.redis.connection')!=='default' ||
        config('queue.connections.redis.driver')!=='redis') {
        throw new RuntimeException('Expected an isolated OCR test queue');
    }
    config(['database.redis.default.options.prefix'=>$prefix,
        'queue.default'=>'redis','queue.connections.redis.after_commit'=>false,
        'ai-services.providers.anthropic.api_key'=>'pest-browser-key']);
    app('redis')->purge('default');
}

function publishBrowserUploads(string $directory): void
{
    if (config('filesystems.disks.s3.bucket')!==FakeVaporUploads::BUCKET) return;
    $prefix=config('database.redis.default.options.prefix');
    if (!is_string($prefix) || !str_starts_with($prefix,'pest-browser:')) $prefix=null;
    if ($prefix!==null) configureBrowserOcrQueue($prefix);
    $bus=Bus::getFacadeRoot();
    $jobs=[];
    if ($bus instanceof BusFake && !(new ReflectionProperty($bus,'jobsToDispatch'))->getValue($bus)) {
        $jobs=(new ReflectionProperty($bus,'jobsToFake'))->getValue($bus);
    }
    $expenseJobs=$jobs===[
        App\Jobs\General\Homologation\CreateHomologatedPdfAJob::class,
        AttachMediaToOcrDocumentJob::class,
    ];
    // Only reproduce the exact batch fixture. The CLI still runs the
    // extraction queue and owns the fake provider replies and disk.
    $payroll=$prefix!==null && $jobs===[AttachMediaToOcrDocumentJob::class] &&
        app()->resolved(PdfToImageConverterService::class) &&
        app(PdfToImageConverterService::class)==new FakePdfToImageConverterService(PayrollsSeeding::BATCH_PAGE_COUNT);
    $data=json_encode([$prefix,$expenseJobs,$payroll],JSON_THROW_ON_ERROR);
    if (file_put_contents($directory.'/uploads.json',$data,LOCK_EX)!==strlen($data)) {
        throw new RuntimeException('Cannot share upload fixture');
    }
}

function installBrowserUploads(string $directory, string $fixture): void
{
    if (!is_file($directory.'/uploads.json')) return;
    [$prefix,$jobs,$payroll]=json_decode(file_get_contents($directory.'/uploads.json'),true,flags:JSON_THROW_ON_ERROR);
    if ($prefix!==null) configureBrowserOcrQueue($prefix);
    require_once $fixture;
    ExpenseSeeding::prepareUploads();
    if ($jobs===true) ExpenseSeeding::fakeExpenseJobs();
    if ($payroll===true && $prefix!==null && !$jobs) {
        app()->instance(PdfToImageConverterService::class,
            new FakePdfToImageConverterService(PayrollsSeeding::BATCH_PAGE_COUNT));
        Bus::fake([AttachMediaToOcrDocumentJob::class]);
    }
}
