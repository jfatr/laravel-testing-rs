<?php
ini_set("log_errors","1"); ini_set("display_errors","0"); error_reporting(E_ALL & ~E_DEPRECATED);
use Illuminate\Contracts\Http\Kernel;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Facade;
$root=dirname(__DIR__);
if (getenv('ENGINE')==='octane') {
    require $root.'/vendor/laravel/octane/bin/frankenphp-worker.php';
    return;
}
require $root.'/vendor/autoload.php';
$app=require $root.'/bootstrap/app.php';
$kernel=$app->make(Kernel::class);
$handle=static function()use($kernel,$app){
    $request=Request::capture();
    try {
        $response=$kernel->handle($request);
        $response->send();
        $kernel->terminate($request,$response);
    } finally {
        $app->forgetScopedInstances();
        $app->forgetInstance('bench.case');
        $app->forgetInstance('request');
        Facade::clearResolvedInstances();
    }
};
if(getenv('ENGINE')==='worker'){
    ignore_user_abort(true);
    while(frankenphp_handle_request($handle)) { gc_collect_cycles(); }
} else { $handle(); }
