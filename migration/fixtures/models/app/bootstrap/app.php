<?php
use Illuminate\Foundation\Application;

return Application::configure(basePath: dirname(__DIR__))
    ->withProviders([App\Providers\AppServiceProvider::class], false)
    ->withExceptions(static fn()=>null)
    ->create();
