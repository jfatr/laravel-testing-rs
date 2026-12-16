<?php
declare(strict_types=1);

// The disposable PHP server starts in the Laravel root. Match the public
// asset URLs emitted by Bank::getLogoUrlAttribute before routing API calls.
if (PHP_SAPI!=='cli-server' || getenv('APP_ENV')!=='testing' ||
    !in_array($_SERVER['REQUEST_METHOD'],['GET','HEAD'],true)) return false;
$path=explode('?',$_SERVER['REQUEST_URI'],2)[0];
if (!preg_match('~^/images/banks/([a-z0-9-]+\.svg)$~D',$path,$matches)) return false;
$directory=getcwd().'/public/images/banks';
$file=$directory.'/'.$matches[1];
if (realpath($file)!==$file || !is_file($file)) return false;

header('Content-Type: image/svg+xml');
header('Content-Length: '.filesize($file));
if ($_SERVER['REQUEST_METHOD']==='GET') readfile($file);
return true;
