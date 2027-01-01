<?php
// The classes of the fixture, for Pest and for the cases in Rust, before the ones that Composer has of the project.
spl_autoload_register(static function (string $class): void {
    foreach (['App\\'=>dirname(__DIR__).'/app/','Tests\\'=>__DIR__.'/'] as $prefix=>$folder)
        if (str_starts_with($class,$prefix) && is_file($file=$folder.strtr(substr($class,strlen($prefix)),'\\','/').'.php')) require $file;
},prepend: true);
