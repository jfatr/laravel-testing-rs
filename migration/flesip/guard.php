<?php
declare(strict_types=1);

$row=getenv('FLESIP_TEST_ROW');
if ($row!==false && !preg_match('/^[1-9][0-9]*$/D',$row)) throw new RuntimeException('Invalid fixture row');
$database=$row!==false ? "flesip_row_{$row}_testing" :
    (getenv('FLESIP_TEST_GROUP')==='Projects' ? 'flesip_projects_testing' : 'flesip_testing');
$connection=Illuminate\Support\Facades\DB::connection();
if (!app()->environment('testing') || $connection->getConfig('host')!=='127.0.0.1' ||
    $connection->getDatabaseName()!==$database || (int)$connection->getConfig('port')!==(int)getenv('PGPORT') ||
    $connection->selectOne("SELECT current_setting('data_directory') AS directory")->directory!==getenv('FLESIP_TEST_PGDATA') ||
    !getenv('FLESIP_FIXTURE_PASSWORD')) throw new RuntimeException('Expected the disposable Flesip database');

Illuminate\Support\Facades\Http::preventStrayRequests();

// Browser requests boot a new Laravel application. Match phpunit.xml
// in both processes, including exports triggered by an HTTP request.
if ($row!==false) config(['queue.default'=>'sync']);

// Both fixture processes mount a local fake. MediaLibrary consults the
// configured driver separately when adopting an export from that disk.
// A remote driver would probe a relative .dat key as a local filename.
if ($row!==false && getenv('FLESIP_TEST_GROUP')==='Exports') {
    config(['filesystems.disks.s3.driver'=>'local',
        'filesystems.disks.s3.root'=>storage_path('framework/testing/disks/s3')]);
}
