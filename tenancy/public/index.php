<?php
if (getenv('APP_ENV')!=='testing' || getenv('ENGINE')!=='octane') exit;
require dirname(__DIR__).'/vendor/laravel/octane/bin/frankenphp-worker.php';
